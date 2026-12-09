//! The `net` stdlib module – TCP networking primitives for HR-Lang.

use super::handles;
use crate::{error::HrResult, interpreter::value::Value, span::Span};

pub fn call_net(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "open_up" => net_open_up(args, span),
        "slide_into" => net_slide_into(args, span),
        "let_in" => net_let_in(args, span),
        "binge" => net_binge(args, span),
        "rant" => net_rant(args, span),
        "ghost" => net_ghost(args, span),
        "read_bytes" => net_read_bytes(args, span),
        _ => Err(vec![net_err(
            format!("💥 Unknown net function '{func}' — 404 vibes 🌐"),
            span,
        )]),
    }
}

/// `net::open_up(addr)` – bind a TcpListener and return its handle as a Result.
fn net_open_up(args: &[Value], span: Span) -> HrResult<Value> {
    let addr = require_str(args, 0, span)?;
    match handles::bind_listener(&addr) {
        Ok(handle_id) => Ok(Value::Result(Ok(Box::new(Value::NativeHandle(handle_id))))),
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "🌐 Failed to bind '{addr}': {e}"
        )))))),
    }
}

/// `net::slide_into(addr)` – connect to a TCP server (client-side) and return its handle as a Result.
/// Because sometimes you gotta make the first move 💌
fn net_slide_into(args: &[Value], span: Span) -> HrResult<Value> {
    let addr = require_str(args, 0, span)?;
    match handles::connect_stream(&addr) {
        Ok(handle_id) => Ok(Value::Result(Ok(Box::new(Value::NativeHandle(handle_id))))),
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "🌐 Couldn't slide into '{addr}': {e}"
        )))))),
    }
}

/// `net::let_in(listener_handle)` – accept one connection, return `Result<(stream_handle, addr_str)>`.
fn net_let_in(args: &[Value], span: Span) -> HrResult<Value> {
    let handle_id = require_handle(args, 0, span)?;
    match handles::accept_on(handle_id) {
        Ok((stream_id, addr)) => {
            let tuple = Value::Tuple(vec![Value::NativeHandle(stream_id), Value::Str(addr)]);
            Ok(Value::Result(Ok(Box::new(tuple))))
        }
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "🌐 accept failed: {e}"
        )))))),
    }
}

/// `net::binge(stream_handle)` – read all available bytes as string.
fn net_binge(args: &[Value], span: Span) -> HrResult<Value> {
    let handle_id = require_handle(args, 0, span)?;
    match handles::read_stream_all(handle_id) {
        Ok(data) => Ok(Value::Result(Ok(Box::new(Value::Str(data))))),
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "🌐 read failed: {e}"
        )))))),
    }
}

/// `net::rant(stream_handle, data)` – write string to stream.
fn net_rant(args: &[Value], span: Span) -> HrResult<Value> {
    let handle_id = require_handle(args, 0, span)?;
    let data = require_str(args, 1, span)?;
    match handles::write_stream(handle_id, &data) {
        Ok(()) => Ok(Value::Result(Ok(Box::new(Value::Void)))),
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "🌐 write failed: {e}"
        )))))),
    }
}

/// `net::ghost(handle)` – close/drop a handle.
fn net_ghost(args: &[Value], span: Span) -> HrResult<Value> {
    let handle_id = require_handle(args, 0, span)?;
    handles::remove(handle_id);
    Ok(Value::Void)
}

/// `net::read_bytes(stream_handle, n)` – read up to `n` bytes as string.
fn net_read_bytes(args: &[Value], span: Span) -> HrResult<Value> {
    let handle_id = require_handle(args, 0, span)?;
    let n = require_int(args, 1, span)?;
    if n < 0 {
        return Err(vec![net_err(
            "💥 net::read_bytes can't read negative bytes. That's not how data works! 📦",
            span,
        )]);
    }
    match handles::read_stream(handle_id, n as usize) {
        Ok(data) => Ok(Value::Result(Ok(Box::new(Value::Str(data))))),
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "🌐 read failed: {e}"
        )))))),
    }
}

// Shared helpers
use super::helpers::{require_handle, require_int, require_str, stdlib_err as net_err};
