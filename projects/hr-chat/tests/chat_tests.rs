//! Tests for the HR-Chat platform.

#[cfg(test)]
mod auth_tests {
    use hr_chat::{auth, models::ChatState};

    #[test]
    fn test_register_and_login() {
        let mut state = ChatState::new();
        let result = auth::register_and_login(&mut state, "Alice", "employee");
        assert!(result.is_ok());
        let result = result.unwrap();
        assert_eq!(result.user_id, 1);
        assert!(!result.token.is_empty());
    }

    #[test]
    fn test_register_invalid_role() {
        let mut state = ChatState::new();
        let result = auth::register_and_login(&mut state, "Bob", "wizard");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unknown role"));
    }

    #[test]
    fn test_register_duplicate_username() {
        let mut state = ChatState::new();
        auth::register_and_login(&mut state, "Alice", "employee")
            .expect("initial Alice registration should succeed");
        let result = auth::register_and_login(&mut state, "Alice", "intern");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_token() {
        let mut state = ChatState::new();
        let result = auth::register_and_login(&mut state, "Alice", "employee").unwrap();
        let validated = auth::validate_token(&state, &result.token);
        assert!(validated.is_ok());
        assert_eq!(validated.unwrap(), result.user_id);
    }

    #[test]
    fn test_validate_invalid_token() {
        let state = ChatState::new();
        let result = auth::validate_token(&state, "bad_token");
        assert!(result.is_err());
    }

    #[test]
    fn test_extract_bearer_token() {
        assert_eq!(
            auth::extract_bearer_token("Bearer my-token"),
            Some("my-token")
        );
        assert_eq!(auth::extract_bearer_token("raw-token"), Some("raw-token"));
        assert_eq!(auth::extract_bearer_token(""), None);
        // "Bearer " trimmed becomes "Bearer", treated as raw token
        assert_eq!(auth::extract_bearer_token("Bearer "), Some("Bearer"));
    }
}

#[cfg(test)]
mod model_tests {
    use hr_chat::models::{ChatState, UserRole, UserStatus};

    #[test]
    fn test_state_new_has_default_rooms() {
        let state = ChatState::new();
        assert_eq!(state.rooms.len(), 5);
        assert!(state.rooms.iter().any(|r| r.name == "The Watercooler"));
        assert!(state.rooms.iter().any(|r| r.name == "Executive Lounge"));
        assert!(state.rooms.iter().any(|r| r.name == "The Complaint Box"));
        assert!(state.rooms.iter().any(|r| r.name == "Break Room"));
        assert!(state.rooms.iter().any(|r| r.name == "HR Announcements"));
    }

    #[test]
    fn test_register_user() {
        let mut state = ChatState::new();
        let result = state.register_user("Alice", UserRole::Employee);
        assert!(result.is_ok());
        let (id, token) = result.unwrap();
        assert_eq!(id, 1);
        assert!(!token.is_empty());
        assert_eq!(state.users.len(), 1);
        assert_eq!(state.users[0].username, "Alice");
    }

    #[test]
    fn test_register_duplicate_user() {
        let mut state = ChatState::new();
        state.register_user("Alice", UserRole::Employee).unwrap();
        let result = state.register_user("Alice", UserRole::Intern);
        assert!(result.is_err());
    }

    #[test]
    fn test_authenticate() {
        let mut state = ChatState::new();
        let (_, token) = state.register_user("Alice", UserRole::Employee).unwrap();
        let result = state.authenticate(&token);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 1);
    }

    #[test]
    fn test_create_room() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        let result = state.create_room("Test Room", "A test room", user_id);
        assert!(result.is_ok());
        assert!(state.rooms.iter().any(|r| r.name == "Test Room"));
    }

    #[test]
    fn test_create_duplicate_room() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        state.create_room("Test Room", "First", user_id).unwrap();
        let result = state.create_room("Test Room", "Second", user_id);
        assert!(result.is_err());
    }

    #[test]
    fn test_join_room() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        // User is auto-joined to Watercooler on register, so join a different room
        let result = state.join_room("The Complaint Box", user_id);
        assert!(result.is_ok());
    }

    #[test]
    fn test_join_nonexistent_room() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        let result = state.join_room("Nonexistent", user_id);
        assert!(result.is_err());
    }

    #[test]
    fn test_leave_room() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        // User is auto-joined to Watercooler on register — can leave directly
        let result = state.leave_room("The Watercooler", user_id);
        assert!(result.is_ok());
    }

    #[test]
    fn test_send_room_message() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        // User is auto-joined to Watercooler — send directly
        let result = state.send_room_message(user_id, "The Watercooler", "Hello!", false);
        assert!(result.is_ok());
        let msg_id = result.unwrap();
        assert_eq!(msg_id, 1);
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.messages[0].content, "Hello!");
    }

    #[test]
    fn test_send_memo() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        // User is auto-joined to Watercooler — send memo directly
        let result = state.send_room_message(user_id, "The Watercooler", "Important stuff", true);
        assert!(result.is_ok());
        assert!(state.messages[0].is_memo);
    }

    #[test]
    fn test_send_private_message() {
        let mut state = ChatState::new();
        let (alice_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        let (bob_id, _) = state.register_user("Bob", UserRole::Employee).unwrap();
        let result = state.send_private_message(alice_id, bob_id, "Hey Bob!");
        assert!(result.is_ok());
    }

    #[test]
    fn test_add_reaction() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        // User is auto-joined to Watercooler
        let msg_id = state
            .send_room_message(user_id, "The Watercooler", "Hello!", false)
            .unwrap();
        let result = state.add_reaction(msg_id, user_id, "👍");
        assert!(result.is_ok());
        assert_eq!(state.messages[0].reactions.len(), 1);
    }

    #[test]
    fn test_room_history() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        // User is auto-joined to Watercooler
        state
            .send_room_message(user_id, "The Watercooler", "Msg 1", false)
            .unwrap();
        state
            .send_room_message(user_id, "The Watercooler", "Msg 2", false)
            .unwrap();
        let history = state.room_history("The Watercooler");
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn test_user_status() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        assert_eq!(state.users[0].status, UserStatus::Available);
        state
            .set_user_status(user_id, UserStatus::InMeeting)
            .unwrap();
        assert_eq!(state.users[0].status, UserStatus::InMeeting);
    }

    #[test]
    fn test_user_role_from_str() {
        assert_eq!(UserRole::from_str_ci("employee"), Some(UserRole::Employee));
        assert_eq!(UserRole::from_str_ci("INTERN"), Some(UserRole::Intern));
        assert_eq!(UserRole::from_str_ci("Manager"), Some(UserRole::Manager));
        assert_eq!(UserRole::from_str_ci("hr"), Some(UserRole::Hr));
        assert_eq!(UserRole::from_str_ci("wizard"), None);
    }

    #[test]
    fn test_user_status_from_str() {
        assert_eq!(
            UserStatus::from_str_ci("available"),
            Some(UserStatus::Available)
        );
        assert_eq!(
            UserStatus::from_str_ci("in-meeting"),
            Some(UserStatus::InMeeting)
        );
        assert_eq!(
            UserStatus::from_str_ci("ghosted"),
            Some(UserStatus::Ghosted)
        );
        assert_eq!(UserStatus::from_str_ci("invisible"), None);
    }

    #[test]
    fn test_list_rooms() {
        let state = ChatState::new();
        let rooms = state.list_rooms();
        assert_eq!(rooms.len(), 5);
    }

    #[test]
    fn test_find_user() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        let found = state.find_user(user_id);
        assert!(found.is_some());
        assert_eq!(found.unwrap().username, "Alice");
    }

    #[test]
    fn test_find_nonexistent_user() {
        let state = ChatState::new();
        assert!(state.find_user(999).is_none());
    }

    #[test]
    fn test_role_display() {
        assert_eq!(UserRole::Intern.to_string(), "Intern");
        assert_eq!(UserRole::Employee.to_string(), "Employee");
        assert_eq!(UserRole::Manager.to_string(), "Manager");
        assert_eq!(UserRole::Hr.to_string(), "HR");
    }

    #[test]
    fn test_status_display() {
        assert_eq!(UserStatus::Available.to_string(), "Available");
        assert_eq!(UserStatus::InMeeting.to_string(), "In Meeting");
        assert_eq!(UserStatus::Ghosted.to_string(), "Ghosted");
    }
}

#[cfg(test)]
mod websocket_tests {
    use hr_chat::websocket;

    #[test]
    fn test_compute_accept_key_deterministic() {
        // Verify the accept key is deterministic
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        let accept1 = websocket::compute_accept_key(key);
        let accept2 = websocket::compute_accept_key(key);
        assert_eq!(accept1, accept2);
        // Verify it's not empty and has proper base64 format
        assert!(!accept1.is_empty());
        assert!(accept1.ends_with('='));
    }

    #[test]
    fn test_compute_accept_key_different_for_different_keys() {
        let accept1 = websocket::compute_accept_key("key1");
        let accept2 = websocket::compute_accept_key("key2");
        assert_ne!(accept1, accept2);
    }

    #[test]
    fn test_opcode_from_byte() {
        assert_eq!(
            websocket::Opcode::from_byte(0x01),
            Some(websocket::Opcode::Text)
        );
        assert_eq!(
            websocket::Opcode::from_byte(0x02),
            Some(websocket::Opcode::Binary)
        );
        assert_eq!(
            websocket::Opcode::from_byte(0x08),
            Some(websocket::Opcode::Close)
        );
        assert_eq!(
            websocket::Opcode::from_byte(0x09),
            Some(websocket::Opcode::Ping)
        );
        assert_eq!(
            websocket::Opcode::from_byte(0x0A),
            Some(websocket::Opcode::Pong)
        );
        assert_eq!(websocket::Opcode::from_byte(0x03), None);
    }

    #[test]
    fn test_opcode_roundtrip() {
        let opcodes = [
            websocket::Opcode::Text,
            websocket::Opcode::Binary,
            websocket::Opcode::Close,
            websocket::Opcode::Ping,
            websocket::Opcode::Pong,
            websocket::Opcode::Continuation,
        ];
        for op in &opcodes {
            assert_eq!(websocket::Opcode::from_byte(op.to_byte()), Some(*op));
        }
    }

    #[test]
    fn test_write_and_read_small_frame() {
        let mut buf: Vec<u8> = Vec::new();
        websocket::write_masked_frame(
            &mut buf,
            websocket::Opcode::Text,
            b"hello",
            [0x11, 0x22, 0x33, 0x44],
        )
        .unwrap();

        let mut reader = std::io::Cursor::new(buf);
        let frame = websocket::read_frame(&mut reader).unwrap();
        assert!(frame.fin);
        assert_eq!(frame.opcode, websocket::Opcode::Text);
        assert_eq!(frame.payload, b"hello");
    }

    #[test]
    fn test_write_and_read_medium_frame() {
        let payload = vec![0x42u8; 300]; // > 125 bytes
        let mut buf: Vec<u8> = Vec::new();
        websocket::write_masked_frame(
            &mut buf,
            websocket::Opcode::Binary,
            &payload,
            [0x55, 0x66, 0x77, 0x88],
        )
        .unwrap();

        let mut reader = std::io::Cursor::new(buf);
        let frame = websocket::read_frame(&mut reader).unwrap();
        assert_eq!(frame.payload.len(), 300);
        assert_eq!(frame.opcode, websocket::Opcode::Binary);
    }

    #[test]
    fn test_write_and_read_empty_frame() {
        let mut buf: Vec<u8> = Vec::new();
        websocket::write_masked_frame(
            &mut buf,
            websocket::Opcode::Close,
            &[],
            [0x99, 0xAA, 0xBB, 0xCC],
        )
        .unwrap();

        let mut reader = std::io::Cursor::new(buf);
        let frame = websocket::read_frame(&mut reader).unwrap();
        assert_eq!(frame.opcode, websocket::Opcode::Close);
        assert!(frame.payload.is_empty());
    }
}

#[cfg(test)]
mod router_tests {
    use hr_chat::router;

    #[test]
    fn test_chat_parse_request_get() {
        let raw = "GET /api/rooms HTTP/1.1\r\nHost: localhost\r\n\r\n";
        let (method, path, headers, body) = router::parse_request(raw);
        assert_eq!(method, "GET");
        assert_eq!(path, "/api/rooms");
        assert!(headers.iter().any(|(k, _)| k == "host"));
        assert!(body.is_empty());
    }

    #[test]
    fn test_chat_parse_request_post_with_body() {
        let raw = "POST /api/register HTTP/1.1\r\nContent-Type: application/json\r\n\r\n{\"username\":\"test\"}";
        let (method, path, _headers, body) = router::parse_request(raw);
        assert_eq!(method, "POST");
        assert_eq!(path, "/api/register");
        assert_eq!(body, "{\"username\":\"test\"}");
    }

    #[test]
    fn test_is_websocket_upgrade() {
        let headers = vec![
            ("upgrade".to_string(), "websocket".to_string()),
            ("connection".to_string(), "Upgrade".to_string()),
        ];
        assert!(router::is_websocket_upgrade(&headers));
    }

    #[test]
    fn test_is_not_websocket_upgrade() {
        let headers = vec![("host".to_string(), "localhost".to_string())];
        assert!(!router::is_websocket_upgrade(&headers));
    }

    #[test]
    fn test_get_websocket_key() {
        let headers = vec![(
            "sec-websocket-key".to_string(),
            "dGhlIHNhbXBsZSBub25jZQ==".to_string(),
        )];
        assert_eq!(
            router::get_websocket_key(&headers),
            Some("dGhlIHNhbXBsZSBub25jZQ==".to_string())
        );
    }

    #[test]
    fn test_http_response() {
        let resp = router::http_response(200, "text/plain", "OK");
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains("Content-Type: text/plain"));
        assert!(resp.ends_with("OK"));
    }

    #[test]
    fn test_chat_escape_json_string() {
        assert_eq!(router::escape_json_string("hello"), "hello");
        assert_eq!(router::escape_json_string("he\"llo"), "he\\\"llo");
        assert_eq!(
            router::escape_json_string("line\nnewline"),
            "line\\nnewline"
        );
        assert_eq!(router::escape_json_string("tab\there"), "tab\\there");
        assert_eq!(router::escape_json_string("back\\slash"), "back\\\\slash");
    }

    #[test]
    fn test_parse_empty_request() {
        let (method, path, headers, body) = router::parse_request("");
        assert!(method.is_empty());
        assert!(path.is_empty());
        assert!(headers.is_empty());
        assert!(body.is_empty());
    }
}

#[cfg(test)]
mod persistence_tests {
    use hr_chat::{
        models::{ChatState, UserRole},
        persistence,
    };

    #[test]
    fn test_save_and_load_state() {
        let mut state = ChatState::new();
        state.register_user("Alice", UserRole::Employee).unwrap();
        state.register_user("Bob", UserRole::Manager).unwrap();

        let path = "/tmp/hr_chat_test_state.json";
        persistence::save_state(&state, path).unwrap();
        let loaded = persistence::load_state(path).unwrap();

        assert_eq!(loaded.users.len(), state.users.len());
        assert_eq!(loaded.rooms.len(), state.rooms.len());
        assert_eq!(loaded.users[0].username, "Alice");
        assert_eq!(loaded.users[1].username, "Bob");

        // Clean up
        std::fs::remove_file(path).expect("cleanup temp state file");
    }

    #[test]
    fn test_chat_load_nonexistent_file() {
        let result = persistence::load_state("/tmp/hr_chat_nonexistent_12345.json");
        assert!(result.is_err());
    }

    #[test]
    fn test_save_with_dir_creation() {
        let path = "/tmp/hr_chat_test_dir/nested/state.json";
        let state = ChatState::new();
        persistence::save_state_ensuring_dir(&state, path).unwrap();
        assert!(std::path::Path::new(path).exists());

        // Clean up
        std::fs::remove_dir_all("/tmp/hr_chat_test_dir").expect("cleanup temp state dir");
    }
}

#[cfg(test)]
mod integration_tests {
    use std::sync::{Arc, Mutex};

    use hr_chat::models::{ChatState, UserRole, UserStatus};

    #[test]
    fn test_full_chat_workflow() {
        let state = Arc::new(Mutex::new(ChatState::new()));

        // Register users
        let (alice_id, alice_token) = {
            let mut s = state.lock().unwrap();
            s.register_user("Alice", UserRole::Manager).unwrap()
        };
        let (bob_id, _bob_token) = {
            let mut s = state.lock().unwrap();
            s.register_user("Bob", UserRole::Employee).unwrap()
        };

        // Users are auto-joined to Watercooler on registration
        // Just send messages directly

        // Send messages
        {
            let mut s = state.lock().unwrap();
            s.send_room_message(alice_id, "The Watercooler", "Good morning everyone!", false)
                .unwrap();
            let msg_id = s
                .send_room_message(bob_id, "The Watercooler", "Morning Alice!", false)
                .unwrap();
            s.add_reaction(msg_id, alice_id, "👍").unwrap();
        }

        // Verify
        {
            let s = state.lock().unwrap();
            let history = s.room_history("The Watercooler");
            assert_eq!(history.len(), 2);
            assert_eq!(history[0].sender_name, "Alice");
            assert_eq!(history[1].reactions.len(), 1);
        }

        // Verify token auth
        {
            let s = state.lock().unwrap();
            let user_id = s.authenticate(&alice_token).unwrap();
            assert_eq!(user_id, alice_id);
        }
    }

    #[test]
    fn test_private_messaging_workflow() {
        let mut state = ChatState::new();
        let (alice_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();
        let (bob_id, _) = state.register_user("Bob", UserRole::Employee).unwrap();

        state
            .send_private_message(alice_id, bob_id, "Hey Bob, got a sec?")
            .unwrap();
        state
            .send_private_message(bob_id, alice_id, "Sure, what's up?")
            .unwrap();

        // Verify DMs are stored
        // DMs have empty room field and sender/recipient IDs set
        let dms: Vec<_> = state
            .messages
            .iter()
            .filter(|m| {
                m.room.is_empty()
                    && ((m.sender_id == alice_id && m.recipient_id == bob_id)
                        || (m.sender_id == bob_id && m.recipient_id == alice_id))
            })
            .collect();
        assert_eq!(dms.len(), 2);
    }

    #[test]
    fn test_room_creation_and_management() {
        let mut state = ChatState::new();
        let (alice_id, _) = state.register_user("Alice", UserRole::Manager).unwrap();
        let (bob_id, _) = state.register_user("Bob", UserRole::Employee).unwrap();

        // Create room
        state
            .create_room("Project Alpha", "Secret project discussion", alice_id)
            .unwrap();

        // Alice is already in (creator auto-joined), just add Bob
        state.join_room("Project Alpha", bob_id).unwrap();

        // Verify membership
        let room = state
            .rooms
            .iter()
            .find(|r| r.name == "Project Alpha")
            .unwrap();
        assert!(room.members.contains(&alice_id));
        assert!(room.members.contains(&bob_id));

        // Bob leaves
        state.leave_room("Project Alpha", bob_id).unwrap();
        let room = state
            .rooms
            .iter()
            .find(|r| r.name == "Project Alpha")
            .unwrap();
        assert!(!room.members.contains(&bob_id));
    }

    #[test]
    fn test_user_status_changes() {
        let mut state = ChatState::new();
        let (user_id, _) = state.register_user("Alice", UserRole::Employee).unwrap();

        assert_eq!(state.users[0].status, UserStatus::Available);

        state
            .set_user_status(user_id, UserStatus::InMeeting)
            .unwrap();
        assert_eq!(state.users[0].status, UserStatus::InMeeting);

        state.set_user_status(user_id, UserStatus::Ghosted).unwrap();
        assert_eq!(state.users[0].status, UserStatus::Ghosted);

        state
            .set_user_status(user_id, UserStatus::Available)
            .unwrap();
        assert_eq!(state.users[0].status, UserStatus::Available);
    }

    #[test]
    fn test_ws_moderation_integration() {
        let state = Arc::new(Mutex::new(ChatState::new()));

        // Register a Manager (Alice) and an Employee (Bob)
        let (alice_id, alice_token) = {
            let mut s = state.lock().unwrap();
            s.register_user("Alice", UserRole::Manager).unwrap()
        };
        let (bob_id, bob_token) = {
            let mut s = state.lock().unwrap();
            s.register_user("Bob", UserRole::Employee).unwrap()
        };

        // Bob (Employee) sends a message containing banned words: "Let's increase productivity"
        let req_bob = hr_chat::server::WsSendPayload {
            token: bob_token,
            room: "The Watercooler".to_string(),
            content: "Let's increase productivity".to_string(),
        };
        let res_bob = hr_chat::server::ws_handle_send(&req_bob, &state);
        assert!(res_bob.contains("\"ok\":true"));

        // Alice (Manager) sends a message containing banned words: "We need synergy"
        let req_alice = hr_chat::server::WsSendPayload {
            token: alice_token,
            room: "The Watercooler".to_string(),
            content: "We need synergy".to_string(),
        };
        let res_alice = hr_chat::server::ws_handle_send(&req_alice, &state);
        assert!(res_alice.contains("\"ok\":true"));

        // Verify the stored messages in "The Watercooler" history
        let s = state.lock().unwrap();
        let history = s.room_history("The Watercooler");

        // Bob's message should be moderated/censored: "productivity" -> "************"
        let bob_msg = history.iter().find(|m| m.sender_id == bob_id).unwrap();
        assert_eq!(bob_msg.content, "Let's increase ************");

        // Alice's message should NOT be moderated/censored (Manager bypass)
        let alice_msg = history.iter().find(|m| m.sender_id == alice_id).unwrap();
        assert_eq!(alice_msg.content, "We need synergy");
    }

    #[test]
    fn test_ws_commands_integration() {
        let state = Arc::new(Mutex::new(ChatState::new()));

        // Register Alice (Employee)
        let (_alice_id, alice_token) = {
            let mut s = state.lock().unwrap();
            s.register_user("Alice", UserRole::Employee).unwrap()
        };

        // 1. Test /shrug
        let req1 = hr_chat::server::WsSendPayload {
            token: alice_token.clone(),
            room: "The Watercooler".to_string(),
            content: "/shrug".to_string(),
        };
        let res1 = hr_chat::server::ws_handle_send(&req1, &state);
        assert!(res1.contains("\"ok\":true"));

        // 2. Test /tableflip
        let req2 = hr_chat::server::WsSendPayload {
            token: alice_token.clone(),
            room: "The Watercooler".to_string(),
            content: "/tableflip".to_string(),
        };
        let res2 = hr_chat::server::ws_handle_send(&req2, &state);
        assert!(res2.contains("\"ok\":true"));

        // 3. Test /me
        let req3 = hr_chat::server::WsSendPayload {
            token: alice_token.clone(),
            room: "The Watercooler".to_string(),
            content: "/me does a high five".to_string(),
        };
        let res3 = hr_chat::server::ws_handle_send(&req3, &state);
        assert!(res3.contains("\"ok\":true"));

        // 4. Test /help
        let req4 = hr_chat::server::WsSendPayload {
            token: alice_token.clone(),
            room: "The Watercooler".to_string(),
            content: "/help".to_string(),
        };
        let res4 = hr_chat::server::ws_handle_send(&req4, &state);
        assert!(res4.contains("\"ok\":true"));

        // 5. Test /rooms
        let req5 = hr_chat::server::WsSendPayload {
            token: alice_token.clone(),
            room: "The Watercooler".to_string(),
            content: "/rooms".to_string(),
        };
        let res5 = hr_chat::server::ws_handle_send(&req5, &state);
        assert!(res5.contains("\"ok\":true"));

        // 6. Test /users
        let req6 = hr_chat::server::WsSendPayload {
            token: alice_token,
            room: "The Watercooler".to_string(),
            content: "/users".to_string(),
        };
        let res6 = hr_chat::server::ws_handle_send(&req6, &state);
        assert!(res6.contains("\"ok\":true"));

        // Verify the room history has all these messages formatted properly
        let s = state.lock().unwrap();
        let history = s.room_history("The Watercooler");

        // We expect the command responses to be in the history in order:
        // Index 0: /shrug output
        assert_eq!(history[0].content, "Alice: ¯\\_(ツ)_/¯");

        // Index 1: /tableflip output
        assert_eq!(history[1].content, "Alice: (╯°□°)╯︵ ┻━┻");

        // Index 2: /me output
        assert_eq!(history[2].content, "✨ Alice does a high five");

        // Index 3: /help output
        assert!(history[3]
            .content
            .starts_with("🤖 📚 Available Commands:\n"));

        // Index 4: /rooms output
        assert!(history[4]
            .content
            .starts_with("🤖 Rooms:\n - The Watercooler\n"));

        // Index 5: /users output
        assert!(history[5]
            .content
            .contains("🤖 Online Users:\n - Alice (Employee) - Available"));
    }

    #[test]
    fn test_percent_decode_multibyte_utf8_and_accented_text() {
        use hr_chat::server::percent_decode;

        // 4-byte UTF-8 moai emoji (%F0%9F%97%BF) + accented characters (%C3%A9, %C3%9C)
        assert_eq!(percent_decode("%F0%9F%97%BF"), "🗿");
        assert_eq!(
            percent_decode("Caf%C3%A9+%C3%9Cber+%F0%9F%97%BF"),
            "Café Über 🗿"
        );
        // Malformed hex escapes remain intact without panicking
        assert_eq!(percent_decode("100%25+safe+%ZZ"), "100% safe %ZZ");
    }

    #[test]
    fn test_ws_handle_send_blocks_hr_lang_code_injection() {
        let state = Arc::new(Mutex::new(ChatState::new()));
        let (user_id, token) = {
            let mut s = state.lock().unwrap();
            // Even a username containing HR-Lang delimiters must be bound safely as Value::Str
            s.register_user("Eve}}} >_< ngl {{pwned}}", UserRole::Employee)
                .unwrap()
        };

        let payload = "hello }}} >_< ngl {{INJECTED}} >_< jk x ~> {{{ world productivity";
        let req = hr_chat::server::WsSendPayload {
            token: token.clone(),
            room: "The Watercooler".to_string(),
            content: payload.to_string(),
        };
        let res = hr_chat::server::ws_handle_send(&req, &state);
        assert!(res.contains("\"ok\":true"), "unexpected ws error: {res}");

        let cmd_req = hr_chat::server::WsSendPayload {
            token,
            room: "The Watercooler".to_string(),
            content: "/me waves }}} >_< ngl {{CMD_INJECTED}}".to_string(),
        };
        let cmd_res = hr_chat::server::ws_handle_send(&cmd_req, &state);
        assert!(
            cmd_res.contains("\"ok\":true"),
            "unexpected cmd error: {cmd_res}"
        );

        let s = state.lock().unwrap();
        let history = s.room_history("The Watercooler");
        let msgs: Vec<_> = history.iter().filter(|m| m.sender_id == user_id).collect();
        assert_eq!(msgs.len(), 2);
        assert_eq!(
            msgs[0].content,
            "hello }}} >_< ngl {{INJECTED}} >_< jk x ~> {{{ world ************"
        );
        assert!(msgs[1].content.contains("CMD_INJECTED"));
        assert!(msgs[1].content.starts_with("✨ Eve}}} >_< ngl {{pwned}} "));
    }

    #[test]
    fn test_http_post_reads_full_content_length_body() {
        use std::{
            io::{Read, Write},
            net::{TcpListener, TcpStream},
            thread,
            time::Duration,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(ChatState::new()));
        let server_state = Arc::clone(&state);

        let handle = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            hr_chat::server::handle_connection(stream, &server_state).unwrap();
        });

        let padded_body = format!(
            "{{\"username\":\"ChunkedUser\",\"role\":\"employee\"{}}}",
            " ".repeat(10_000)
        );
        let headers = format!(
            "POST /api/register HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            padded_body.len()
        );

        let mut client = TcpStream::connect(addr).unwrap();
        client.set_nodelay(true).unwrap();
        client.write_all(headers.as_bytes()).unwrap();
        client.flush().unwrap();
        thread::sleep(Duration::from_millis(10));
        for chunk in padded_body.as_bytes().chunks(1200) {
            client.write_all(chunk).unwrap();
            client.flush().unwrap();
        }

        let mut resp = String::new();
        client.read_to_string(&mut resp).unwrap();
        handle.join().unwrap();

        assert!(resp.contains("201 Created"), "unexpected response: {resp}");
        let s = state.lock().unwrap();
        assert!(s.users.iter().any(|u| u.username == "ChunkedUser"));
    }
}
