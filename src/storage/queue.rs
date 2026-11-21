//! Atomic persistence for [`PlaybackQueue`] snapshots (`queue.json`).

use std::path::Path;
use std::sync::OnceLock;
use tokio::sync::Mutex;

use crate::state::PlaybackQueue;
use crate::storage::StoragePaths;

fn write_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Loads the persisted queue from `path`, returning an empty queue if missing or invalid.
pub fn load_queue_from(path: &Path) -> PlaybackQueue {
    if !path.exists() {
        return PlaybackQueue::new();
    }

    match std::fs::read_to_string(path) {
        Ok(content) => match serde_json::from_str::<PlaybackQueue>(&content) {
            Ok(mut queue) => {
                queue.sanitize_after_load();
                queue
            }
            Err(err) => {
                tracing::warn!(
                    "Failed to parse persisted queue from {}: {}. Starting with empty queue.",
                    path.display(),
                    err
                );
                PlaybackQueue::new()
            }
        },
        Err(err) => {
            tracing::warn!(
                "Failed to read persisted queue from {}: {}. Starting with empty queue.",
                path.display(),
                err
            );
            PlaybackQueue::new()
        }
    }
}

/// Loads the persisted playback queue from the default `queue.json` path.
pub fn load_queue() -> PlaybackQueue {
    load_queue_from(&StoragePaths::queue_file())
}

/// Atomically persists a [`PlaybackQueue`] snapshot synchronously to `path`.
pub fn save_queue_to(path: &Path, queue: &PlaybackQueue) -> Result<(), std::io::Error> {
    let json = serde_json::to_vec(queue)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    StoragePaths::write_atomic(path, &json)
}

/// Atomically persists the playback queue synchronously to `queue.json`.
pub fn save_queue_sync(queue: &PlaybackQueue) -> Result<(), std::io::Error> {
    save_queue_to(&StoragePaths::queue_file(), queue)
}

/// Spawns a serialized background task to atomically persist the playback queue.
pub fn save_queue_async(
    queue: &PlaybackQueue,
) -> tokio::task::JoinHandle<Result<(), std::io::Error>> {
    let snapshot = queue.clone();
    tokio::spawn(async move {
        let _guard = write_lock().lock().await;
        let path = StoragePaths::queue_file();
        let json = serde_json::to_vec(&snapshot)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        StoragePaths::write_atomic_async(path, json).await
    })
}

/// Removes the persisted queue file asynchronously (e.g. on logout).
pub async fn remove_queue_file_async() {
    let _guard = write_lock().lock().await;
    let path = StoragePaths::queue_file();
    let _ = tokio::fs::remove_file(path).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::Track;

    fn dummy_track(id: u64) -> Track {
        Track {
            id,
            title: format!("Track {id}"),
            duration: 180,
            ..Default::default()
        }
    }

    #[test]
    fn test_queue_persistence_roundtrip_and_missing_file() {
        let temp_dir = std::env::temp_dir().join("neap_test_queue_persistence");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let queue_path = temp_dir.join("queue.json");

        assert!(load_queue_from(&queue_path).is_empty());

        let mut queue = PlaybackQueue::new();
        queue.set_context_label(Some("My Playlist".into()));
        queue.play_sequential(vec![dummy_track(10), dummy_track(20), dummy_track(30)], 1);
        queue.insert_next(dummy_track(99));

        save_queue_to(&queue_path, &queue).expect("save queue");
        let loaded = load_queue_from(&queue_path);

        assert_eq!(loaded.context_label(), Some("My Playlist"));
        assert_eq!(loaded.current_track().unwrap().id, 20);
        assert_eq!(loaded.manual_upcoming().len(), 1);
        assert_eq!(loaded.manual_upcoming()[0].id, 99);
        assert_eq!(loaded.context_upcoming().len(), 1);
        assert_eq!(loaded.context_upcoming()[0].id, 30);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
