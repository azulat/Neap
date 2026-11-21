//! Operating system paths and atomic persistence helpers.
//!
//! Provides OS-agnostic directory resolution (Windows, Linux, macOS)
//! and automatic Portable Mode detection (adjacent `./data` or `./portable`).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static IS_PORTABLE: OnceLock<bool> = OnceLock::new();

/// Manage storage directory paths and atomic file operations.
#[derive(Debug, Clone)]
pub struct StoragePaths;

impl StoragePaths {
    /// Check whether portable mode is active.
    ///
    /// Portable mode is enabled if:
    /// 1. The environment variable `NEAP_PORTABLE` is set to `1`, `true`, or `yes`.
    /// 2. A file or directory named `portable` exists in the executable's directory.
    /// 3. A directory named `data` exists in the executable's directory.
    pub fn is_portable() -> bool {
        *IS_PORTABLE.get_or_init(|| {
            if let Ok(val) = std::env::var("NEAP_PORTABLE") {
                let v = val.trim().to_lowercase();
                if v == "1" || v == "true" || v == "yes" {
                    return true;
                }
            }

            if let Ok(exe_path) = std::env::current_exe() {
                if let Some(exe_dir) = exe_path.parent() {
                    let portable_marker = exe_dir.join("portable");
                    let data_dir = exe_dir.join("data");
                    if portable_marker.exists() || (data_dir.exists() && data_dir.is_dir()) {
                        return true;
                    }
                }
            }

            false
        })
    }

    /// Resolve the root configuration and data directory.
    ///
    /// - **Portable Mode:** `<exe_dir>/data/`
    /// - **Windows:** `%APPDATA%\neap\` (`C:\Users\<User>\AppData\Roaming\neap\`)
    /// - **Linux / BSD:** `$XDG_CONFIG_HOME/neap/` (`~/.config/neap/`)
    /// - **macOS:** `~/Library/Application Support/neap/`
    pub fn config_dir() -> PathBuf {
        if Self::is_portable() {
            if let Ok(exe_path) = std::env::current_exe() {
                if let Some(exe_dir) = exe_path.parent() {
                    return exe_dir.join("data");
                }
            }
        }

        dirs::config_dir()
            .map(|p| p.join("neap"))
            .unwrap_or_else(|| PathBuf::from("./data"))
    }

    /// Resolve the transient cache directory.
    ///
    /// - **Portable Mode:** `<exe_dir>/data/cache/`
    /// - **Windows:** `%LOCALAPPDATA%\neap\cache\` (`C:\Users\<User>\AppData\Local\neap\cache\`)
    /// - **Linux / BSD:** `$XDG_CACHE_HOME/neap/` (`~/.cache/neap/`)
    /// - **macOS:** `~/Library/Caches/neap/`
    pub fn cache_dir() -> PathBuf {
        if Self::is_portable() {
            return Self::config_dir().join("cache");
        }

        dirs::cache_dir()
            .map(|p| p.join("neap"))
            .unwrap_or_else(|| Self::config_dir().join("cache"))
    }

    /// Path to the authentication and session token file (`session.json`).
    pub fn session_file() -> PathBuf {
        Self::config_dir().join("session.json")
    }

    /// Path to the application settings and preferences file (`settings.json`).
    pub fn settings_file() -> PathBuf {
        Self::config_dir().join("settings.json")
    }

    /// Path to the persisted playback queue snapshot file (`queue.json`).
    pub fn queue_file() -> PathBuf {
        Self::config_dir().join("queue.json")
    }

    /// Ensure that all required storage directories exist.
    pub fn ensure_dirs_exist() -> std::io::Result<()> {
        let config = Self::config_dir();
        if !config.exists() {
            std::fs::create_dir_all(&config)?;
        }

        let cache = Self::cache_dir();
        if !cache.exists() {
            std::fs::create_dir_all(&cache)?;
        }

        Ok(())
    }

    /// Asynchronously ensure that all required storage directories exist.
    pub async fn ensure_dirs_exist_async() -> std::io::Result<()> {
        let config = Self::config_dir();
        tokio::fs::create_dir_all(&config).await?;

        let cache = Self::cache_dir();
        tokio::fs::create_dir_all(&cache).await?;

        Ok(())
    }

    /// Atomically write content to a file using temporary file swap.
    ///
    /// Prevents file corruption if the application or system abruptly terminates
    /// during writing.
    pub fn write_atomic<P: AsRef<Path>>(path: P, content: &[u8]) -> std::io::Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let tmp_path = path.with_extension("tmp");
        std::fs::write(&tmp_path, content)?;
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    }

    /// Asynchronously and atomically write content to a file.
    pub async fn write_atomic_async<P: AsRef<Path>>(
        path: P,
        content: Vec<u8>,
    ) -> std::io::Result<()> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let tmp_path = path.with_extension("tmp");
        tokio::fs::write(&tmp_path, &content).await?;
        tokio::fs::rename(&tmp_path, &path).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_storage_paths_resolution() {
        let config_dir = StoragePaths::config_dir();
        assert!(
            config_dir.to_string_lossy().contains("neap")
                || config_dir.to_string_lossy().contains("data")
        );

        let session_file = StoragePaths::session_file();
        assert_eq!(session_file.file_name().unwrap(), "session.json");

        let settings_file = StoragePaths::settings_file();
        assert_eq!(settings_file.file_name().unwrap(), "settings.json");

        let queue_file = StoragePaths::queue_file();
        assert_eq!(queue_file.file_name().unwrap(), "queue.json");
    }

    #[test]
    fn test_write_atomic_creates_and_overwrites() {
        let temp_dir = std::env::temp_dir().join("neap_test_atomic");
        let test_file = temp_dir.join("test_file.txt");

        let _ = std::fs::remove_dir_all(&temp_dir);

        // First write
        StoragePaths::write_atomic(&test_file, b"First write content")
            .expect("First atomic write should succeed");
        assert_eq!(
            std::fs::read_to_string(&test_file).unwrap(),
            "First write content"
        );

        // Overwrite
        StoragePaths::write_atomic(&test_file, b"Second write updated content")
            .expect("Second atomic write should overwrite");
        assert_eq!(
            std::fs::read_to_string(&test_file).unwrap(),
            "Second write updated content"
        );

        // Cleanup
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
