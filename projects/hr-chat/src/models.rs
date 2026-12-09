//! 📋 Data models for the HR-Chat platform.
//!
//! All core data structures: Users, Rooms, Messages, Reactions.

use std::{fmt, fs::File, io::Read};

use serde::{Deserialize, Serialize};

const SESSION_TOKEN_RANDOM_BYTES: usize = 32;

/// Generates a 256-bit (64-hex-char) unpredictable session token from `/dev/urandom`.
fn mint_session_token_hex() -> Result<String, String> {
    let mut urandom = File::open("/dev/urandom")
        .map_err(|e| format!("Failed to open /dev/urandom for token generation: {e}"))?;
    let mut raw = [0u8; SESSION_TOKEN_RANDOM_BYTES];
    urandom
        .read_exact(&mut raw)
        .map_err(|e| format!("Failed to read CSPRNG bytes from /dev/urandom: {e}"))?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(SESSION_TOKEN_RANDOM_BYTES * 2);
    for byte in raw {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    Ok(out)
}

/// Constant-time string equality check for bearer tokens.
fn constant_time_token_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() || ab.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Structured room-read authorization failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomAccessError {
    /// Authenticated user ID does not exist.
    UserNotFound,
    /// Target room does not exist.
    RoomNotFound(String),
    /// User is not permitted to read messages in the target room.
    Forbidden(String),
}

/// Unique identifier type used across the chat platform.
pub type ChatId = u64;

/// The role a user holds in the corporate hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UserRole {
    /// Fresh meat — limited permissions.
    Intern,
    /// Regular worker drone.
    Employee,
    /// Middle management — can moderate.
    Manager,
    /// The all-seeing eye — full permissions.
    Hr,
}

impl fmt::Display for UserRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UserRole::Intern => write!(f, "Intern"),
            UserRole::Employee => write!(f, "Employee"),
            UserRole::Manager => write!(f, "Manager"),
            UserRole::Hr => write!(f, "HR"),
        }
    }
}

impl UserRole {
    /// Parses a role from a string, case-insensitive.
    pub fn from_str_ci(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "intern" => Some(UserRole::Intern),
            "employee" => Some(UserRole::Employee),
            "manager" => Some(UserRole::Manager),
            "hr" => Some(UserRole::Hr),
            _ => None,
        }
    }

    /// Returns the permission level (higher = more power).
    pub fn permission_level(self) -> u8 {
        match self {
            UserRole::Intern => 1,
            UserRole::Employee => 2,
            UserRole::Manager => 3,
            UserRole::Hr => 4,
        }
    }

    /// Whether this role can moderate chat (delete messages, mute users).
    pub fn can_moderate(self) -> bool {
        matches!(self, UserRole::Manager | UserRole::Hr)
    }

    /// Whether this role can create rooms.
    pub fn can_create_rooms(self) -> bool {
        matches!(self, UserRole::Employee | UserRole::Manager | UserRole::Hr)
    }

    /// Whether this role can send private messages.
    pub fn can_send_private(self) -> bool {
        // Interns must earn the privilege
        self.permission_level() >= 2
    }
}

/// A user's online status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UserStatus {
    /// Ready and willing to chat.
    Available,
    /// Trapped in a meeting.
    InMeeting,
    /// Pretending not to exist.
    Ghosted,
}

impl fmt::Display for UserStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UserStatus::Available => write!(f, "Available"),
            UserStatus::InMeeting => write!(f, "In Meeting"),
            UserStatus::Ghosted => write!(f, "Ghosted"),
        }
    }
}

impl UserStatus {
    /// Parses a status from a string, case-insensitive.
    pub fn from_str_ci(s: &str) -> Option<Self> {
        match s.to_lowercase().replace(['-', '_'], " ").trim() {
            "available" => Some(UserStatus::Available),
            "in meeting" | "inmeeting" | "in_meeting" | "in-meeting" => Some(UserStatus::InMeeting),
            "ghosted" => Some(UserStatus::Ghosted),
            _ => None,
        }
    }
}

/// A registered chat user profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    /// Unique user ID.
    pub id: ChatId,
    /// Display name.
    pub username: String,
    /// Corporate role.
    pub role: UserRole,
    /// Current status.
    pub status: UserStatus,
    /// Authentication token (simple bearer token).
    pub token: String,
    /// Bio / status message.
    pub bio: String,
}

impl fmt::Display for UserProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "👤 {} [{}] — {} | {}",
            self.username, self.id, self.role, self.status
        )
    }
}

/// An emoji reaction on a message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reaction {
    /// The emoji character(s).
    pub emoji: String,
    /// User ID who reacted.
    pub user_id: ChatId,
}

/// A chat message (public room or private DM).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Unique message ID.
    pub id: ChatId,
    /// ID of the sender.
    pub sender_id: ChatId,
    /// Sender's display name at time of send.
    pub sender_name: String,
    /// Room name (empty for private messages).
    pub room: String,
    /// Recipient user ID for private messages (0 for room messages).
    pub recipient_id: ChatId,
    /// The message content (after moderation filtering).
    pub content: String,
    /// Timestamp (simple incrementing counter for ordering).
    pub timestamp: u64,
    /// Whether this message was formatted as an interoffice memo.
    pub is_memo: bool,
    /// Reactions on this message.
    pub reactions: Vec<Reaction>,
}

impl fmt::Display for ChatMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_memo {
            write!(
                f,
                "📝 MEMO #{} — From: {} | {}: {}",
                self.id, self.sender_name, self.room, self.content
            )
        } else {
            write!(f, "[{}] {}: {}", self.room, self.sender_name, self.content)
        }
    }
}

/// A chat room.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRoom {
    /// Room name (unique identifier).
    pub name: String,
    /// Description / topic.
    pub topic: String,
    /// User IDs of members in this room.
    pub members: Vec<ChatId>,
    /// Whether the room is read-only for non-moderators.
    pub read_only: bool,
}

impl fmt::Display for ChatRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "🏢 {} — {} ({} members)",
            self.name,
            self.topic,
            self.members.len()
        )
    }
}

/// A notification for a user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    /// ID of the user receiving the notification.
    pub user_id: ChatId,
    /// The notification content.
    pub content: String,
    /// Whether the notification has been read.
    pub read: bool,
}

/// The complete state of the HR-Chat platform (serializable for persistence).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatState {
    /// All registered users.
    pub users: Vec<UserProfile>,
    /// All chat rooms.
    pub rooms: Vec<ChatRoom>,
    /// All messages (room messages + DMs).
    pub messages: Vec<ChatMessage>,
    /// Pending notifications.
    pub notifications: Vec<Notification>,
    /// Next auto-increment ID for users.
    pub next_user_id: ChatId,
    /// Next auto-increment ID for messages.
    pub next_message_id: ChatId,
    /// Global timestamp counter for message ordering.
    pub timestamp_counter: u64,
}

impl Default for ChatState {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatState {
    /// Creates a new chat state with default rooms.
    pub fn new() -> Self {
        Self {
            users: Vec::new(),
            rooms: vec![
                ChatRoom {
                    name: "The Watercooler".to_string(),
                    topic: "General chit-chat and gossip".to_string(),
                    members: Vec::new(),
                    read_only: false,
                },
                ChatRoom {
                    name: "Executive Lounge".to_string(),
                    topic: "For managers and above — no interns allowed".to_string(),
                    members: Vec::new(),
                    read_only: false,
                },
                ChatRoom {
                    name: "The Complaint Box".to_string(),
                    topic: "Submit your grievances here. HR is watching.".to_string(),
                    members: Vec::new(),
                    read_only: false,
                },
                ChatRoom {
                    name: "Break Room".to_string(),
                    topic: "Lunch plans, snack reviews, and microwave etiquette".to_string(),
                    members: Vec::new(),
                    read_only: false,
                },
                ChatRoom {
                    name: "HR Announcements".to_string(),
                    topic: "Official HR communications — read-only for non-HR".to_string(),
                    members: Vec::new(),
                    read_only: true,
                },
            ],
            messages: Vec::new(),
            notifications: Vec::new(),
            next_user_id: 1,
            next_message_id: 1,
            timestamp_counter: 1,
        }
    }

    /// Registers a new user and returns their ID and token.
    pub fn register_user(
        &mut self,
        username: &str,
        role: UserRole,
    ) -> Result<(ChatId, String), String> {
        if username.trim().is_empty() {
            return Err("❌ HR Policy Violation: Username cannot be empty".to_string());
        }
        if self.users.iter().any(|u| u.username == username) {
            return Err(format!(
                "❌ HR Policy Violation: Username '{}' is already taken",
                username
            ));
        }
        let token = mint_session_token_hex()?;
        let id = self.next_user_id;
        self.next_user_id += 1;
        self.users.push(UserProfile {
            id,
            username: username.to_string(),
            role,
            status: UserStatus::Available,
            token: token.clone(),
            bio: String::new(),
        });
        // Auto-join default rooms
        for room in &mut self.rooms {
            if room.name == "The Watercooler" || room.name == "Break Room" {
                room.members.push(id);
            }
        }
        Ok((id, token))
    }

    /// Authenticates a user by token and returns their user ID.
    pub fn authenticate(&self, token: &str) -> Result<ChatId, String> {
        let mut matched_id: Option<ChatId> = None;
        for user in &self.users {
            if constant_time_token_eq(&user.token, token) {
                matched_id = Some(user.id);
            }
        }
        matched_id.ok_or_else(|| {
            "❌ Authentication Failed: Invalid token — your badge doesn't work here".to_string()
        })
    }

    /// Verifies that `user_id` is authorized to read message history for `room_name`.
    pub fn verify_room_read_access(
        &self,
        user_id: ChatId,
        room_name: &str,
    ) -> Result<(), RoomAccessError> {
        if self.find_user(user_id).is_none() {
            return Err(RoomAccessError::UserNotFound);
        }
        let room = self
            .rooms
            .iter()
            .find(|r| r.name == room_name)
            .ok_or_else(|| RoomAccessError::RoomNotFound(room_name.to_string()))?;
        if room.members.contains(&user_id) || room.read_only {
            Ok(())
        } else {
            Err(RoomAccessError::Forbidden(format!(
                "❌ Access Denied: Join '{}' before reading its history",
                room_name
            )))
        }
    }

    /// Finds a user by ID.
    pub fn find_user(&self, id: ChatId) -> Option<&UserProfile> {
        self.users.iter().find(|u| u.id == id)
    }

    /// Updates a user's status.
    pub fn set_user_status(&mut self, user_id: ChatId, status: UserStatus) -> Result<(), String> {
        let user = self
            .users
            .iter_mut()
            .find(|u| u.id == user_id)
            .ok_or_else(|| "❌ User not found".to_string())?;
        user.status = status;
        Ok(())
    }

    /// Creates a new room.
    pub fn create_room(
        &mut self,
        name: &str,
        topic: &str,
        creator_id: ChatId,
    ) -> Result<(), String> {
        if self.rooms.iter().any(|r| r.name == name) {
            return Err(format!(
                "❌ Room '{}' already exists — pick a different conference room name",
                name
            ));
        }
        let user = self
            .find_user(creator_id)
            .ok_or_else(|| "❌ User not found".to_string())?;
        if !user.role.can_create_rooms() {
            return Err("❌ Interns cannot create rooms — earn your stripes first".to_string());
        }
        self.rooms.push(ChatRoom {
            name: name.to_string(),
            topic: topic.to_string(),
            members: vec![creator_id],
            read_only: false,
        });
        Ok(())
    }

    /// Joins a user into a room.
    pub fn join_room(&mut self, room_name: &str, user_id: ChatId) -> Result<(), String> {
        let user = self
            .find_user(user_id)
            .ok_or_else(|| "❌ User not found".to_string())?;
        // Executive Lounge requires Manager or higher
        if room_name == "Executive Lounge"
            && user.role.permission_level() < UserRole::Manager.permission_level()
        {
            return Err(
                "❌ Access Denied: The Executive Lounge is for managers and above".to_string(),
            );
        }
        let room = self
            .rooms
            .iter_mut()
            .find(|r| r.name == room_name)
            .ok_or_else(|| format!("❌ Room '{}' not found", room_name))?;
        if room.members.contains(&user_id) {
            return Err(format!("❌ You're already in '{}'", room_name));
        }
        room.members.push(user_id);
        Ok(())
    }

    /// Removes a user from a room.
    pub fn leave_room(&mut self, room_name: &str, user_id: ChatId) -> Result<(), String> {
        let room = self
            .rooms
            .iter_mut()
            .find(|r| r.name == room_name)
            .ok_or_else(|| format!("❌ Room '{}' not found", room_name))?;
        if let Some(pos) = room.members.iter().position(|&id| id == user_id) {
            room.members.remove(pos);
            Ok(())
        } else {
            Err(format!("❌ You're not in '{}'", room_name))
        }
    }

    /// Lists all rooms.
    pub fn list_rooms(&self) -> &[ChatRoom] {
        &self.rooms
    }

    /// Sends a message to a room.
    pub fn send_room_message(
        &mut self,
        sender_id: ChatId,
        room_name: &str,
        content: &str,
        is_memo: bool,
    ) -> Result<ChatId, String> {
        let sender = self
            .find_user(sender_id)
            .ok_or_else(|| "❌ Sender not found".to_string())?
            .clone();
        let room = self
            .rooms
            .iter()
            .find(|r| r.name == room_name)
            .ok_or_else(|| format!("❌ Room '{}' not found", room_name))?;
        if !room.members.contains(&sender_id) {
            return Err(format!(
                "❌ You must join '{}' before sending messages",
                room_name
            ));
        }
        if (room_name == "HR Announcements" && sender.role != UserRole::Hr)
            || (room.read_only && !sender.role.can_moderate())
        {
            return Err(format!(
                "❌ Room '{}' is read-only for your role",
                room_name
            ));
        }
        let msg_id = self.next_message_id;
        self.next_message_id += 1;
        let ts = self.timestamp_counter;
        self.timestamp_counter += 1;
        self.messages.push(ChatMessage {
            id: msg_id,
            sender_id,
            sender_name: sender.username.clone(),
            room: room_name.to_string(),
            recipient_id: 0,
            content: content.to_string(),
            timestamp: ts,
            is_memo,
            reactions: Vec::new(),
        });
        Ok(msg_id)
    }

    /// Sends a private (direct) message.
    pub fn send_private_message(
        &mut self,
        sender_id: ChatId,
        recipient_id: ChatId,
        content: &str,
    ) -> Result<ChatId, String> {
        let sender = self
            .find_user(sender_id)
            .ok_or_else(|| "❌ Sender not found".to_string())?
            .clone();
        if !sender.role.can_send_private() {
            return Err("❌ Interns cannot send private messages — use the group chat".to_string());
        }
        if self.find_user(recipient_id).is_none() {
            return Err("❌ Recipient not found".to_string());
        }
        let msg_id = self.next_message_id;
        self.next_message_id += 1;
        let ts = self.timestamp_counter;
        self.timestamp_counter += 1;
        self.messages.push(ChatMessage {
            id: msg_id,
            sender_id,
            sender_name: sender.username.clone(),
            room: String::new(),
            recipient_id,
            content: content.to_string(),
            timestamp: ts,
            is_memo: false,
            reactions: Vec::new(),
        });
        Ok(msg_id)
    }

    /// Retrieves message history for a room.
    pub fn room_history(&self, room_name: &str) -> Vec<&ChatMessage> {
        self.messages
            .iter()
            .filter(|m| m.room == room_name && m.recipient_id == 0)
            .collect()
    }

    /// Adds a reaction to a message.
    pub fn add_reaction(
        &mut self,
        message_id: ChatId,
        user_id: ChatId,
        emoji: &str,
    ) -> Result<(), String> {
        if self.find_user(user_id).is_none() {
            return Err("❌ User not found".to_string());
        }
        let access_check = self
            .messages
            .iter()
            .find(|m| m.id == message_id)
            .ok_or_else(|| "❌ Message not found".to_string())
            .map(|m| (m.room.clone(), m.sender_id, m.recipient_id))?;
        if access_check.0.is_empty() {
            if access_check.1 != user_id && access_check.2 != user_id {
                return Err(
                    "❌ Access Denied: Cannot react to another user's private message".to_string(),
                );
            }
        } else if let Err(access_err) = self.verify_room_read_access(user_id, &access_check.0) {
            return Err(format!(
                "❌ Access Denied: Join '{}' before reacting to its messages ({:?})",
                access_check.0, access_err
            ));
        }
        let msg = self
            .messages
            .iter_mut()
            .find(|m| m.id == message_id)
            .ok_or_else(|| "❌ Message not found".to_string())?;
        // Prevent duplicate reactions from same user with same emoji
        if msg
            .reactions
            .iter()
            .any(|r| r.user_id == user_id && r.emoji == emoji)
        {
            return Err("❌ You already reacted with that emoji".to_string());
        }
        msg.reactions.push(Reaction {
            emoji: emoji.to_string(),
            user_id,
        });
        Ok(())
    }

    /// Gets unread notifications for a user.
    pub fn unread_notifications(&self, user_id: ChatId) -> Vec<&Notification> {
        self.notifications
            .iter()
            .filter(|n| n.user_id == user_id && !n.read)
            .collect()
    }

    /// Marks all notifications as read for a user.
    pub fn mark_notifications_read(&mut self, user_id: ChatId) {
        for n in &mut self.notifications {
            if n.user_id == user_id {
                n.read = true;
            }
        }
    }

    /// Returns the next timestamp value and advances the counter.
    pub fn next_timestamp(&mut self) -> u64 {
        let ts = self.timestamp_counter;
        self.timestamp_counter += 1;
        ts
    }
}
