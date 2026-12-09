//! Adversarial security hardening regression tests (`Track R.2` / `H-5`) for `hr-chat`.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

use hr_chat::{
    models::{ChatState, UserRole},
    router::route_request,
    server::{handle_connection, handle_ws_message},
    websocket::{self, Opcode},
};

fn build_masked_ws_frame(opcode: Opcode, payload: &[u8], mask_key: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::new();
    frame.push(0x80 | opcode.to_byte());
    let len = payload.len();
    if len <= 125 {
        frame.push(0x80 | (len as u8));
    } else if len <= 65535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask_key);
    for (idx, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask_key[idx % 4]);
    }
    frame
}

#[test]
fn test_h5_csprng_session_tokens_not_predictable_and_distinct() {
    let mut state = ChatState::new();
    let (_, tok_a) = state.register_user("Alice", UserRole::Employee).unwrap();
    let (_, tok_b) = state.register_user("Bob", UserRole::Employee).unwrap();

    assert_ne!(tok_a, tok_b);
    assert!(
        !tok_a.starts_with("hr-token-") && !tok_a.contains("Alice"),
        "session token must not use predictable username/id format: {tok_a}"
    );
    assert!(
        tok_a.len() >= 32 && tok_a.chars().all(|c| c.is_ascii_hexdigit()),
        "expected >= 128-bit hex CSPRNG token, got: {tok_a}"
    );
}

#[test]
fn test_h5_api_users_messages_and_ws_history_require_auth_and_room_access() {
    let state = Arc::new(Mutex::new(ChatState::new()));
    let (mgr_token, emp_token) = {
        let mut s = state.lock().unwrap();
        let (mgr_id, mt) = s.register_user("Boss", UserRole::Manager).unwrap();
        let (_, et) = s.register_user("Worker", UserRole::Employee).unwrap();
        s.create_room("Boardroom", "Confidential", mgr_id).unwrap();
        s.send_room_message(mgr_id, "Boardroom", "Top secret Q4 plan", false)
            .unwrap();
        s.send_room_message(mgr_id, "The Watercooler", "Public hello", false)
            .unwrap();
        (mt, et)
    };

    // 1. Unauthenticated /api/users and /api/messages/<room> must return 401
    let unauth_users = route_request("GET", "/api/users", "", &[], &state);
    assert!(
        unauth_users.starts_with("HTTP/1.1 401"),
        "expected 401 on unauthenticated /api/users, got: {unauth_users}"
    );

    let unauth_msgs = route_request("GET", "/api/messages/The%20Watercooler", "", &[], &state);
    assert!(
        unauth_msgs.starts_with("HTTP/1.1 401"),
        "expected 401 on unauthenticated /api/messages, got: {unauth_msgs}"
    );

    // 2. Authenticated /api/users succeeds without leaking tokens
    let emp_headers = vec![("authorization".to_string(), format!("Bearer {emp_token}"))];
    let auth_users = route_request("GET", "/api/users", "", &emp_headers, &state);
    assert!(auth_users.starts_with("HTTP/1.1 200"));
    assert!(!auth_users.contains(&mgr_token));
    assert!(!auth_users.contains(&emp_token));

    // 3. Non-member cannot read private room via HTTP or WS "history"
    let forbidden_room = route_request("GET", "/api/messages/Boardroom", "", &emp_headers, &state);
    assert!(
        forbidden_room.starts_with("HTTP/1.1 403"),
        "non-member must receive 403 on private room messages, got: {forbidden_room}"
    );

    let ws_unauth_hist =
        handle_ws_message(r#"{"action":"history","room":"The Watercooler"}"#, &state);
    assert!(
        ws_unauth_hist.contains("\"error\""),
        "WS history without token must be rejected: {ws_unauth_hist}"
    );

    let ws_nonmember_hist = handle_ws_message(
        &format!(r#"{{"action":"history","token":"{emp_token}","room":"Boardroom"}}"#),
        &state,
    );
    assert!(
        ws_nonmember_hist.contains("\"error\""),
        "WS history for non-member private room must be rejected: {ws_nonmember_hist}"
    );

    let ws_member_hist = handle_ws_message(
        &format!(r#"{{"action":"history","token":"{mgr_token}","room":"Boardroom"}}"#),
        &state,
    );
    assert!(ws_member_hist.contains("Top secret Q4 plan"));
}

#[test]
fn test_h5_unauthenticated_register_rejects_privileged_roles() {
    let state = Arc::new(Mutex::new(ChatState::new()));

    let hr_attempt = route_request(
        "POST",
        "/api/register",
        r#"{"username":"SelfPromotedHr","role":"hr"}"#,
        &[],
        &state,
    );
    assert!(
        hr_attempt.starts_with("HTTP/1.1 403"),
        "unauthenticated HR self-registration must be rejected with 403: {hr_attempt}"
    );

    let mgr_attempt = route_request(
        "POST",
        "/api/register",
        r#"{"username":"SelfPromotedMgr","role":"manager"}"#,
        &[],
        &state,
    );
    assert!(
        mgr_attempt.starts_with("HTTP/1.1 403"),
        "unauthenticated Manager self-registration must be rejected with 403: {mgr_attempt}"
    );

    let emp_ok = route_request(
        "POST",
        "/api/register",
        r#"{"username":"NormalUser","role":"employee"}"#,
        &[],
        &state,
    );
    assert!(emp_ok.starts_with("HTTP/1.1 201"), "unexpected: {emp_ok}");
}

#[test]
fn test_h5_http_api_send_enforces_hr_moderation() {
    let state = Arc::new(Mutex::new(ChatState::new()));
    let emp_token = {
        let mut s = state.lock().unwrap();
        let (_, tok) = s.register_user("WorkerBee", UserRole::Employee).unwrap();
        tok
    };
    let headers = vec![("authorization".to_string(), format!("Bearer {emp_token}"))];
    let send_resp = route_request(
        "POST",
        "/api/send",
        r#"{"room":"The Watercooler","content":"Let's increase productivity","is_memo":false}"#,
        &headers,
        &state,
    );
    assert!(
        send_resp.starts_with("HTTP/1.1 201"),
        "unexpected /api/send response: {send_resp}"
    );

    let s = state.lock().unwrap();
    let history = s.room_history("The Watercooler");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].content, "Let's increase ************");
}

#[test]
fn test_h5_rfc6455_rejects_unmasked_client_to_server_frames() {
    let mut unmasked = Vec::new();
    websocket::write_frame(&mut unmasked, Opcode::Text, b"unmasked-from-client").unwrap();
    let mut cursor = std::io::Cursor::new(unmasked);
    let err = websocket::read_frame(&mut cursor);
    assert!(
        err.is_err(),
        "RFC 6455 §5.1 requires rejecting unmasked client-to-server frames"
    );
}

#[test]
fn test_h5_websocket_upgrade_preserves_pipelined_bytes_past_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let state = Arc::new(Mutex::new(ChatState::new()));
    let token = {
        let mut s = state.lock().unwrap();
        let (uid, tok) = s.register_user("PipeUser", UserRole::Employee).unwrap();
        s.send_room_message(uid, "The Watercooler", "Hello pipelined!", false)
            .unwrap();
        tok
    };

    let srv_state = Arc::clone(&state);
    let srv_thread = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        handle_connection(stream, &srv_state).unwrap();
    });

    let upgrade_req = concat!(
        "GET /ws HTTP/1.1\r\n",
        "Host: 127.0.0.1\r\n",
        "Upgrade: websocket\r\n",
        "Connection: Upgrade\r\n",
        "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
        "Sec-WebSocket-Version: 13\r\n\r\n"
    );
    let ws_cmd = format!(r#"{{"action":"history","token":"{token}","room":"The Watercooler"}}"#);
    let mut single_tcp_burst = upgrade_req.as_bytes().to_vec();
    single_tcp_burst.extend_from_slice(&build_masked_ws_frame(
        Opcode::Text,
        ws_cmd.as_bytes(),
        [0x12, 0x34, 0x56, 0x78],
    ));
    single_tcp_burst.extend_from_slice(&build_masked_ws_frame(
        Opcode::Close,
        &[],
        [0xAA, 0xBB, 0xCC, 0xDD],
    ));

    let mut client = TcpStream::connect(addr).unwrap();
    client.set_nodelay(true).unwrap();
    client
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    client.write_all(&single_tcp_burst).unwrap();
    client.flush().unwrap();

    let mut raw_reply = Vec::new();
    client.read_to_end(&mut raw_reply).unwrap();
    srv_thread.join().unwrap();

    let reply_lossy = String::from_utf8_lossy(&raw_reply);
    assert!(
        reply_lossy.contains("101 Switching Protocols"),
        "missing WS upgrade response: {reply_lossy}"
    );
    assert!(
        reply_lossy.contains("Hello pipelined!"),
        "pipelined WS frame sent immediately after \\r\\n\\r\\n was lost: {reply_lossy}"
    );
}

#[test]
fn test_h5_max_concurrent_connection_slot_cap_enforced() {
    use hr_chat::server::{active_connection_count, try_acquire_connection_slot_with_limit};

    let g1 = try_acquire_connection_slot_with_limit(2).expect("slot 1 must succeed");
    let g2 = try_acquire_connection_slot_with_limit(2).expect("slot 2 must succeed");
    assert!(
        try_acquire_connection_slot_with_limit(2).is_none(),
        "exceeding concurrent connection cap must return None"
    );
    assert!(active_connection_count() >= 2);
    drop(g1);
    let g3 = try_acquire_connection_slot_with_limit(2).expect("released slot must be reusable");
    drop(g2);
    drop(g3);
}
