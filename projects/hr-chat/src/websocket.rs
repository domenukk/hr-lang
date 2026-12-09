//! 🌐 WebSocket frame parser for HR-Chat.
//!
//! Implements the minimum viable WebSocket handshake and frame protocol
//! per RFC 6455, without external crate dependencies.

use std::io::{Read, Write};

/// Maximum payload size we'll accept (64KB).
const MAX_PAYLOAD_SIZE: usize = 65536;

/// WebSocket opcodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opcode {
    /// UTF-8 text frame.
    Text,
    /// Binary data frame.
    Binary,
    /// Connection close.
    Close,
    /// Ping control frame.
    Ping,
    /// Pong control frame.
    Pong,
    /// Continuation frame.
    Continuation,
}

impl Opcode {
    /// Parses a 4-bit opcode value.
    pub fn from_byte(b: u8) -> Option<Self> {
        match b & 0x0F {
            0x0 => Some(Opcode::Continuation),
            0x1 => Some(Opcode::Text),
            0x2 => Some(Opcode::Binary),
            0x8 => Some(Opcode::Close),
            0x9 => Some(Opcode::Ping),
            0xA => Some(Opcode::Pong),
            _ => None,
        }
    }

    /// Returns the numeric opcode value.
    pub fn to_byte(self) -> u8 {
        match self {
            Opcode::Continuation => 0x0,
            Opcode::Text => 0x1,
            Opcode::Binary => 0x2,
            Opcode::Close => 0x8,
            Opcode::Ping => 0x9,
            Opcode::Pong => 0xA,
        }
    }
}

/// A decoded WebSocket frame.
#[derive(Debug)]
pub struct WsFrame {
    /// Whether this is the final fragment.
    pub fin: bool,
    /// The frame opcode.
    pub opcode: Opcode,
    /// The payload data.
    pub payload: Vec<u8>,
}

/// Reads a single WebSocket frame from a stream.
pub fn read_frame<R: Read>(reader: &mut R) -> Result<WsFrame, String> {
    let mut header = [0u8; 2];
    reader
        .read_exact(&mut header)
        .map_err(|e| format!("Failed to read WS frame header: {}", e))?;

    let fin = (header[0] & 0x80) != 0;
    let opcode = Opcode::from_byte(header[0])
        .ok_or_else(|| format!("Unknown WS opcode: 0x{:02x}", header[0] & 0x0F))?;
    let masked = (header[1] & 0x80) != 0;
    if !masked {
        return Err(
            "RFC 6455 §5.1 violation: client-to-server WebSocket frame must be masked".to_string(),
        );
    }
    let length_byte = header[1] & 0x7F;

    let payload_len = read_payload_length(reader, length_byte)?;
    if payload_len > MAX_PAYLOAD_SIZE {
        return Err(format!(
            "Payload too large: {} bytes (max {})",
            payload_len, MAX_PAYLOAD_SIZE
        ));
    }

    let mut mask_key = [0u8; 4];
    reader
        .read_exact(&mut mask_key)
        .map_err(|e| format!("Failed to read WS mask: {}", e))?;

    let mut payload = vec![0u8; payload_len];
    reader
        .read_exact(&mut payload)
        .map_err(|e| format!("Failed to read WS payload: {}", e))?;

    for (i, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask_key[i % 4];
    }

    Ok(WsFrame {
        fin,
        opcode,
        payload,
    })
}

/// Reads the extended payload length depending on the initial length byte.
fn read_payload_length<R: Read>(reader: &mut R, length_byte: u8) -> Result<usize, String> {
    match length_byte {
        0..=125 => Ok(length_byte as usize),
        126 => {
            let mut buf = [0u8; 2];
            reader
                .read_exact(&mut buf)
                .map_err(|e| format!("Failed to read 16-bit length: {}", e))?;
            Ok(u16::from_be_bytes(buf) as usize)
        }
        127 => {
            let mut buf = [0u8; 8];
            reader
                .read_exact(&mut buf)
                .map_err(|e| format!("Failed to read 64-bit length: {}", e))?;
            Ok(u64::from_be_bytes(buf) as usize)
        }
        _ => unreachable!("length_byte is masked to 7 bits"),
    }
}

/// Writes a WebSocket frame to a stream (server → client, unmasked).
pub fn write_frame<W: Write>(writer: &mut W, opcode: Opcode, payload: &[u8]) -> Result<(), String> {
    let mut frame = Vec::new();

    // FIN bit set, opcode
    frame.push(0x80 | opcode.to_byte());

    // Payload length (no mask from server)
    let len = payload.len();
    if len <= 125 {
        frame.push(len as u8);
    } else if len <= 65535 {
        frame.push(126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }

    frame.extend_from_slice(payload);

    writer
        .write_all(&frame)
        .map_err(|e| format!("Failed to write WS frame: {}", e))?;
    writer
        .flush()
        .map_err(|e| format!("Failed to flush WS frame: {}", e))?;

    Ok(())
}

/// Writes a masked client-to-server WebSocket frame per RFC 6455 §5.1.
pub fn write_masked_frame<W: Write>(
    writer: &mut W,
    opcode: Opcode,
    payload: &[u8],
    mask_key: [u8; 4],
) -> Result<(), String> {
    let mut frame = Vec::with_capacity(14 + payload.len());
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
    for (idx, &byte) in payload.iter().enumerate() {
        frame.push(byte ^ mask_key[idx % 4]);
    }

    writer
        .write_all(&frame)
        .map_err(|e| format!("Failed to write masked WS frame: {}", e))?;
    writer
        .flush()
        .map_err(|e| format!("Failed to flush masked WS frame: {}", e))?;
    Ok(())
}

/// Computes the Sec-WebSocket-Accept value for the handshake.
/// Uses the RFC 6455 magic GUID concatenated with the client key,
/// then SHA-1 hashed and base64 encoded.
pub fn compute_accept_key(client_key: &str) -> String {
    const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-5AB53DC88B11";
    let combined = format!("{}{}", client_key.trim(), WS_GUID);
    let hash = sha1_smol::Sha1::from(combined).digest().bytes();
    base64_encode(&hash)
}

/// Minimal base64 encoder.
fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    let chunks = data.chunks(3);
    for chunk in chunks {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        let triple = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        result.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        result.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            result.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        if chunk.len() > 2 {
            result.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
    }
    result
}
