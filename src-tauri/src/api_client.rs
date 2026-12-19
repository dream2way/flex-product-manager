use std::ffi::c_void;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

const MAX_JSON_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_DOWNLOAD_BYTES: usize = 128 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IO_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiScheme {
    LoopbackHttp,
    Https,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedApiEndpoint {
    pub scheme: ApiScheme,
    pub host: String,
    pub port: u16,
    pub base_path: String,
    pub normalized_base_url: String,
}

impl ValidatedApiEndpoint {
    pub fn host_header(&self) -> String {
        match (&self.scheme, self.port) {
            (ApiScheme::Https, 443) => self.host.clone(),
            _ => format!("{}:{}", self.host, self.port),
        }
    }
}

pub fn validate_api_base_url(raw: &str) -> Result<ValidatedApiEndpoint, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Catalog server URL cannot be empty.".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Catalog server URL cannot contain whitespace or control characters.".to_string());
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err("Catalog server base URL cannot include query strings or fragments.".to_string());
    }
    if trimmed.contains('@') {
        return Err("Catalog server URL cannot include embedded credentials.".to_string());
    }

    let (scheme, rest) = if let Some(after) = trimmed.strip_prefix("https://") {
        (ApiScheme::Https, after)
    } else if let Some(after) = trimmed.strip_prefix("http://") {
        (ApiScheme::LoopbackHttp, after)
    } else {
        return Err(
            "Unsupported server URL scheme. Use https:// in production or http://127.0.0.1:<port> for local development."
                .to_string(),
        );
    };

    let (authority, base_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, String::new()),
    };

    if authority.is_empty() || authority.contains('[') || authority.contains(']') {
        return Err("Invalid server host authority.".to_string());
    }

    let (host, port) = if let Some(colon) = authority.rfind(':') {
        let h = &authority[..colon];
        let p_str = &authority[colon + 1..];
        let p = p_str
            .parse::<u16>()
            .map_err(|_| format!("Invalid server port '{}'.", p_str))?;
        if p == 0 {
            return Err("Server port must be between 1 and 65535.".to_string());
        }
        (h.to_ascii_lowercase(), p)
    } else {
        let default_port = match scheme {
            ApiScheme::Https => 443,
            ApiScheme::LoopbackHttp => {
                return Err(
                    "Local development URL must include an explicit port (e.g. http://127.0.0.1:8787)."
                        .to_string(),
                )
            }
        };
        (authority.to_ascii_lowercase(), default_port)
    };

    if host.is_empty() {
        return Err("Server hostname cannot be empty.".to_string());
    }

    if scheme == ApiScheme::LoopbackHttp && host != "127.0.0.1" {
        return Err(
            "Plaintext HTTP is permitted ONLY for explicit loopback 127.0.0.1:<port>. Remote APIs must use HTTPS."
                .to_string(),
        );
    }

    let normalized_base_url = match scheme {
        ApiScheme::LoopbackHttp => format!("http://{}:{}{}", host, port, base_path),
        ApiScheme::Https if port == 443 => format!("https://{}{}", host, base_path),
        ApiScheme::Https => format!("https://{}:{}{}", host, port, base_path),
    };

    Ok(ValidatedApiEndpoint {
        scheme,
        host,
        port,
        base_path,
        normalized_base_url,
    })
}

pub fn validate_api_path(rel_path: &str) -> Result<String, String> {
    if !rel_path.starts_with('/') {
        return Err("API request path must start with '/'.".to_string());
    }
    if rel_path.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("API request path contains invalid whitespace or control characters.".to_string());
    }
    if rel_path.contains("..") {
        return Err("API request path cannot contain '..' segments.".to_string());
    }
    Ok(rel_path.to_string())
}

#[derive(Debug, Clone)]
pub struct HttpResponseData {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponseData {
    pub fn header(&self, name: &str) -> Option<&str> {
        let target = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(k, _)| k == &target)
            .map(|(_, v)| v.as_str())
    }
}

pub fn http_get(
    endpoint: &ValidatedApiEndpoint,
    rel_path: &str,
    bearer_token: Option<&str>,
    max_bytes: usize,
) -> Result<HttpResponseData, String> {
    request_impl(endpoint, "GET", rel_path, None, bearer_token, max_bytes)
}

pub fn http_post_json(
    endpoint: &ValidatedApiEndpoint,
    rel_path: &str,
    json_body: &str,
    bearer_token: Option<&str>,
) -> Result<HttpResponseData, String> {
    request_impl(
        endpoint,
        "POST",
        rel_path,
        Some(json_body.as_bytes()),
        bearer_token,
        MAX_JSON_RESPONSE_BYTES,
    )
}

pub fn http_get_json_value<T: serde::de::DeserializeOwned>(
    endpoint: &ValidatedApiEndpoint,
    rel_path: &str,
    bearer_token: Option<&str>,
) -> Result<T, String> {
    let resp = http_get(endpoint, rel_path, bearer_token, MAX_JSON_RESPONSE_BYTES)?;
    decode_json_response(resp)
}

pub fn http_post_json_value<T: serde::de::DeserializeOwned>(
    endpoint: &ValidatedApiEndpoint,
    rel_path: &str,
    json_body: &str,
    bearer_token: Option<&str>,
) -> Result<T, String> {
    let resp = http_post_json(endpoint, rel_path, json_body, bearer_token)?;
    decode_json_response(resp)
}

pub fn http_download_bytes(
    endpoint: &ValidatedApiEndpoint,
    rel_path: &str,
    bearer_token: Option<&str>,
) -> Result<HttpResponseData, String> {
    let resp = http_get(endpoint, rel_path, bearer_token, MAX_DOWNLOAD_BYTES)?;
    if !(200..300).contains(&resp.status) {
        let msg = extract_error_message(&resp.body)
            .unwrap_or_else(|| format!("Download failed with HTTP {}", resp.status));
        return Err(msg);
    }
    Ok(resp)
}

fn decode_json_response<T: serde::de::DeserializeOwned>(resp: HttpResponseData) -> Result<T, String> {
    if !(200..300).contains(&resp.status) {
        let detail = extract_error_message(&resp.body)
            .unwrap_or_else(|| format!("API request failed with HTTP {}", resp.status));
        return Err(format!("HTTP {}: {}", resp.status, detail));
    }
    let raw = std::str::from_utf8(&resp.body)
        .map_err(|e| format!("API response is not valid UTF-8: {}", e))?;
    serde_json::from_str::<T>(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Failed parsing API JSON response: {}", e))
}

fn extract_error_message(body: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct ErrBody {
        error: Option<String>,
    }
    serde_json::from_slice::<ErrBody>(body)
        .ok()
        .and_then(|e| e.error)
}

fn request_impl(
    endpoint: &ValidatedApiEndpoint,
    method: &str,
    rel_path: &str,
    body: Option<&[u8]>,
    bearer_token: Option<&str>,
    max_bytes: usize,
) -> Result<HttpResponseData, String> {
    let valid_path = validate_api_path(rel_path)?;
    let full_path = if endpoint.base_path.is_empty() {
        valid_path
    } else {
        format!("{}{}", endpoint.base_path, valid_path)
    };
    if let Some(tok) = bearer_token {
        if tok.chars().any(|c| c == '\r' || c == '\n' || c == '\0') {
            return Err("Session token contains invalid control characters.".to_string());
        }
    }

    match endpoint.scheme {
        ApiScheme::LoopbackHttp => {
            request_loopback_tcp(endpoint, method, &full_path, body, bearer_token, max_bytes)
        }
        ApiScheme::Https => {
            request_winhttp_https(endpoint, method, &full_path, body, bearer_token, max_bytes)
        }
    }
}

fn request_loopback_tcp(
    endpoint: &ValidatedApiEndpoint,
    method: &str,
    full_path: &str,
    body: Option<&[u8]>,
    bearer_token: Option<&str>,
    max_bytes: usize,
) -> Result<HttpResponseData, String> {
    let addr: SocketAddr = format!("127.0.0.1:{}", endpoint.port)
        .parse()
        .map_err(|e| format!("Invalid loopback address: {}", e))?;
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
        .map_err(|e| format!("Unable to reach local dev API at {}: {}", addr, e))?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let mut req = format!(
        "{method} {full_path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept: application/json, application/zip\r\nUser-Agent: FlexProductManager-CleanRoom/0.1.0\r\n",
        method = method,
        full_path = full_path,
        host = endpoint.host_header(),
    );
    if let Some(tok) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) {
        req.push_str(&format!("Authorization: Bearer {}\r\n", tok));
    }
    if let Some(payload) = body {
        req.push_str("Content-Type: application/json; charset=utf-8\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");

    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Failed sending HTTP request: {}", e))?;
    if let Some(payload) = body {
        stream
            .write_all(payload)
            .map_err(|e| format!("Failed sending HTTP request body: {}", e))?;
    }
    stream
        .flush()
        .map_err(|e| format!("Failed flushing HTTP request: {}", e))?;

    let mut raw_buf = Vec::new();
    let mut chunk = [0u8; 16384];
    let hard_cap = max_bytes.saturating_add(64 * 1024);
    loop {
        let n = stream
            .read(&mut chunk)
            .map_err(|e| format!("Failed reading HTTP response: {}", e))?;
        if n == 0 {
            break;
        }
        if raw_buf.len().saturating_add(n) > hard_cap {
            return Err(format!("HTTP response exceeded safety cap ({} bytes).", hard_cap));
        }
        raw_buf.extend_from_slice(&chunk[..n]);
    }

    parse_http1_response(&raw_buf, max_bytes)
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn decode_chunked_body(raw: &[u8], max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    loop {
        let line_end = raw[pos..]
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| "Malformed chunked HTTP response.".to_string())?;
        let size_str = std::str::from_utf8(&raw[pos..pos + line_end])
            .map_err(|_| "Invalid UTF-8 in chunk size.".to_string())?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| format!("Invalid HTTP chunk size '{}'.", size_str))?;
        pos += line_end + 2;
        if size == 0 {
            break;
        }
        if out.len().saturating_add(size) > max_bytes {
            return Err("Chunked response exceeded size limit.".to_string());
        }
        if pos + size + 2 > raw.len() {
            return Err("Truncated chunked HTTP response body.".to_string());
        }
        out.extend_from_slice(&raw[pos..pos + size]);
        pos += size + 2;
    }
    Ok(out)
}

fn parse_http1_response(raw: &[u8], max_bytes: usize) -> Result<HttpResponseData, String> {
    let hdr_end = find_header_end(raw)
        .ok_or_else(|| "Malformed HTTP response (missing header terminator).".to_string())?;
    let hdr_text = std::str::from_utf8(&raw[..hdr_end])
        .map_err(|_| "HTTP response headers are not valid UTF-8.".to_string())?;
    let mut lines = hdr_text.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "Empty HTTP status line.".to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("Invalid HTTP status line '{}'.", status_line))?;

    let mut headers = Vec::new();
    let mut is_chunked = false;
    let mut content_len: Option<usize> = None;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            } else if key == "content-length" {
                content_len = val.parse::<usize>().ok();
            }
            headers.push((key, val));
        }
    }

    let raw_body = &raw[hdr_end + 4..];
    let body = if is_chunked {
        decode_chunked_body(raw_body, max_bytes)?
    } else if let Some(len) = content_len {
        if len > max_bytes {
            return Err("HTTP Content-Length exceeds maximum limit.".to_string());
        }
        if raw_body.len() < len {
            return Err("Truncated HTTP response body.".to_string());
        }
        raw_body[..len].to_vec()
    } else {
        if raw_body.len() > max_bytes {
            return Err("HTTP response body exceeds maximum limit.".to_string());
        }
        raw_body.to_vec()
    };

    Ok(HttpResponseData {
        status,
        headers,
        body,
    })
}

// Native Windows WinHTTP client for production HTTPS endpoints (no external TLS crate required).
#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        psz_agent_w: *const u16,
        dw_access_type: u32,
        psz_proxy_w: *const u16,
        psz_proxy_bypass_w: *const u16,
        dw_flags: u32,
    ) -> *mut c_void;
    fn WinHttpConnect(
        h_session: *mut c_void,
        pswz_server_name: *const u16,
        n_server_port: u16,
        dw_reserved: u32,
    ) -> *mut c_void;
    fn WinHttpOpenRequest(
        h_connect: *mut c_void,
        pwsz_verb: *const u16,
        pwsz_object_name: *const u16,
        pwsz_version: *const u16,
        pwsz_referrer: *const u16,
        ppwsz_accept_types: *const *const u16,
        dw_flags: u32,
    ) -> *mut c_void;
    fn WinHttpSetOption(
        h_internet: *mut c_void,
        dw_option: u32,
        lp_buffer: *const c_void,
        dw_buffer_length: u32,
    ) -> i32;
    fn WinHttpAddRequestHeaders(
        h_request: *mut c_void,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        dw_modifiers: u32,
    ) -> i32;
    fn WinHttpSendRequest(
        h_request: *mut c_void,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        lp_optional: *const c_void,
        dw_optional_length: u32,
        dw_total_length: u32,
        dw_context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h_request: *mut c_void, lp_reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        h_request: *mut c_void,
        dw_info_level: u32,
        pwsz_name: *const u16,
        lp_buffer: *mut c_void,
        lpdw_buffer_length: *mut u32,
        lpdw_index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(
        h_request: *mut c_void,
        lp_buffer: *mut c_void,
        dw_number_of_bytes_to_read: u32,
        lpdw_number_of_bytes_read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(h_internet: *mut c_void) -> i32;
}

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
const WINHTTP_DISABLE_REDIRECTS: u32 = 0x0000_0002;
const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct WinHttpGuard(*mut c_void);
impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn request_winhttp_https(
    endpoint: &ValidatedApiEndpoint,
    method: &str,
    full_path: &str,
    body: Option<&[u8]>,
    bearer_token: Option<&str>,
    max_bytes: usize,
) -> Result<HttpResponseData, String> {
    unsafe {
        let agent = to_wide("FlexProductManager-CleanRoom/0.1.0");
        let h_session = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if h_session.is_null() {
            return Err("WinHttpOpen failed for HTTPS request.".to_string());
        }
        let _session_guard = WinHttpGuard(h_session);

        let host_w = to_wide(&endpoint.host);
        let h_connect = WinHttpConnect(h_session, host_w.as_ptr(), endpoint.port, 0);
        if h_connect.is_null() {
            return Err(format!("WinHttpConnect failed for {}.", endpoint.host));
        }
        let _conn_guard = WinHttpGuard(h_connect);

        let method_w = to_wide(method);
        let path_w = to_wide(full_path);
        let h_req = WinHttpOpenRequest(
            h_connect,
            method_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            return Err("WinHttpOpenRequest failed.".to_string());
        }
        let _req_guard = WinHttpGuard(h_req);

        let disable_redirects = WINHTTP_DISABLE_REDIRECTS;
        WinHttpSetOption(
            h_req,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disable_redirects as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );

        let mut hdrs = String::from("Accept: application/json, application/zip\r\n");
        if let Some(tok) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) {
            hdrs.push_str(&format!("Authorization: Bearer {}\r\n", tok));
        }
        if body.is_some() {
            hdrs.push_str("Content-Type: application/json; charset=utf-8\r\n");
        }
        let hdrs_w = to_wide(&hdrs);
        WinHttpAddRequestHeaders(
            h_req,
            hdrs_w.as_ptr(),
            u32::MAX,
            WINHTTP_ADDREQ_FLAG_ADD,
        );

        let (opt_ptr, opt_len) = match body {
            Some(b) => (b.as_ptr().cast::<c_void>(), b.len() as u32),
            None => (std::ptr::null(), 0),
        };
        if WinHttpSendRequest(h_req, std::ptr::null(), 0, opt_ptr, opt_len, opt_len, 0) == 0 {
            return Err("WinHttpSendRequest failed for HTTPS endpoint.".to_string());
        }
        if WinHttpReceiveResponse(h_req, std::ptr::null_mut()) == 0 {
            return Err("WinHttpReceiveResponse failed for HTTPS endpoint.".to_string());
        }

        let mut status_code: u32 = 0;
        let mut status_size: u32 = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_size,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err("WinHttpQueryHeaders failed reading status code.".to_string());
        }

        let mut out = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut bytes_read: u32 = 0;
            if WinHttpReadData(
                h_req,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut bytes_read,
            ) == 0
            {
                return Err("WinHttpReadData failed.".to_string());
            }
            if bytes_read == 0 {
                break;
            }
            if out.len().saturating_add(bytes_read as usize) > max_bytes {
                return Err("HTTPS response exceeded maximum safety size limit.".to_string());
            }
            out.extend_from_slice(&buf[..bytes_read as usize]);
        }

        Ok(HttpResponseData {
            status: status_code as u16,
            headers: Vec::new(),
            body: out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn validates_loopback_dev_and_production_https_only() {
        assert!(validate_api_base_url("http://127.0.0.1:8787").is_ok());
        assert!(validate_api_base_url("https://catalog.example.com/api").is_ok());
        assert!(validate_api_base_url("https://catalog.example.com:8443").is_ok());

        for bad in [
            "",
            "   ",
            "http://example.com",
            "http://localhost:8787",
            "http://127.0.0.1",
            "http://127.0.0.1:0",
            "https://user:pass@example.com",
            "https://example.com?foo=bar",
            "https://example.com#frag",
            "ftp://127.0.0.1:8787",
            "javascript:alert(1)",
        ] {
            assert!(
                validate_api_base_url(bad).is_err(),
                "expected URL '{}' to be rejected",
                bad
            );
        }

        assert!(validate_api_path("/v1/catalog").is_ok());
        assert!(validate_api_path("v1/catalog").is_err());
        assert!(validate_api_path("/v1/../evil").is_err());
        assert!(validate_api_path("/v1/cat\r\nInjected: 1").is_err());
    }

    #[test]
    fn loopback_http_client_attaches_bearer_token_and_parses_json() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral loopback");
        let port = listener.local_addr().unwrap().port();
        let expected_host = format!("127.0.0.1:{}", port);

        let handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.contains("GET /v1/health HTTP/1.1"));
            assert!(req.contains(&format!("Host: {}", expected_host)));
            assert!(req.contains("Authorization: Bearer secret-session-tok"));
            let body = r#"{"ok":true,"api_version":"1.0"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).unwrap();
        });

        let endpoint = validate_api_base_url(&format!("http://127.0.0.1:{}", port)).unwrap();
        let parsed: serde_json::Value =
            http_get_json_value(&endpoint, "/v1/health", Some("secret-session-tok"))
                .expect("loopback json ok");
        assert_eq!(parsed["ok"], serde_json::Value::Bool(true));
        handle.join().unwrap();
    }
}
