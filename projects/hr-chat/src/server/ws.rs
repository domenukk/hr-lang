//! 🔌 WebSocket upgrade handshake, frame loop, and real-time chat command handlers.

use std::{
    io::{self, Cursor, Read, Write},
    net::TcpStream,
    sync::{Arc, Mutex},
};

use crate::{
    hr_engine::{default_hr_files_path, HrEngine},
    models::{ChatId, ChatState, RoomAccessError},
    router::{escape_json_string, get_websocket_key},
    websocket,
};

/// Strongly-typed payload for a WebSocket `"send"` command.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct WsSendPayload {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub room: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, serde::Deserialize)]
struct WsRawRequest {
    #[serde(default)]
    action: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    room: String,
    #[serde(default)]
    content: String,
}

#[derive(serde::Serialize)]
struct WsReactionPayload<'a> {
    emoji: &'a str,
    user_id: ChatId,
}

#[derive(serde::Serialize)]
struct WsHistoryMessage<'a> {
    id: ChatId,
    sender: &'a str,
    content: &'a str,
    timestamp: u64,
    is_memo: bool,
    reactions: Vec<WsReactionPayload<'a>>,
}

#[derive(serde::Serialize)]
struct WsHistoryResponse<'a> {
    messages: Vec<WsHistoryMessage<'a>>,
}

struct PrefixedStream {
    prefix: Cursor<Vec<u8>>,
    stream: TcpStream,
}

impl PrefixedStream {
    fn new(leftover: Vec<u8>, stream: TcpStream) -> Self {
        Self {
            prefix: Cursor::new(leftover),
            stream,
        }
    }
}

impl Read for PrefixedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let pos = self.prefix.position() as usize;
        if pos < self.prefix.get_ref().len() {
            return self.prefix.read(buf);
        }
        self.stream.read(buf)
    }
}

impl Write for PrefixedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// Runs slash-command execution or HR-Lang message moderation on outgoing room content.
pub(crate) fn format_and_moderate_room_content(
    content: &str,
    username: &str,
    role_str: &str,
    state: &ChatState,
) -> Result<String, String> {
    let engine = HrEngine::new(default_hr_files_path());
    let is_cmd = match engine.check_is_command(content, state) {
        Ok(flag) => flag,
        Err(e) => {
            eprintln!("⚠️ Command check error: {}", e);
            false
        }
    };

    if is_cmd {
        let parts: Vec<&str> = content.splitn(2, ' ').collect();
        let cmd = parts[0];
        let args = match parts.get(1) {
            Some(&rest) => rest,
            None => "",
        };
        engine
            .execute_slash_command(cmd, args, username, state)
            .map_err(|e| {
                eprintln!("❌ HR-lang slash command error: {}", e);
                format!("HR-lang error: {}", e)
            })
    } else {
        engine
            .moderate_chat_message(content, role_str, state)
            .map_err(|e| {
                eprintln!("❌ HR-lang moderation error: {}", e);
                format!("HR-lang error: {}", e)
            })
    }
}

/// Performs the WebSocket handshake and enters the message loop while preserving any
/// pipelined WebSocket frame bytes already read after `\r\n\r\n`.
pub(crate) fn handle_websocket_upgrade(
    mut stream: TcpStream,
    leftover_bytes: Vec<u8>,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> Result<(), String> {
    let ws_key =
        get_websocket_key(headers).ok_or_else(|| "Missing Sec-WebSocket-Key header".to_string())?;

    let accept = websocket::compute_accept_key(&ws_key);
    let handshake_response = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {}\r\n\r\n",
        accept
    );

    stream
        .write_all(handshake_response.as_bytes())
        .map_err(|e| format!("Failed to send WS handshake: {}", e))?;
    stream
        .flush()
        .map_err(|e| format!("Failed to flush WS handshake: {}", e))?;

    let mut prefixed = PrefixedStream::new(leftover_bytes, stream);
    websocket_loop(&mut prefixed, state)
}

/// Main WebSocket message loop — reads masked client frames and dispatches commands.
fn websocket_loop<S: Read + Write>(
    stream: &mut S,
    state: &Arc<Mutex<ChatState>>,
) -> Result<(), String> {
    loop {
        let frame = match websocket::read_frame(stream) {
            Ok(f) => f,
            Err(err) => {
                eprintln!("ℹ️ WebSocket connection closed: {}", err);
                return Ok(());
            }
        };

        match frame.opcode {
            websocket::Opcode::Close => {
                if let Err(e) = websocket::write_frame(stream, websocket::Opcode::Close, &[]) {
                    eprintln!("⚠️ Failed to send WebSocket Close frame: {}", e);
                }
                return Ok(());
            }
            websocket::Opcode::Ping => {
                if let Err(e) =
                    websocket::write_frame(stream, websocket::Opcode::Pong, &frame.payload)
                {
                    eprintln!("⚠️ Failed to send WebSocket Pong frame: {}", e);
                }
            }
            websocket::Opcode::Text => {
                let text = String::from_utf8_lossy(&frame.payload).to_string();
                let response = handle_ws_message(&text, state);
                if let Err(e) =
                    websocket::write_frame(stream, websocket::Opcode::Text, response.as_bytes())
                {
                    eprintln!("⚠️ Failed to send WebSocket Text frame: {}", e);
                }
            }
            websocket::Opcode::Pong => {}
            websocket::Opcode::Binary | websocket::Opcode::Continuation => {
                eprintln!("⚠️ Unsupported WebSocket frame opcode: {:?}", frame.opcode);
            }
        }
    }
}

/// Handles a single WebSocket text message (JSON command).
pub fn handle_ws_message(message: &str, state: &Arc<Mutex<ChatState>>) -> String {
    let parsed: WsRawRequest = match serde_json::from_str(message) {
        Ok(v) => v,
        Err(e) => {
            return format!(
                r#"{{"error":"Invalid JSON: {}"}}"#,
                escape_json_string(&e.to_string())
            );
        }
    };

    match parsed.action.as_str() {
        "send" => ws_handle_send(
            &WsSendPayload {
                token: parsed.token,
                room: parsed.room,
                content: parsed.content,
            },
            state,
        ),
        "join" => ws_handle_join(&parsed.token, &parsed.room, state),
        "leave" => ws_handle_leave(&parsed.token, &parsed.room, state),
        "history" => ws_handle_history(&parsed.token, &parsed.room, state),
        other => format!(
            r#"{{"error":"Unknown action: {}"}}"#,
            escape_json_string(other)
        ),
    }
}

/// WebSocket handler for sending a message.
pub fn ws_handle_send(payload: &WsSendPayload, state: &Arc<Mutex<ChatState>>) -> String {
    let token = payload.token.as_str();
    let room = payload.room.as_str();
    let content = payload.content.as_str();

    let mut state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return r#"{"error":"Internal server error"}"#.to_string();
        }
    };

    let user_id = match state.authenticate(token) {
        Ok(id) => id,
        Err(e) => return format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
    };

    let (username, role_str) = {
        let user = match state.find_user(user_id) {
            Some(u) => u,
            None => return r#"{"error":"User not found"}"#.to_string(),
        };
        (user.username.clone(), user.role.to_string())
    };

    let formatted_content =
        match format_and_moderate_room_content(content, &username, &role_str, &state) {
            Ok(out) => out,
            Err(e) => return format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
        };

    match state.send_room_message(user_id, room, &formatted_content, false) {
        Ok(msg_id) => format!(r#"{{"ok":true,"message_id":{}}}"#, msg_id),
        Err(e) => format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
    }
}

/// WebSocket handler for joining a room.
fn ws_handle_join(token: &str, room: &str, state: &Arc<Mutex<ChatState>>) -> String {
    let mut state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return r#"{"error":"Internal server error"}"#.to_string();
        }
    };

    let user_id = match state.authenticate(token) {
        Ok(id) => id,
        Err(e) => return format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
    };

    match state.join_room(room, user_id) {
        Ok(()) => r#"{"ok":true}"#.to_string(),
        Err(e) => format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
    }
}

/// WebSocket handler for leaving a room.
fn ws_handle_leave(token: &str, room: &str, state: &Arc<Mutex<ChatState>>) -> String {
    let mut state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return r#"{"error":"Internal server error"}"#.to_string();
        }
    };

    let user_id = match state.authenticate(token) {
        Ok(id) => id,
        Err(e) => return format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
    };

    match state.leave_room(room, user_id) {
        Ok(()) => r#"{"ok":true}"#.to_string(),
        Err(e) => format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
    }
}

/// WebSocket handler for fetching message history (requires valid token and room access).
fn ws_handle_history(token: &str, room: &str, state: &Arc<Mutex<ChatState>>) -> String {
    let state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return r#"{"error":"Internal server error"}"#.to_string();
        }
    };

    let user_id = match state.authenticate(token) {
        Ok(id) => id,
        Err(e) => return format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
    };

    if let Err(err) = state.verify_room_read_access(user_id, room) {
        let msg = match err {
            RoomAccessError::UserNotFound => "User not found".to_string(),
            RoomAccessError::RoomNotFound(r) => format!("Room '{}' not found", r),
            RoomAccessError::Forbidden(m) => m,
        };
        return format!(r#"{{"error":"{}"}}"#, escape_json_string(&msg));
    }

    let messages: Vec<WsHistoryMessage<'_>> = state
        .room_history(room)
        .iter()
        .map(|m| WsHistoryMessage {
            id: m.id,
            sender: &m.sender_name,
            content: &m.content,
            timestamp: m.timestamp,
            is_memo: m.is_memo,
            reactions: m
                .reactions
                .iter()
                .map(|r| WsReactionPayload {
                    emoji: &r.emoji,
                    user_id: r.user_id,
                })
                .collect(),
        })
        .collect();

    let response = WsHistoryResponse { messages };
    match serde_json::to_string(&response) {
        Ok(json) => json,
        Err(e) => format!(r#"{{"error":"{}"}}"#, escape_json_string(&e.to_string())),
    }
}
