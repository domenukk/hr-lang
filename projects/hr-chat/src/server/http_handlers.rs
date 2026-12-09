//! 🌐 HTTP JSON API endpoint handlers for HR-Chat.

use std::sync::{Arc, Mutex, MutexGuard};

use serde::de::DeserializeOwned;

use super::{percent_decode, ws::format_and_moderate_room_content};
use crate::{
    auth,
    models::{ChatId, ChatState, RoomAccessError, UserRole, UserStatus},
    router::{escape_json_string, get_auth_header, http_response},
};

fn json_error_response(status: u16, msg: &str) -> String {
    http_response(
        status,
        "application/json",
        &format!(r#"{{"error":"{}"}}"#, escape_json_string(msg)),
    )
}

fn parse_json_body<T: DeserializeOwned>(body: &str) -> Result<T, String> {
    serde_json::from_str(body).map_err(|e| {
        http_response(
            400,
            "application/json",
            &format!(
                r#"{{"error":"Invalid JSON: {}"}}"#,
                escape_json_string(&e.to_string())
            ),
        )
    })
}

fn lock_chat_state(state: &Arc<Mutex<ChatState>>) -> Result<MutexGuard<'_, ChatState>, String> {
    state.lock().map_err(|e| {
        eprintln!("❌ State lock error: {}", e);
        http_response(
            500,
            "application/json",
            r#"{"error":"Internal server error"}"#,
        )
    })
}

fn require_bearer_token(headers: &[(String, String)]) -> Result<String, String> {
    extract_token_from_headers(headers)
        .ok_or_else(|| http_response(401, "application/json", r#"{"error":"Missing auth token"}"#))
}

fn authenticate_user(state: &ChatState, token: &str) -> Result<ChatId, String> {
    auth::validate_token(state, token).map_err(|e| json_error_response(401, &e))
}

fn serialize_pretty_response<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_string_pretty(value) {
        Ok(j) => http_response(200, "application/json", &j),
        Err(e) => json_error_response(500, &e.to_string()),
    }
}

#[derive(serde::Serialize)]
struct RoomSummary<'a> {
    name: &'a str,
    topic: &'a str,
    members: usize,
    read_only: bool,
}

#[derive(serde::Serialize)]
struct RoomMessageSummary<'a> {
    id: ChatId,
    sender: &'a str,
    content: &'a str,
    timestamp: u64,
    is_memo: bool,
}

#[derive(serde::Serialize)]
struct UserProfileSummary<'a> {
    id: ChatId,
    username: &'a str,
    role: String,
    status: String,
    bio: &'a str,
}

/// GET /api/rooms — list all rooms.
pub fn handle_api_rooms(state: &Arc<Mutex<ChatState>>) -> String {
    let state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let rooms: Vec<RoomSummary<'_>> = state
        .list_rooms()
        .iter()
        .map(|r| RoomSummary {
            name: &r.name,
            topic: &r.topic,
            members: r.members.len(),
            read_only: r.read_only,
        })
        .collect();
    serialize_pretty_response(&rooms)
}

/// `GET /api/messages/<room>` — message history for a room (requires auth + room access).
pub fn handle_api_messages(
    state: &Arc<Mutex<ChatState>>,
    headers: &[(String, String)],
    room_name: &str,
) -> String {
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let room_name_decoded = percent_decode(room_name);
    if let Err(err) = state.verify_room_read_access(user_id, &room_name_decoded) {
        return match err {
            RoomAccessError::UserNotFound => json_error_response(401, "User not found"),
            RoomAccessError::RoomNotFound(name) => {
                json_error_response(404, &format!("Room '{}' not found", name))
            }
            RoomAccessError::Forbidden(msg) => json_error_response(403, &msg),
        };
    }
    let messages: Vec<RoomMessageSummary<'_>> = state
        .room_history(&room_name_decoded)
        .iter()
        .map(|m| RoomMessageSummary {
            id: m.id,
            sender: &m.sender_name,
            content: &m.content,
            timestamp: m.timestamp,
            is_memo: m.is_memo,
        })
        .collect();
    serialize_pretty_response(&messages)
}

/// GET /api/users — list all users (requires auth; never exposes session tokens).
pub fn handle_api_users(headers: &[(String, String)], state: &Arc<Mutex<ChatState>>) -> String {
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = authenticate_user(&state, &token) {
        return resp;
    }
    let users: Vec<UserProfileSummary<'_>> = state
        .users
        .iter()
        .map(|u| UserProfileSummary {
            id: u.id,
            username: &u.username,
            role: u.role.to_string(),
            status: u.status.to_string(),
            bio: &u.bio,
        })
        .collect();
    serialize_pretty_response(&users)
}

fn default_employee_role() -> String {
    String::from("employee")
}

/// POST /api/register — register a new user (privileged `manager`/`hr` roles require HR admin auth).
pub fn handle_api_register(
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        username: String,
        #[serde(default = "default_employee_role")]
        role: String,
    }
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let Some(parsed_role) = UserRole::from_str_ci(&req.role) else {
        return json_error_response(
            400,
            &format!(
                "❌ Unknown role '{}'. Valid roles: intern, employee, manager, hr",
                req.role
            ),
        );
    };
    let mut state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if parsed_role.can_moderate() {
        let is_authorized_hr = match extract_token_from_headers(headers) {
            Some(tok) => match state.authenticate(&tok) {
                Ok(uid) => state.find_user(uid).is_some_and(|u| u.role == UserRole::Hr),
                Err(err) => {
                    eprintln!("⚠️ Privileged registration auth rejected: {}", err);
                    false
                }
            },
            None => false,
        };
        if !is_authorized_hr {
            return json_error_response(
                403,
                "Privileged role registration ('manager' or 'hr') requires HR authorization",
            );
        }
    }
    match auth::register_and_login(&mut state, &req.username, &req.role) {
        Ok(result) => http_response(
            201,
            "application/json",
            &format!(
                r#"{{"user_id":{},"token":"{}","message":"Welcome aboard! 🎉"}}"#,
                result.user_id,
                escape_json_string(&result.token)
            ),
        ),
        Err(e) => json_error_response(400, &e),
    }
}

/// POST /api/login — log in with a token.
pub fn handle_api_login(body: &str, state: &Arc<Mutex<ChatState>>) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        token: String,
    }
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    match auth::validate_token(&state, &req.token) {
        Ok(user_id) => {
            let Some(user) = state.find_user(user_id) else {
                return json_error_response(404, "User not found");
            };
            http_response(
                200,
                "application/json",
                &format!(
                    r#"{{"user_id":{},"username":"{}"}}"#,
                    user_id,
                    escape_json_string(&user.username)
                ),
            )
        }
        Err(e) => json_error_response(401, &e),
    }
}

/// POST /api/send — send a message to a room.
pub fn handle_api_send_message(
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        room: String,
        content: String,
        #[serde(default)]
        is_memo: bool,
    }
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let mut state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let (username, role_str) = match state.find_user(user_id) {
        Some(u) => (u.username.clone(), u.role.to_string()),
        None => return json_error_response(404, "User not found"),
    };
    let moderated =
        match format_and_moderate_room_content(&req.content, &username, &role_str, &state) {
            Ok(out) => out,
            Err(e) => return json_error_response(400, &e),
        };
    match state.send_room_message(user_id, &req.room, &moderated, req.is_memo) {
        Ok(msg_id) => http_response(
            201,
            "application/json",
            &format!(r#"{{"message_id":{},"ok":true}}"#, msg_id),
        ),
        Err(e) => json_error_response(400, &e),
    }
}

/// POST /api/join — join a room.
pub fn handle_api_join_room(
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        room: String,
    }
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let mut state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match state.join_room(&req.room, user_id) {
        Ok(()) => http_response(200, "application/json", r#"{"ok":true}"#),
        Err(e) => json_error_response(400, &e),
    }
}

/// POST /api/leave — leave a room.
pub fn handle_api_leave_room(
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        room: String,
    }
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let mut state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match state.leave_room(&req.room, user_id) {
        Ok(()) => http_response(200, "application/json", r#"{"ok":true}"#),
        Err(e) => json_error_response(400, &e),
    }
}

/// POST /api/create-room — create a new room.
pub fn handle_api_create_room(
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        name: String,
        topic: String,
    }
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let mut state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match state.create_room(&req.name, &req.topic, user_id) {
        Ok(()) => http_response(
            201,
            "application/json",
            r#"{"ok":true,"message":"Room created! 🏢"}"#,
        ),
        Err(e) => json_error_response(400, &e),
    }
}

/// POST /api/send-private — send a private message.
pub fn handle_api_send_private(
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        recipient_id: ChatId,
        content: String,
    }
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let mut state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match state.send_private_message(user_id, req.recipient_id, &req.content) {
        Ok(msg_id) => http_response(
            201,
            "application/json",
            &format!(r#"{{"message_id":{},"ok":true}}"#, msg_id),
        ),
        Err(e) => json_error_response(400, &e),
    }
}

/// POST /api/react — add a reaction to a message.
pub fn handle_api_react(
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        message_id: ChatId,
        emoji: String,
    }
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let mut state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match state.add_reaction(req.message_id, user_id, &req.emoji) {
        Ok(()) => http_response(200, "application/json", r#"{"ok":true}"#),
        Err(e) => json_error_response(400, &e),
    }
}

/// POST /api/status — update user status.
pub fn handle_api_status(
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    #[derive(serde::Deserialize)]
    struct Req {
        status: String,
    }
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let req: Req = match parse_json_body(body) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let new_status = match UserStatus::from_str_ci(&req.status) {
        Some(s) => s,
        None => {
            return http_response(
                400,
                "application/json",
                r#"{"error":"Invalid status. Use: available, in-meeting, ghosted"}"#,
            )
        }
    };
    let mut state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match state.set_user_status(user_id, new_status) {
        Ok(()) => http_response(200, "application/json", r#"{"ok":true}"#),
        Err(e) => json_error_response(400, &e),
    }
}

/// GET /api/profile — get the current user's profile.
pub fn handle_api_profile(headers: &[(String, String)], state: &Arc<Mutex<ChatState>>) -> String {
    let token = match require_bearer_token(headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let state = match lock_chat_state(state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let user_id = match authenticate_user(&state, &token) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match state.find_user(user_id) {
        Some(user) => {
            let profile = UserProfileSummary {
                id: user.id,
                username: &user.username,
                role: user.role.to_string(),
                status: user.status.to_string(),
                bio: &user.bio,
            };
            serialize_pretty_response(&profile)
        }
        None => http_response(404, "application/json", r#"{"error":"User not found"}"#),
    }
}

/// Extracts the auth token from headers (Bearer or raw).
fn extract_token_from_headers(headers: &[(String, String)]) -> Option<String> {
    let auth_header = get_auth_header(headers)?;
    auth::extract_bearer_token(&auth_header).map(|s| s.to_string())
}
