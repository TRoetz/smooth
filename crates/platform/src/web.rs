//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url, LIMIT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// Not more than about `limit` bytes. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    request("GET", url, None, None, limit, 10_000, &mut so_far)
}

/// One OpenAI-compatible chat request: a JSON body, a bearer key when the
/// provider takes one, and a long wait for a model to think. The endpoints
/// in `models.yml` live on the local network over plain `http`, so this one
/// function — and only this one — is allowed to go unencrypted.
pub fn post_json(url: &str, body: &[u8], bearer: Option<&str>) -> Result<String> {
    let mut so_far = |_| {};
    request("POST", url, Some(bearer), Some(body), LIMIT, 120_000, &mut so_far).map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn request(verb: &str, url: &str, bearer: Option<Option<&str>>, body: Option<&[u8]>, limit: usize, timeout_ms: u32, so_far: &mut dyn FnMut(usize)) -> Result<Vec<u8>> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        if wide.is_empty() {
            return Err(E_INVALIDARG.into());
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted,
        // except a chat to the user's own endpoint in models.yml.
        if verb == "GET" && u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
        let path = HSTRING::from_wide(&request_path(&wide[after..]));
        let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, 5000, timeout_ms as i32)?;
        let secure = u.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let verb_w = HSTRING::from(verb);
        let r = Handle::new(WinHttpOpenRequest(c.0, &verb_w, &path, None, None, std::ptr::null(), if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        if body.is_some() || bearer.is_some() {
            // AddRequestHeaders, not the headers of WinHttpSendRequest: that
            // one takes the header length in bytes, the wrapper in characters.
            let mut h = String::from("Content-Type: application/json");
            if let Some(Some(key)) = bearer {
                h.push_str(&format!("\r\nAuthorization: Bearer {key}"));
            }
            WinHttpAddRequestHeaders(r.0, &h.encode_utf16().collect::<Vec<u16>>(), WINHTTP_ADDREQ_FLAG_ADD)?;
        }
        let (ptr, len) = match body {
            Some(b) => (b.as_ptr() as *const c_void, b.len() as u32),
            None => (std::ptr::null(), 0),
        };
        WinHttpSendRequest(r.0, None, Some(ptr), len, len, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        if code != 200 {
            // The server usually says why in the body; show that, not a bare code.
            let mut msg = format!("HTTP {code}");
            let mut out = vec![];
            let mut b = [0u8; 4096];
            loop {
                let mut n = 0;
                if WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n).is_err() || n == 0 {
                    break;
                }
                out.extend_from_slice(&b[..n as usize]);
            }
            if let Some(m) = error_message(&out) {
                if !m.trim().is_empty() {
                    msg = m;
                }
            }
            return Err(Error::new(status(code), msg));
        }
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 || out.len() > limit {
                break;
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    }
}

/// The `message` of an `{"error":{"message":…}}` body, if it has one.
fn error_message(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body).ok()?;
    let rest = text.split("\"message\"").nth(1)?.trim_start().strip_prefix(':')?.trim_start();
    let mut chars = rest.chars();
    if chars.next() != Some('"') {
        return None;
    }
    let mut out = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                _ => out.push('\\'),
            },
            c => out.push(c),
        }
    }
}

/// What follows the host in a URL, as the path of a request: `:port` is dropped, a missing path
/// becomes `/` (also before a query), and the `#fragment` is never sent.
fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        assert!(fetch("http://example.com/a", 10, |_| {}).is_err());
        assert!(fetch("", 10, |_| {}).is_err());
    }
    #[test]
    fn reads_the_message_out_of_an_error_body() {
        assert_eq!(error_message(br#"{"error":{"message":"No available providers for model","type":"invalid_request_error"}}"#).as_deref(), Some("No available providers for model"));
        assert_eq!(error_message(b"HTTP 400"), None);
    }
    #[test]
    fn posts_json_with_bearer_to_a_local_endpoint() {
        // A one-shot stub: read one request, answer with a chat reply.
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 8192];
            // WinHTTP sends the headers and the body apart; read both.
            loop {
                let n = sock.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
                let Some(end) = req.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let head = String::from_utf8_lossy(&req[..end]);
                let Some(len) =
                    head.lines().find_map(|l| if l.to_ascii_lowercase().starts_with("content-length:") { Some(l["content-length:".len()..].trim().parse::<usize>().unwrap()) } else { None })
                else {
                    break;
                };
                if req.len() >= end + 4 + len {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&req).into_owned();
            assert!(req.starts_with("POST /chat/completions HTTP/1.1"), "{req}");
            assert!(req.contains("Content-Type: application/json"), "{req}");
            assert!(req.contains("Authorization: Bearer secret"), "{req}");
            assert!(req.contains("\"model\":\"m1\""), "{req}");
            let body = r#"{"choices":[{"message":{"role":"assistant","content":"hi"}}]}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            sock.write_all(resp.as_bytes()).unwrap();
        });
        let out = post_json(&format!("http://{addr}/chat/completions"), br#"{"model":"m1","messages":[]}"#, Some("secret")).unwrap();
        assert!(out.contains("\"hi\""));
        server.join().unwrap();
    }
}
