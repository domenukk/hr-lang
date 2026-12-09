//! 🔐 Authentication module for HR-Chat.
//!
//! Simple token-based authentication — just corporate enough.

use crate::models::{ChatId, ChatState, UserRole};

/// Result of a successful login.
#[derive(Debug)]
pub struct AuthResult {
    /// The user's ID.
    pub user_id: ChatId,
    /// The bearer token.
    pub token: String,
}

/// Attempts to register a new user and log them in.
pub fn register_and_login(
    state: &mut ChatState,
    username: &str,
    role_str: &str,
) -> Result<AuthResult, String> {
    let role = UserRole::from_str_ci(role_str).ok_or_else(|| {
        format!(
            "❌ Unknown role '{}'. Valid roles: intern, employee, manager, hr",
            role_str
        )
    })?;
    let (user_id, token) = state.register_user(username, role)?;
    Ok(AuthResult { user_id, token })
}

/// Validates a token and returns the associated user ID.
pub fn validate_token(state: &ChatState, token: &str) -> Result<ChatId, String> {
    state.authenticate(token)
}

/// Extracts a bearer token from an HTTP Authorization header value.
/// Expects format: `"Bearer <token>"`
pub fn extract_bearer_token(auth_header: &str) -> Option<&str> {
    let trimmed = auth_header.trim();
    if let Some(token) = trimmed.strip_prefix("Bearer ") {
        let token = token.trim();
        if token.is_empty() {
            None
        } else {
            Some(token)
        }
    } else {
        // Also accept raw token without "Bearer " prefix
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }
}
