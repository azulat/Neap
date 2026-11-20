//! Authentication state machine.

use api::DeviceAuthResponse;

#[derive(Debug, Clone, Default)]
pub enum AuthState {
    #[default]
    CheckingSavedSession,
    LoggedOut {
        error: Option<String>,
    },
    Authorizing {
        auth_data: DeviceAuthResponse,
        is_polling: bool,
        status_msg: Option<String>,
        error: Option<String>,
    },
    Authenticated {
        user_id: u64,
        email: Option<String>,
        username: Option<String>,
        full_name: Option<String>,
        country_code: Option<String>,
    },
}

impl AuthState {
    pub fn is_authenticated(&self) -> bool {
        matches!(self, Self::Authenticated { .. })
    }

    pub fn user_email(&self) -> Option<&str> {
        match self {
            Self::Authenticated { email, .. } => email.as_deref(),
            _ => None,
        }
    }

    pub fn user_id(&self) -> Option<u64> {
        match self {
            Self::Authenticated { user_id, .. } => Some(*user_id),
            _ => None,
        }
    }

    pub fn user_display_name(&self) -> &str {
        match self {
            Self::Authenticated {
                full_name,
                username,
                email,
                ..
            } => full_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| username.as_deref().filter(|s| !s.trim().is_empty()))
                .or_else(|| email.as_deref().filter(|s| !s.trim().is_empty()))
                .unwrap_or("Tidal User"),
            _ => "Tidal User",
        }
    }
}
