use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TidalApiErrorPayload {
    status: Option<u16>,
    #[serde(alias = "sub_status")]
    sub_status: Option<u32>,
    #[serde(alias = "user_message")]
    user_message: Option<String>,
    message: Option<String>,
    error: Option<String>,
    #[serde(alias = "error_description")]
    error_description: Option<String>,
}

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("URL parse error: {0}")]
    UrlParse(#[from] url::ParseError),

    #[error("OAuth error '{error}': {description}", description = .error_description.as_deref().unwrap_or("No description provided"))]
    TidalOAuth {
        error: String,
        error_description: Option<String>,
    },

    #[error("Tidal API error (status: {status}, sub_status: {sub_status:?}): {message}")]
    TidalApi {
        status: u16,
        sub_status: Option<u32>,
        message: String,
    },

    #[error("Unexpected response from Tidal (status {status}): {body}")]
    UnexpectedResponse { status: u16, body: String },

    #[error("Not authenticated: missing active session or access token")]
    Unauthorized,

    #[error("No refresh token available to refresh session")]
    MissingRefreshToken,

    #[error("Track is already in this playlist")]
    DuplicatePlaylistTrack,

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

impl ApiError {
    /// Construct an appropriate ApiError from an HTTP error status code and response body.
    pub fn from_http_response(status: u16, body: String) -> Self {
        if status == 401 {
            return Self::Unauthorized;
        }

        if let Ok(payload) = serde_json::from_str::<TidalApiErrorPayload>(&body) {
            let message = payload
                .user_message
                .or(payload.message)
                .or(payload.error_description)
                .or(payload.error)
                .unwrap_or_else(|| format!("HTTP status {status}"));

            return Self::TidalApi {
                status: payload.status.unwrap_or(status),
                sub_status: payload.sub_status,
                message,
            };
        }

        Self::UnexpectedResponse { status, body }
    }
}
