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
}
