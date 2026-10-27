use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::error::ApiError;
use crate::models::auth::{TokenResponse, UserInfo};

/// Active authentication session including tokens and expiry timestamps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSession {
    #[serde(default)]
    pub client_id: Option<String>,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub token_type: String,
    pub expires_at: SystemTime,
    pub user: Option<UserInfo>,
}

impl AuthSession {
    /// Create a session from a successful token response.
    ///
    /// Deducts 60 seconds from `expires_in` to allow for clock drift and safety margin.
    pub fn from_token_response(token: TokenResponse, client_id: Option<String>) -> Self {
        let margin_secs = token.expires_in.saturating_sub(60);
        let expires_at = SystemTime::now() + Duration::from_secs(margin_secs);

        Self {
            client_id,
            access_token: token.access_token,
            refresh_token: token.refresh_token,
            token_type: token.token_type,
            expires_at,
            user: token.user,
        }
    }

    /// Check if the access token has expired or is close to expiring.
    pub fn is_expired(&self) -> bool {
        SystemTime::now() >= self.expires_at
    }

    /// Format standard HTTP Bearer authorization header value.
    pub fn bearer_header(&self) -> String {
        format!("Bearer {}", self.access_token)
    }

    /// Persist the session to a JSON file atomically using async file I/O.
    pub async fn save_to_file_async<P: AsRef<Path>>(&self, path: P) -> Result<(), ApiError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp_path = path.with_extension("tmp");
        tokio::fs::write(&tmp_path, json).await?;
        tokio::fs::rename(&tmp_path, path).await?;
        Ok(())
    }

    /// Load the session from a JSON file using async file I/O.
    pub async fn load_from_file_async<P: AsRef<Path>>(path: P) -> Result<Self, ApiError> {
        let content = tokio::fs::read_to_string(path).await?;
        let session: Self = serde_json::from_str(&content)?;
        Ok(session)
    }

    /// Delete the default session file using async file I/O.
    pub async fn delete_default_file_async() -> Result<(), ApiError> {
        if let Ok(path) = Self::default_file_path() {
            let _ = tokio::fs::remove_file(path).await;
        }
        Ok(())
    }

    /// Persist the session to a JSON file (synchronous fallback).
    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> Result<(), ApiError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp_path = path.with_extension("tmp");
        std::fs::write(&tmp_path, json)?;
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    }

    /// Load the session from a JSON file (synchronous fallback).
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self, ApiError> {
        let content = std::fs::read_to_string(path)?;
        let session: Self = serde_json::from_str(&content)?;
        Ok(session)
    }

    /// Resolve the default standard system file path for persisting the session.
    pub fn default_file_path() -> Result<std::path::PathBuf, ApiError> {
        dirs::config_dir()
            .map(|p| p.join("neap").join("session.json"))
            .ok_or_else(|| {
                ApiError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "Could not determine system configuration directory",
                ))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auth_session_expiration() {
        let token = TokenResponse {
            access_token: "test_token".into(),
            refresh_token: Some("refresh_test".into()),
            token_type: "Bearer".into(),
            expires_in: 3600,
            user: None,
        };

        let session = AuthSession::from_token_response(token, Some("client_id".into()));
        assert_eq!(session.client_id.as_deref(), Some("client_id"));
        assert!(!session.is_expired());
        assert_eq!(session.bearer_header(), "Bearer test_token");
    }
}
