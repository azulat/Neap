use reqwest::{Client, StatusCode};
use tracing::{debug, warn};

use crate::error::ApiError;
use crate::models::auth::{
    DeviceAuthPollStatus, DeviceAuthResponse, OAuthErrorResponse, TokenResponse,
};

/// Helper to build an OAuth POST request with form parameters, User-Agent, and optional Basic Auth.
fn build_oauth_post(
    http: &Client,
    config: &AuthConfig,
    url: &str,
    params: &[(&str, &str)],
) -> reqwest::RequestBuilder {
    let mut request = http
        .post(url)
        .header("User-Agent", "Neap/0.1.0")
        .form(&params);

    if let Some(ref secret) = config.client_secret {
        request = request.basic_auth(&config.client_id, Some(secret));
    }

    request
}

/// Active official TV and Auto client credentials.
/// Fire TV client ID supports Lossless, HiFi, and Master streaming.
pub const FIRE_TV_CLIENT_ID: &str = "7m7Ap0JC9j1cOM3n";
pub const FIRE_TV_CLIENT_SECRET: &str = "vRAdA108tlvkJpTsGZS8rGZ7xTlbJ0qaZ2K9saEzsgY=";

pub const ANDROID_TV_CLIENT_ID: &str = "4N3n6Q1x95LL5K7p";
pub const ANDROID_TV_CLIENT_SECRET: &str = "oKOXfJW371cX6xaZ0PyhgGNBdNLlBZd4AKKYougMjik=";

pub const ANDROID_AUTO_CLIENT_ID: &str = "zU4XHVVkc2tDPo4t";
pub const ANDROID_AUTO_CLIENT_SECRET: &str = "VJKhDFqJPqvsPVNBV6ukXTJmwlvbttP7wlMlrc72se4=";

pub const DEFAULT_SCOPE: &str = "r_usr w_usr";
pub const DEFAULT_AUTH_URL: &str = "https://auth.tidal.com/v1/oauth2";
pub const DEFAULT_API_URL: &str = "https://api.tidal.com/v1";

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub auth_base_url: String,
    pub api_base_url: String,
    pub scope: String,
}

impl Default for AuthConfig {
    fn default() -> Self {
        let client_id =
            std::env::var("TIDAL_CLIENT_ID").unwrap_or_else(|_| ANDROID_TV_CLIENT_ID.to_string());
        let client_secret = std::env::var("TIDAL_CLIENT_SECRET")
            .ok()
            .or_else(|| Some(ANDROID_TV_CLIENT_SECRET.to_string()));

        Self {
            client_id,
            client_secret,
            auth_base_url: DEFAULT_AUTH_URL.to_string(),
            api_base_url: DEFAULT_API_URL.to_string(),
            scope: DEFAULT_SCOPE.to_string(),
        }
    }
}

impl AuthConfig {
    pub fn android_tv() -> Self {
        Self::default()
    }

    pub fn fire_tv() -> Self {
        Self {
            client_id: FIRE_TV_CLIENT_ID.to_string(),
            client_secret: Some(FIRE_TV_CLIENT_SECRET.to_string()),
            ..Self::default()
        }
    }

    pub fn android_auto() -> Self {
        Self {
            client_id: ANDROID_AUTO_CLIENT_ID.to_string(),
            client_secret: Some(ANDROID_AUTO_CLIENT_SECRET.to_string()),
            ..Self::default()
        }
    }

    pub fn with_credentials(client_id: impl Into<String>, client_secret: Option<String>) -> Self {
        Self {
            client_id: client_id.into(),
            client_secret,
            ..Self::default()
        }
    }
}

/// Request a new device authorization code from Tidal.
///
/// Returns the device code, user code, and URL (`link.tidal.com`) for the user.
pub async fn request_device_authorization(
    http: &Client,
    config: &AuthConfig,
) -> Result<DeviceAuthResponse, ApiError> {
    let params = [
        ("client_id", config.client_id.as_str()),
        ("scope", config.scope.as_str()),
    ];

    // Primary endpoint: /device_authorization (RFC 8628 standard and modern Tidal endpoint)
    let primary_url = format!(
        "{}/device_authorization",
        config.auth_base_url.trim_end_matches('/')
    );
    debug!("Requesting device authorization from {}", primary_url);

    let response = build_oauth_post(http, config, &primary_url, &params)
        .send()
        .await?;

    if response.status() == StatusCode::NOT_FOUND {
        // Fallback endpoint: /device/auth
        let fallback_url = format!("{}/device/auth", config.auth_base_url.trim_end_matches('/'));
        warn!(
            "Primary endpoint returned 404, attempting fallback to {}",
            fallback_url
        );

        let fallback_response = build_oauth_post(http, config, &fallback_url, &params)
            .send()
            .await?;
        return handle_device_auth_response(fallback_response).await;
    }

    handle_device_auth_response(response).await
}

async fn handle_device_auth_response(
    response: reqwest::Response,
) -> Result<DeviceAuthResponse, ApiError> {
    let status = response.status();
    let text = response.text().await?;

    if status.is_success() {
        let auth_resp: DeviceAuthResponse = serde_json::from_str(&text)?;
        Ok(auth_resp)
    } else if let Ok(oauth_err) = serde_json::from_str::<OAuthErrorResponse>(&text) {
        Err(ApiError::TidalOAuth {
            error: oauth_err.error,
            error_description: oauth_err.error_description,
        })
    } else {
        Err(ApiError::UnexpectedResponse {
            status: status.as_u16(),
            body: text,
        })
    }
}

/// Poll the Tidal token endpoint once to check if the user authorized the device.
pub async fn poll_device_token(
    http: &Client,
    config: &AuthConfig,
    device_code: &str,
) -> Result<DeviceAuthPollStatus, ApiError> {
    let token_url = format!("{}/token", config.auth_base_url.trim_end_matches('/'));

    let params = [
        ("client_id", config.client_id.as_str()),
        ("device_code", device_code),
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("scope", config.scope.as_str()),
    ];

    let response = build_oauth_post(http, config, &token_url, &params)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;

    if status.is_success() {
        let token: TokenResponse = serde_json::from_str(&text)?;
        Ok(DeviceAuthPollStatus::Success(token))
    } else if status == StatusCode::BAD_REQUEST
        || status == StatusCode::UNAUTHORIZED
        || status == StatusCode::FORBIDDEN
    {
        if let Ok(oauth_err) = serde_json::from_str::<OAuthErrorResponse>(&text) {
            match oauth_err.error.as_str() {
                "authorization_pending" => Ok(DeviceAuthPollStatus::Pending),
                "slow_down" => Ok(DeviceAuthPollStatus::SlowDown),
                "expired_token" => Ok(DeviceAuthPollStatus::Expired),
                "access_denied" => Ok(DeviceAuthPollStatus::Denied),
                _ => Err(ApiError::TidalOAuth {
                    error: oauth_err.error,
                    error_description: oauth_err.error_description,
                }),
            }
        } else {
            Err(ApiError::UnexpectedResponse {
                status: status.as_u16(),
                body: text,
            })
        }
    } else {
        Err(ApiError::UnexpectedResponse {
            status: status.as_u16(),
            body: text,
        })
    }
}

/// Refresh an expired access token using the stored refresh token.
pub async fn refresh_access_token(
    http: &Client,
    config: &AuthConfig,
    refresh_token: &str,
) -> Result<TokenResponse, ApiError> {
    let token_url = format!("{}/token", config.auth_base_url.trim_end_matches('/'));

    let params = [
        ("client_id", config.client_id.as_str()),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ];

    let response = build_oauth_post(http, config, &token_url, &params)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;

    if status.is_success() {
        let token: TokenResponse = serde_json::from_str(&text)?;
        Ok(token)
    } else if let Ok(oauth_err) = serde_json::from_str::<OAuthErrorResponse>(&text) {
        Err(ApiError::TidalOAuth {
            error: oauth_err.error,
            error_description: oauth_err.error_description,
        })
    } else {
        Err(ApiError::UnexpectedResponse {
            status: status.as_u16(),
            body: text,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_live_tidal_device_code_request() {
        let http = Client::new();
        let config = AuthConfig::default();
        let resp = request_device_authorization(&http, &config).await;
        assert!(
            resp.is_ok(),
            "Failed to get device code from Tidal: {:?}",
            resp.err()
        );
        let auth = resp.unwrap();
        assert!(!auth.device_code.is_empty());
        assert!(!auth.user_code.is_empty());
        assert!(auth.auth_url().contains("link.tidal.com"));
    }
}
