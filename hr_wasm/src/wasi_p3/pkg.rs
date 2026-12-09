//! `wasi:pkg` — WASI package manager for HR-OS.
//!
//! Provides package metadata, registry parsing, download request formatting,
//! SHA-256 hash verification, and ExFAT install path generation — all
//! `no_std`-compatible using `alloc::` types.

use alloc::{format, string::String, vec::Vec};

use super::{ErrorCode, WasiResult};

// ── Package metadata ────────────────────────────────────────────────────────

/// A WASI package: name, version, download URL, and integrity hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub wasm_url: String,
    pub sha256_hash: String,
}

/// A package registry: base URL and list of available packages.
#[derive(Debug, Clone)]
pub struct Registry {
    pub url: String,
    pub packages: Vec<Package>,
}

// ── Minimal JSON parser ─────────────────────────────────────────────────────

/// Maximum number of package records accepted from a single registry document.
pub const MAX_REGISTRY_PACKAGES: usize = 4096;

/// Parse a JSON array of package objects from raw bytes.
///
/// Expected format:
/// ```json
/// [
///   {
///     "name": "my-app",
///     "version": "1.0.0",
///     "wasm_url": "http://example.com/my-app-1.0.0.wasm",
///     "sha256_hash": "abcdef1234..."
///   }
/// ]
/// ```
///
/// This is a hand-rolled parser — no serde, no `std`.
pub fn parse_registry(json: &[u8]) -> WasiResult<Vec<Package>> {
    let mut packages = Vec::new();
    let mut pos = skip_whitespace(json, 0);

    // Expect opening '['
    if pos >= json.len() || json[pos] != b'[' {
        return Err(ErrorCode::Inval);
    }
    pos = skip_whitespace(json, pos + 1);

    // Empty array
    if pos < json.len() && json[pos] == b']' {
        return Ok(packages);
    }

    let mut pkg_count: usize = 0;
    loop {
        if pkg_count >= MAX_REGISTRY_PACKAGES {
            return Err(ErrorCode::Overflow);
        }
        pkg_count += 1;

        let (pkg, next_pos) = parse_package_object(json, pos)?;
        packages.push(pkg);
        pos = skip_whitespace(json, next_pos);

        if pos >= json.len() {
            return Err(ErrorCode::Inval);
        }
        if json[pos] == b']' {
            break;
        }
        if json[pos] != b',' {
            return Err(ErrorCode::Inval);
        }
        pos = skip_whitespace(json, pos + 1);
    }

    Ok(packages)
}

/// Skip ASCII whitespace (space, tab, newline, carriage return).
fn skip_whitespace(data: &[u8], mut pos: usize) -> usize {
    while pos < data.len() && matches!(data[pos], b' ' | b'\t' | b'\n' | b'\r') {
        pos += 1;
    }
    pos
}

/// Parse a JSON string starting at `pos` (must point to opening `"`).
/// Returns the parsed string and the position after the closing `"`.
fn parse_json_string(data: &[u8], pos: usize) -> WasiResult<(String, usize)> {
    if pos >= data.len() || data[pos] != b'"' {
        return Err(ErrorCode::Inval);
    }
    let mut i = pos + 1;
    let mut result = Vec::new();

    while i < data.len() {
        match data[i] {
            b'"' => {
                let s = String::from_utf8(result).map_err(|err| {
                    let msg = alloc::format!("[P3-PKG] invalid UTF-8 JSON string: {err}\n");
                    crate::platform::debug(msg.as_bytes());
                    ErrorCode::Inval
                })?;
                return Ok((s, i + 1));
            }
            b'\\' if i + 1 < data.len() => {
                let escaped = match data[i + 1] {
                    b'"' => b'"',
                    b'\\' => b'\\',
                    b'/' => b'/',
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    _ => return Err(ErrorCode::Inval),
                };
                result.push(escaped);
                i += 2;
            }
            c => {
                result.push(c);
                i += 1;
            }
        }
    }
    // Unterminated string
    Err(ErrorCode::Inval)
}

/// Parse a single package object `{ "name": ..., "version": ..., ... }`.
/// Returns the `Package` and the position after the closing `}`.
fn parse_package_object(data: &[u8], mut pos: usize) -> WasiResult<(Package, usize)> {
    pos = skip_whitespace(data, pos);
    if pos >= data.len() || data[pos] != b'{' {
        return Err(ErrorCode::Inval);
    }
    pos = skip_whitespace(data, pos + 1);

    let mut name: Option<String> = None;
    let mut version: Option<String> = None;
    let mut wasm_url: Option<String> = None;
    let mut sha256_hash: Option<String> = None;

    loop {
        if pos >= data.len() {
            return Err(ErrorCode::Inval);
        }
        if data[pos] == b'}' {
            pos += 1;
            break;
        }

        // Parse key
        let (key, after_key) = parse_json_string(data, pos)?;
        pos = skip_whitespace(data, after_key);

        // Expect ':'
        if pos >= data.len() || data[pos] != b':' {
            return Err(ErrorCode::Inval);
        }
        pos = skip_whitespace(data, pos + 1);

        // Parse value (all values are strings)
        let (value, after_value) = parse_json_string(data, pos)?;
        pos = skip_whitespace(data, after_value);

        match key.as_str() {
            "name" => name = Some(value),
            "version" => version = Some(value),
            "wasm_url" => wasm_url = Some(value),
            "sha256_hash" => sha256_hash = Some(value),
            _ => { /* ignore unknown keys */ }
        }

        // Expect ',' or '}'
        if pos < data.len() && data[pos] == b',' {
            pos = skip_whitespace(data, pos + 1);
        }
    }

    let pkg = Package {
        name: name.ok_or(ErrorCode::Inval)?,
        version: version.ok_or(ErrorCode::Inval)?,
        wasm_url: wasm_url.ok_or(ErrorCode::Inval)?,
        sha256_hash: sha256_hash.ok_or(ErrorCode::Inval)?,
    };
    if !is_safe_pkg_identifier(&pkg.name)
        || !is_safe_pkg_identifier(&pkg.version)
        || !is_safe_pkg_url(&pkg.wasm_url)
    {
        return Err(ErrorCode::Inval);
    }
    Ok((pkg, pos))
}

/// Validate a URL/header field against control chars, spaces, backslashes, NUL, and `..`.
fn is_safe_pkg_field(s: &str) -> bool {
    !s.bytes()
        .any(|b| matches!(b, b'\r' | b'\n' | b'\0' | b' ' | b'\t' | b'\\') || b.is_ascii_control())
        && !s.contains("..")
}

/// Validate a package `name` or `version` component destined for `/apps/{name}-{version}.wasm`.
///
/// Rejects empty strings, leading `'.'`, `'/'`, `'\\'`, `".."`, `'\0'`, whitespace, and control bytes
/// so install paths can never create subdirectories, hidden files, or escape `/apps/`.
fn is_safe_pkg_identifier(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('.') && !s.contains('/') && is_safe_pkg_field(s)
}

fn is_safe_pkg_url(s: &str) -> bool {
    !s.is_empty() && is_safe_pkg_field(s)
}

// ── HTTP download request ───────────────────────────────────────────────────

/// Format an HTTP/1.1 GET request for downloading a package's WASM binary.
///
/// Rejects URLs containing CRLF, NUL, spaces, backslashes, or `..` path traversal.
pub fn format_download_request(pkg: &Package) -> WasiResult<Vec<u8>> {
    if !is_safe_pkg_url(&pkg.wasm_url) {
        return Err(ErrorCode::Inval);
    }
    let (host, path) = parse_url_host_path(&pkg.wasm_url);
    if host.is_empty() || !is_safe_pkg_field(host) || !is_safe_pkg_field(path) {
        return Err(ErrorCode::Inval);
    }

    let mut req = Vec::new();
    req.extend_from_slice(b"GET ");
    req.extend_from_slice(path.as_bytes());
    req.extend_from_slice(b" HTTP/1.1\r\n");
    req.extend_from_slice(b"Host: ");
    req.extend_from_slice(host.as_bytes());
    req.extend_from_slice(b"\r\n");
    req.extend_from_slice(b"User-Agent: HR-OS/1.0 wasi-pkg\r\n");
    req.extend_from_slice(b"Accept: application/wasm\r\n");
    req.extend_from_slice(b"Connection: close\r\n");
    req.extend_from_slice(b"\r\n");
    Ok(req)
}

/// Extract host and path from a URL like `http://host/path`.
/// Returns `("host", "/path")`. Falls back to the full URL as host
/// and `"/"` as path if parsing fails.
fn parse_url_host_path(url: &str) -> (&str, &str) {
    // Skip scheme (http:// or https://)
    let after_scheme = if let Some(pos) = url.find("://") {
        &url[pos + 3..]
    } else {
        url
    };

    // Split host and path at first '/'
    if let Some(slash) = after_scheme.find('/') {
        (&after_scheme[..slash], &after_scheme[slash..])
    } else {
        (after_scheme, "/")
    }
}

// ── SHA-256 verification ────────────────────────────────────────────────────

/// SHA-256 block size in bytes.
const SHA256_BLOCK_SIZE: usize = 64;
/// SHA-256 digest size in bytes.
const SHA256_DIGEST_SIZE: usize = 32;

/// SHA-256 initial hash values (first 32 bits of fractional parts of
/// the square roots of the first 8 primes).
const SHA256_H: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// SHA-256 round constants (first 32 bits of fractional parts of
/// the cube roots of the first 64 primes).
const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Compute the SHA-256 digest of `data` (shared across `wasi:pkg` and CSPRNG mixing).
pub(crate) fn sha256(data: &[u8]) -> [u8; SHA256_DIGEST_SIZE] {
    let mut h = SHA256_H;
    let bit_len = (data.len() as u64) * 8;

    // Pad: append 0x80, then zeros, then 8-byte big-endian bit length.
    // Total padded length must be a multiple of 64.
    let mut padded = Vec::from(data);
    padded.push(0x80);
    while padded.len() % SHA256_BLOCK_SIZE != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    // Process each 64-byte block
    for block in padded.as_chunks::<SHA256_BLOCK_SIZE>().0 {
        sha256_compress(&mut h, block);
    }

    // Produce the final digest
    let mut digest = [0u8; SHA256_DIGEST_SIZE];
    for (i, &word) in h.iter().enumerate() {
        let bytes = word.to_be_bytes();
        digest[i * 4] = bytes[0];
        digest[i * 4 + 1] = bytes[1];
        digest[i * 4 + 2] = bytes[2];
        digest[i * 4 + 3] = bytes[3];
    }
    digest
}

/// Process one 64-byte block of SHA-256.
fn sha256_compress(state: &mut [u32; 8], block: &[u8]) {
    let mut w = [0u32; 64];

    // Load 16 big-endian 32-bit words from the block
    for (i, word) in w.iter_mut().enumerate().take(16) {
        let base = i * 4;
        *word = u32::from_be_bytes([
            block[base],
            block[base + 1],
            block[base + 2],
            block[base + 3],
        ]);
    }

    // Extend to 64 words
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    // Initialize working variables
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *state;

    // 64 rounds
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = hh
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        hh = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(hh);
}

/// Convert a byte slice to a lowercase hex string.
fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX_CHARS: &[u8; 16] = b"0123456789abcdef";
    let mut hex = Vec::with_capacity(bytes.len() * 2);
    for &b in bytes {
        hex.push(HEX_CHARS[(b >> 4) as usize]);
        hex.push(HEX_CHARS[(b & 0x0f) as usize]);
    }
    // SAFETY: hex only contains ASCII hex digits.
    unsafe { String::from_utf8_unchecked(hex) }
}

/// Verify that `data` has the expected SHA-256 hash (hex-encoded).
///
/// Returns `true` if the computed digest matches `expected_hex`
/// (case-insensitive comparison).
pub fn verify_sha256(data: &[u8], expected_hex: &str) -> bool {
    if expected_hex.len() != SHA256_DIGEST_SIZE * 2 {
        return false;
    }
    let digest = sha256(data);
    let computed_hex = bytes_to_hex(&digest);

    computed_hex.eq_ignore_ascii_case(expected_hex)
}

// ── Install path ────────────────────────────────────────────────────────────

/// Generate the ExFAT install path for a package under `/apps/`, rejecting empty strings,
/// leading dots, `'/'`, `'\\'`, `".."`, NUL, spaces, and control characters.
pub fn package_install_path(name: &str, version: &str) -> WasiResult<String> {
    if !is_safe_pkg_identifier(name) || !is_safe_pkg_identifier(version) {
        return Err(ErrorCode::Inval);
    }
    Ok(format!("/apps/{}-{}.wasm", name, version))
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    // ── parse_registry ──────────────────────────────────────────────────

    #[test]
    fn test_parse_registry_single_package() {
        let json = br#"[
            {
                "name": "hello",
                "version": "1.0.0",
                "wasm_url": "http://registry.hr-os.dev/hello-1.0.0.wasm",
                "sha256_hash": "abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890"
            }
        ]"#;
        let pkgs = parse_registry(json).unwrap();
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "hello");
        assert_eq!(pkgs[0].version, "1.0.0");
        assert_eq!(
            pkgs[0].wasm_url,
            "http://registry.hr-os.dev/hello-1.0.0.wasm"
        );
        assert_eq!(
            pkgs[0].sha256_hash,
            "abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890"
        );
    }

    #[test]
    fn test_parse_registry_multiple_packages() {
        let json = br#"[
            {
                "name": "app-a",
                "version": "0.1.0",
                "wasm_url": "http://r.dev/a.wasm",
                "sha256_hash": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            },
            {
                "name": "app-b",
                "version": "2.3.4",
                "wasm_url": "http://r.dev/b.wasm",
                "sha256_hash": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
            }
        ]"#;
        let pkgs = parse_registry(json).unwrap();
        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].name, "app-a");
        assert_eq!(pkgs[1].name, "app-b");
        assert_eq!(pkgs[1].version, "2.3.4");
    }

    #[test]
    fn test_parse_registry_empty_array() {
        let json = b"[]";
        let pkgs = parse_registry(json).unwrap();
        assert!(pkgs.is_empty());
    }

    #[test]
    fn test_parse_registry_whitespace_variations() {
        let json = b"  [  {  \"name\"  :  \"x\"  ,  \"version\"  :  \"1\"  ,  \"wasm_url\"  :  \"u\"  ,  \"sha256_hash\"  :  \"h\"  }  ]  ";
        let pkgs = parse_registry(json).unwrap();
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "x");
    }

    #[test]
    fn test_parse_registry_rejects_missing_bracket() {
        let json = b"{\"name\": \"x\"}";
        assert!(parse_registry(json).is_err());
    }

    #[test]
    fn test_parse_registry_rejects_missing_field() {
        // Missing sha256_hash
        let json = br#"[{"name": "x", "version": "1", "wasm_url": "u"}]"#;
        assert!(parse_registry(json).is_err());
    }

    #[test]
    fn test_parse_registry_ignores_unknown_keys() {
        let json = br#"[{
            "name": "app",
            "version": "1.0",
            "wasm_url": "http://x/a.wasm",
            "sha256_hash": "abc123",
            "description": "some extra field"
        }]"#;
        let pkgs = parse_registry(json).unwrap();
        assert_eq!(pkgs[0].name, "app");
    }

    #[test]
    fn test_parse_registry_escaped_strings() {
        let json = br#"[{
            "name": "my\"app",
            "version": "1.0",
            "wasm_url": "http://x/a.wasm",
            "sha256_hash": "abc"
        }]"#;
        let pkgs = parse_registry(json).unwrap();
        assert_eq!(pkgs[0].name, "my\"app");
    }

    #[test]
    fn test_parse_registry_rejects_empty_input() {
        assert!(parse_registry(b"").is_err());
    }

    #[test]
    fn test_parse_registry_rejects_unterminated_array() {
        let json = br#"[{"name": "x", "version": "1", "wasm_url": "u", "sha256_hash": "h"}"#;
        assert!(parse_registry(json).is_err());
    }

    // ── format_download_request ─────────────────────────────────────────

    #[test]
    fn test_format_download_request_basic() {
        let pkg = Package {
            name: String::from("hello"),
            version: String::from("1.0.0"),
            wasm_url: String::from("http://registry.dev/pkgs/hello-1.0.0.wasm"),
            sha256_hash: String::from("abc123"),
        };
        let req = format_download_request(&pkg).unwrap();
        let text = String::from_utf8(req).unwrap();
        assert!(text.starts_with("GET /pkgs/hello-1.0.0.wasm HTTP/1.1\r\n"));
        assert!(text.contains("Host: registry.dev\r\n"));
        assert!(text.contains("User-Agent: HR-OS/1.0 wasi-pkg\r\n"));
        assert!(text.contains("Accept: application/wasm\r\n"));
        assert!(text.contains("Connection: close\r\n"));
        assert!(text.ends_with("\r\n\r\n"));
    }

    #[test]
    fn test_format_download_request_url_without_path() {
        let pkg = Package {
            name: String::from("bare"),
            version: String::from("0.1"),
            wasm_url: String::from("http://example.com"),
            sha256_hash: String::from("000"),
        };
        let req = format_download_request(&pkg).unwrap();
        let text = String::from_utf8(req).unwrap();
        assert!(text.starts_with("GET / HTTP/1.1\r\n"));
        assert!(text.contains("Host: example.com\r\n"));
    }

    #[test]
    fn test_format_download_request_https_url() {
        let pkg = Package {
            name: String::from("secure"),
            version: String::from("2.0"),
            wasm_url: String::from("https://secure.dev/bin/secure-2.0.wasm"),
            sha256_hash: String::from("fff"),
        };
        let req = format_download_request(&pkg).unwrap();
        let text = String::from_utf8(req).unwrap();
        assert!(text.starts_with("GET /bin/secure-2.0.wasm HTTP/1.1\r\n"));
        assert!(text.contains("Host: secure.dev\r\n"));
    }

    // ── verify_sha256 ───────────────────────────────────────────────────

    #[test]
    fn test_verify_sha256_empty_input() {
        // SHA-256 of empty string
        let expected = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert!(verify_sha256(b"", expected));
    }

    #[test]
    fn test_verify_sha256_hello_world() {
        // SHA-256 of "hello world"
        let expected = "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";
        assert!(verify_sha256(b"hello world", expected));
    }

    #[test]
    fn test_verify_sha256_case_insensitive() {
        let expected_upper = "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855";
        assert!(verify_sha256(b"", expected_upper));
    }

    #[test]
    fn test_verify_sha256_wrong_hash() {
        let wrong = "0000000000000000000000000000000000000000000000000000000000000000";
        assert!(!verify_sha256(b"hello world", wrong));
    }

    #[test]
    fn test_verify_sha256_wrong_length() {
        assert!(!verify_sha256(b"data", "tooshort"));
        assert!(!verify_sha256(b"data", ""));
    }

    #[test]
    fn test_verify_sha256_abc() {
        // SHA-256 of "abc"
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_sha256(b"abc", expected));
    }

    #[test]
    fn test_verify_sha256_longer_input() {
        // SHA-256 of "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        let input = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        let expected = "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1";
        assert!(verify_sha256(input, expected));
    }

    // ── package_install_path ────────────────────────────────────────────

    #[test]
    fn test_package_install_path_basic() {
        assert_eq!(
            package_install_path("hello", "1.0.0").unwrap(),
            "/apps/hello-1.0.0.wasm"
        );
    }

    #[test]
    fn test_package_install_path_complex_name() {
        assert_eq!(
            package_install_path("my-cool-app", "0.42.1-beta").unwrap(),
            "/apps/my-cool-app-0.42.1-beta.wasm"
        );
    }

    #[test]
    fn test_package_install_path_empty_parts() {
        assert_eq!(package_install_path("", ""), Err(ErrorCode::Inval));
        assert_eq!(package_install_path("app", ""), Err(ErrorCode::Inval));
        assert_eq!(package_install_path("", "1.0.0"), Err(ErrorCode::Inval));
    }

    // ── Internal helper tests ───────────────────────────────────────────

    #[test]
    fn test_parse_url_host_path_http() {
        let (host, path) = parse_url_host_path("http://example.com/foo/bar");
        assert_eq!(host, "example.com");
        assert_eq!(path, "/foo/bar");
    }

    #[test]
    fn test_parse_url_host_path_no_path() {
        let (host, path) = parse_url_host_path("http://example.com");
        assert_eq!(host, "example.com");
        assert_eq!(path, "/");
    }

    #[test]
    fn test_parse_url_host_path_no_scheme() {
        let (host, path) = parse_url_host_path("example.com/stuff");
        assert_eq!(host, "example.com");
        assert_eq!(path, "/stuff");
    }

    #[test]
    fn test_sha256_known_vectors() {
        // Additional NIST test: single 'a'
        let digest = sha256(b"a");
        let hex = bytes_to_hex(&digest);
        assert_eq!(
            hex,
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
        );
    }

    #[test]
    fn test_bytes_to_hex_roundtrip() {
        let input = [0x00, 0xff, 0xab, 0x12];
        let hex = bytes_to_hex(&input);
        assert_eq!(hex, "00ffab12");
    }

    #[test]
    fn test_parse_json_string_basic() {
        let data = b"\"hello\"";
        let (s, pos) = parse_json_string(data, 0).unwrap();
        assert_eq!(s, "hello");
        assert_eq!(pos, 7);
    }

    #[test]
    fn test_parse_json_string_escaped() {
        let data = br#""he\"llo""#;
        let (s, pos) = parse_json_string(data, 0).unwrap();
        assert_eq!(s, "he\"llo");
        assert_eq!(pos, data.len());
    }

    #[test]
    fn test_parse_json_string_rejects_unterminated() {
        let data = b"\"unterminated";
        assert!(parse_json_string(data, 0).is_err());
    }

    #[test]
    fn test_package_struct_clone_eq() {
        let pkg = Package {
            name: String::from("test"),
            version: String::from("1.0"),
            wasm_url: String::from("http://x/t.wasm"),
            sha256_hash: String::from("abc"),
        };
        let cloned = pkg.clone();
        assert_eq!(pkg, cloned);
    }

    #[test]
    fn test_registry_struct_construction() {
        let registry = Registry {
            url: String::from("http://registry.hr-os.dev"),
            packages: vec![Package {
                name: String::from("test"),
                version: String::from("1.0"),
                wasm_url: String::from("http://x/t.wasm"),
                sha256_hash: String::from("abc"),
            }],
        };
        assert_eq!(registry.url, "http://registry.hr-os.dev");
        assert_eq!(registry.packages.len(), 1);
    }

    // ── Registry with multiple packages ─────────────────────────────────

    #[test]
    fn test_parse_registry_three_packages() {
        let json = br#"[
            {
                "name": "alpha",
                "version": "0.1.0",
                "wasm_url": "http://r.dev/alpha.wasm",
                "sha256_hash": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            },
            {
                "name": "beta",
                "version": "1.2.3",
                "wasm_url": "http://r.dev/beta.wasm",
                "sha256_hash": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
            },
            {
                "name": "gamma",
                "version": "3.0.0-rc1",
                "wasm_url": "https://r.dev/gamma.wasm",
                "sha256_hash": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"
            }
        ]"#;
        let pkgs = parse_registry(json).unwrap();
        assert_eq!(pkgs.len(), 3);
        assert_eq!(pkgs[0].name, "alpha");
        assert_eq!(pkgs[1].name, "beta");
        assert_eq!(pkgs[2].name, "gamma");
        assert_eq!(pkgs[2].version, "3.0.0-rc1");
    }

    #[test]
    fn test_registry_struct_with_multiple_packages() {
        let registry = Registry {
            url: String::from("http://registry.hr-os.dev"),
            packages: vec![
                Package {
                    name: String::from("app-a"),
                    version: String::from("1.0"),
                    wasm_url: String::from("http://r.dev/a.wasm"),
                    sha256_hash: String::from("aaa"),
                },
                Package {
                    name: String::from("app-b"),
                    version: String::from("2.0"),
                    wasm_url: String::from("http://r.dev/b.wasm"),
                    sha256_hash: String::from("bbb"),
                },
                Package {
                    name: String::from("app-c"),
                    version: String::from("3.0"),
                    wasm_url: String::from("http://r.dev/c.wasm"),
                    sha256_hash: String::from("ccc"),
                },
            ],
        };
        assert_eq!(registry.packages.len(), 3);
        assert_eq!(registry.packages[0].name, "app-a");
        assert_eq!(registry.packages[2].name, "app-c");
    }

    #[test]
    fn test_registry_package_lookup_by_name() {
        let json = br#"[
            {"name": "web-server", "version": "2.1.0", "wasm_url": "http://r/ws.wasm", "sha256_hash": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1"},
            {"name": "cli-tool", "version": "0.5.0", "wasm_url": "http://r/ct.wasm", "sha256_hash": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa2"}
        ]"#;
        let pkgs = parse_registry(json).unwrap();
        let found = pkgs.iter().find(|p| p.name == "cli-tool");
        assert!(found.is_some());
        assert_eq!(found.unwrap().version, "0.5.0");
    }

    // ── SHA-256 with known test vectors ─────────────────────────────────

    #[test]
    fn test_sha256_empty_string() {
        let digest = sha256(b"");
        let hex = bytes_to_hex(&digest);
        assert_eq!(
            hex,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn test_sha256_single_a() {
        let digest = sha256(b"a");
        let hex = bytes_to_hex(&digest);
        assert_eq!(
            hex,
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
        );
    }

    #[test]
    fn test_sha256_abc() {
        let digest = sha256(b"abc");
        let hex = bytes_to_hex(&digest);
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_sha256_hello_world() {
        let digest = sha256(b"hello world");
        let hex = bytes_to_hex(&digest);
        assert_eq!(
            hex,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
    }

    #[test]
    fn test_sha256_448_bit_message() {
        // NIST test vector: 448-bit message
        let input = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        let digest = sha256(input);
        let hex = bytes_to_hex(&digest);
        assert_eq!(
            hex,
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn test_sha256_exactly_64_bytes() {
        // Input that is exactly one SHA-256 block (64 bytes) — tests boundary.
        let input = b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_eq!(input.len(), 64);
        let digest = sha256(input);
        let hex = bytes_to_hex(&digest);
        // Just verify it produces a valid 64-char hex string.
        assert_eq!(hex.len(), 64);
    }

    #[test]
    fn test_sha256_65_bytes() {
        // One byte past a block boundary — tests padding across blocks.
        let input = alloc::vec![b'A'; 65];
        let digest = sha256(&input);
        let hex = bytes_to_hex(&digest);
        assert_eq!(hex.len(), 64);
    }

    #[test]
    fn test_verify_sha256_mixed_case_expected() {
        // Upper and lower case hex should both match.
        assert!(verify_sha256(
            b"abc",
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        ));
        assert!(verify_sha256(
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        ));
    }

    #[test]
    fn test_verify_sha256_reject_truncated() {
        assert!(!verify_sha256(b"abc", "ba7816bf"));
    }

    #[test]
    fn test_verify_sha256_reject_extra_chars() {
        let bad = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad00";
        assert!(!verify_sha256(b"abc", bad));
    }

    // ── Package path generation edge cases ──────────────────────────────

    #[test]
    fn test_package_install_path_with_dots_in_version() {
        assert_eq!(
            package_install_path("my-app", "1.2.3").unwrap(),
            "/apps/my-app-1.2.3.wasm"
        );
    }

    #[test]
    fn test_package_install_path_with_pre_release() {
        assert_eq!(
            package_install_path("server", "2.0.0-alpha.1").unwrap(),
            "/apps/server-2.0.0-alpha.1.wasm"
        );
    }

    #[test]
    fn test_package_install_path_underscore_name() {
        assert_eq!(
            package_install_path("my_app", "1.0").unwrap(),
            "/apps/my_app-1.0.wasm"
        );
    }

    #[test]
    fn test_package_install_path_at_sign_in_name() {
        assert_eq!(
            package_install_path("@scope_pkg", "0.1").unwrap(),
            "/apps/@scope_pkg-0.1.wasm"
        );
        // Subdirectory slash inside package name or version must be rejected
        assert_eq!(
            package_install_path("@scope/pkg", "0.1"),
            Err(ErrorCode::Inval)
        );
        assert_eq!(
            package_install_path("pkg", "0.1/evil"),
            Err(ErrorCode::Inval)
        );
    }

    #[test]
    fn test_package_install_path_unicode_name() {
        assert_eq!(
            package_install_path("données", "1.0").unwrap(),
            "/apps/données-1.0.wasm"
        );
    }

    #[test]
    fn test_package_install_path_very_long_name() {
        let long_name = "a".repeat(200);
        let path = package_install_path(&long_name, "1.0").unwrap();
        assert!(path.starts_with("/apps/"));
        assert!(path.ends_with("-1.0.wasm"));
        assert!(path.len() > 200);
    }

    #[test]
    fn test_package_install_path_special_version() {
        assert_eq!(
            package_install_path("tool", "0.0.0+build.123").unwrap(),
            "/apps/tool-0.0.0+build.123.wasm"
        );
    }

    // ── Additional helpers ──────────────────────────────────────────────

    #[test]
    fn test_bytes_to_hex_empty() {
        assert_eq!(bytes_to_hex(&[]), "");
    }

    #[test]
    fn test_bytes_to_hex_all_zeros() {
        assert_eq!(bytes_to_hex(&[0, 0, 0, 0]), "00000000");
    }

    #[test]
    fn test_bytes_to_hex_all_ff() {
        assert_eq!(bytes_to_hex(&[0xFF, 0xFF]), "ffff");
    }

    #[test]
    fn test_parse_url_host_path_with_port() {
        let (host, path) = parse_url_host_path("http://example.com:8080/api");
        assert_eq!(host, "example.com:8080");
        assert_eq!(path, "/api");
    }

    #[test]
    fn test_parse_url_host_path_https() {
        let (host, path) = parse_url_host_path("https://secure.example.com/data");
        assert_eq!(host, "secure.example.com");
        assert_eq!(path, "/data");
    }

    #[test]
    fn test_parse_json_string_with_newline_escape() {
        let data = br#""hello\nworld""#;
        let (s, _pos) = parse_json_string(data, 0).unwrap();
        assert_eq!(s, "hello\nworld");
    }

    #[test]
    fn test_parse_json_string_with_tab_escape() {
        let data = br#""col1\tcol2""#;
        let (s, _pos) = parse_json_string(data, 0).unwrap();
        assert_eq!(s, "col1\tcol2");
    }

    #[test]
    fn test_parse_json_string_with_backslash_escape() {
        let data = br#""path\\to\\file""#;
        let (s, _pos) = parse_json_string(data, 0).unwrap();
        assert_eq!(s, "path\\to\\file");
    }

    #[test]
    fn test_parse_json_string_with_slash_escape() {
        let data = br#""a\/b""#;
        let (s, _pos) = parse_json_string(data, 0).unwrap();
        assert_eq!(s, "a/b");
    }

    #[test]
    fn test_format_download_request_with_deep_path() {
        let pkg = Package {
            name: String::from("deep"),
            version: String::from("1.0"),
            wasm_url: String::from("http://r.dev/a/b/c/d/deep.wasm"),
            sha256_hash: String::from("xyz"),
        };
        let req = format_download_request(&pkg).unwrap();
        let text = String::from_utf8(req).unwrap();
        assert!(text.starts_with("GET /a/b/c/d/deep.wasm HTTP/1.1\r\n"));
        assert!(text.contains("Host: r.dev\r\n"));
    }

    #[test]
    fn test_pkg_rejects_crlf_nul_spaces_and_dotdot_traversal() {
        assert_eq!(
            package_install_path("../etc/passwd", "1.0"),
            Err(ErrorCode::Inval)
        );
        assert_eq!(
            package_install_path("ok", "1.0/../../boot"),
            Err(ErrorCode::Inval)
        );
        assert_eq!(
            package_install_path("bad name", "1.0"),
            Err(ErrorCode::Inval)
        );
        assert_eq!(
            package_install_path("bad\0name", "1.0"),
            Err(ErrorCode::Inval)
        );
        assert_eq!(
            package_install_path("bad\r\nname", "1.0"),
            Err(ErrorCode::Inval)
        );

        let smuggled_pkg = Package {
            name: String::from("ok"),
            version: String::from("1.0"),
            wasm_url: String::from("http://r.dev/a.wasm HTTP/1.1\r\nHost: evil\r\n\r\n"),
            sha256_hash: String::from("abc"),
        };
        assert_eq!(
            format_download_request(&smuggled_pkg),
            Err(ErrorCode::Inval)
        );

        let traversal_json = br#"[{"name": "../../pwn", "version": "1.0", "wasm_url": "http://r.dev/a.wasm", "sha256_hash": "abc"}]"#;
        assert_eq!(parse_registry(traversal_json), Err(ErrorCode::Inval));
        let crlf_json = br#"[{"name": "ok", "version": "1.0", "wasm_url": "http://r.dev/a\r\nHost: evil", "sha256_hash": "abc"}]"#;
        assert_eq!(parse_registry(crlf_json), Err(ErrorCode::Inval));

        // Reject '../etc', leading '.', '/', '\\', NUL, and empty name/version
        for (bad_name, bad_ver) in [
            ("../etc", "1.0"),
            (".hidden", "1.0"),
            ("pkg", ".1.0"),
            ("sub/pkg", "1.0"),
            ("pkg", "1/0"),
            ("sub\\pkg", "1.0"),
            ("pkg", "1\\0"),
            ("pkg\0x", "1.0"),
            ("pkg", "1.0\0"),
            ("", "1.0"),
            ("pkg", ""),
        ] {
            assert_eq!(
                package_install_path(bad_name, bad_ver),
                Err(ErrorCode::Inval),
                "expected Inval for ({bad_name:?}, {bad_ver:?})"
            );
        }
    }

    #[test]
    fn test_parse_registry_supports_more_than_eight_packages() {
        let mut json = String::from("[");
        for idx in 0..32usize {
            if idx > 0 {
                json.push(',');
            }
            json.push_str(&format!(
                r#"{{"name":"pkg-{idx}","version":"1.0.{idx}","wasm_url":"http://r.dev/pkg-{idx}.wasm","sha256_hash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}}"#
            ));
        }
        json.push(']');
        let parsed = parse_registry(json.as_bytes()).expect("32-package registry must parse");
        assert_eq!(parsed.len(), 32);
        assert_eq!(parsed[0].name, "pkg-0");
        assert_eq!(parsed[31].name, "pkg-31");
        assert_eq!(parsed[31].version, "1.0.31");
    }
}
