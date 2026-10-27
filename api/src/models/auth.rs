use serde::{Deserialize, Serialize};

/// Response payload from Tidal's OAuth 2.0 device authorization endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default)]
    pub verification_uri_complete: Option<String>,
    pub expires_in: u64,
    pub interval: u64,
}

impl DeviceAuthResponse {
    /// Return the full URL for the user to visit to authorize the device.
    ///
    /// If `verification_uri_complete` is provided (e.g. `link.tidal.com/ABCD`),
    /// that URL is returned. Otherwise, appends `user_code` to `verification_uri`.
    pub fn auth_url(&self) -> String {
        if let Some(ref complete) = self.verification_uri_complete {
            if complete.starts_with("http://") || complete.starts_with("https://") {
                complete.clone()
            } else {
                format!("https://{complete}")
            }
        } else if self.verification_uri.starts_with("http://")
            || self.verification_uri.starts_with("https://")
        {
            format!(
                "{}/{}",
                self.verification_uri.trim_end_matches('/'),
                self.user_code
            )
        } else {
            format!(
                "https://{}/{}",
                self.verification_uri.trim_end_matches('/'),
                self.user_code
            )
        }
    }
}

/// Token response returned once the device is authorized or refreshed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    pub token_type: String,
    pub expires_in: u64,
    #[serde(default)]
    pub user: Option<UserInfo>,
}

/// Tidal user profile information returned on token exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    pub user_id: u64,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub full_name: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
}

/// Error body returned by Tidal's OAuth token endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthErrorResponse {
    pub error: String,
    #[serde(default)]
    pub error_description: Option<String>,
    #[serde(default)]
    pub sub_status: Option<u32>,
}

/// Status of a device token poll request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceAuthPollStatus {
    /// User has not completed web authorization yet. Keep polling.
    Pending,
    /// Client is polling too quickly; increase interval slightly.
    SlowDown,
    /// The device code has expired. A new authorization flow must be started.
    Expired,
    /// The user explicitly denied authorization.
    Denied,
    /// Authorization succeeded and tokens are available.
    Success(TokenResponse),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_device_auth_response_deserialization() {
        let json = r#"{
            "deviceCode": "dev-12345",
            "userCode": "ABCD",
            "verificationUri": "link.tidal.com",
            "verificationUriComplete": "link.tidal.com/ABCD",
            "expiresIn": 300,
            "interval": 5
        }"#;

        let parsed: DeviceAuthResponse = serde_json::from_str(json).expect("deserialize failed");
        assert_eq!(parsed.device_code, "dev-12345");
        assert_eq!(parsed.user_code, "ABCD");
        assert_eq!(parsed.auth_url(), "https://link.tidal.com/ABCD");
        assert_eq!(parsed.expires_in, 300);
        assert_eq!(parsed.interval, 5);
    }

    #[test]
    fn test_device_auth_url_fallback() {
        let resp = DeviceAuthResponse {
            device_code: "dev".into(),
            user_code: "XYZ9".into(),
            verification_uri: "link.tidal.com".into(),
            verification_uri_complete: None,
            expires_in: 300,
            interval: 5,
        };
        assert_eq!(resp.auth_url(), "https://link.tidal.com/XYZ9");
    }

    #[test]
    fn test_token_response_deserialization() {
        let json = r#"{
            "access_token": "acc-token-xyz",
            "refresh_token": "ref-token-xyz",
            "token_type": "Bearer",
            "expires_in": 604800,
            "user": {
                "userId": 98765432,
                "email": "user@example.com",
                "countryCode": "US"
            }
        }"#;

        let token: TokenResponse = serde_json::from_str(json).expect("deserialize failed");
        assert_eq!(token.access_token, "acc-token-xyz");
        assert_eq!(token.refresh_token.as_deref(), Some("ref-token-xyz"));
        assert_eq!(token.user.as_ref().map(|u| u.user_id), Some(98765432));
    }
}
