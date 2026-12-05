//! The only transport from the native editor to the optional text adapter.
//! Never forward browser headers, document bytes, or dynamic destinations.
use std::{
    env,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    time::{Duration, Instant},
};

pub(crate) const REWRITE_MAX_BODY: usize = 112 * 1024;
pub(crate) const PROOFREAD_MAX_BODY: usize = 256 * 1024;
const TOKEN_ENV: &str = "ROCX_EDITOR_SERVICES_TOKEN";
const URL_ENV: &str = "ROCX_EDITOR_SERVICES_URL";
const MAX_HEADERS: usize = 8 * 1024;
const MAX_RESPONSE: usize = 2 * 1024 * 1024 + 8 * 1024;

pub(crate) struct EditorServices {
    address: SocketAddrV4,
    token: String,
}

pub(crate) enum Action {
    RewriteStatus,
    Rewrite,
    Proofread,
}

impl Action {
    fn request(&self) -> (&'static str, &'static str, Duration, usize) {
        let (method, path, seconds, max) = match self {
            Self::RewriteStatus => ("GET", "/api/rewrite/status", 2, 0),
            Self::Rewrite => ("POST", "/api/rewrite", 17, REWRITE_MAX_BODY),
            Self::Proofread => ("POST", "/api/language/check", 27, PROOFREAD_MAX_BODY),
        };
        (method, path, Duration::from_secs(seconds), max)
    }
}

impl EditorServices {
    pub(crate) fn from_env() -> io::Result<Option<Self>> {
        let read = |name| match env::var(name) {
            Ok(value) => Ok(value),
            Err(env::VarError::NotPresent) => Ok(String::new()),
            Err(env::VarError::NotUnicode(_)) => Err(invalid_config()),
        };
        Self::configured(&read(URL_ENV)?, read(TOKEN_ENV)?)
    }

    fn configured(url: &str, token: String) -> io::Result<Option<Self>> {
        if url.is_empty() && token.is_empty() {
            return Ok(None);
        }
        let port = url
            .strip_prefix("http://127.0.0.1:")
            .filter(|port| port.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|port| port.parse::<u16>().ok())
            .filter(|&port| port != 0)
            .ok_or_else(invalid_config)?;
        if !(32..=128).contains(&token.len()) || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(invalid_config());
        }
        Ok(Some(Self {
            address: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
            token,
        }))
    }

    pub(crate) fn call(&self, action: Action, body: &[u8]) -> io::Result<(u16, serde_json::Value)> {
        let (method, path, time_limit, max) = action.request();
        if body.len() > max {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Editor services request exceeds the size limit.",
            ));
        }
        let deadline = Instant::now() + time_limit;
        let mut stream = TcpStream::connect_timeout(&self.address.into(), Duration::from_secs(1))?;
        let headers = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\n\
             Connection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            self.address,
            self.token,
            body.len(),
        );
        for mut data in [headers.as_bytes(), body] {
            while !data.is_empty() {
                stream.set_write_timeout(Some(remaining(deadline)?))?;
                let count = stream.write(data)?;
                if count == 0 {
                    return Err(invalid_response());
                }
                data = &data[count..];
            }
        }
        read_response(&mut stream, deadline)
    }
}

fn invalid_config() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Set ROCX_EDITOR_SERVICES_URL to http://127.0.0.1:PORT and ROCX_EDITOR_SERVICES_TOKEN to a private printable token.",
    )
}

fn invalid_response() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid editor services response.",
    )
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(io::ErrorKind::TimedOut.into())
    } else {
        Ok(left)
    }
}

fn read_response(
    stream: &mut TcpStream,
    deadline: Instant,
) -> io::Result<(u16, serde_json::Value)> {
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        stream.set_read_timeout(Some(remaining(deadline)?))?;
        let count = stream.read(&mut buffer)?;
        if count == 0 {
            return Err(invalid_response());
        }
        data.extend_from_slice(&buffer[..count]);
        if data.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
            break;
        }
        if data.len() >= MAX_HEADERS {
            return Err(invalid_response());
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut response = httparse::Response::new(&mut headers);
    let httparse::Status::Complete(start) =
        response.parse(&data).map_err(|_| invalid_response())?
    else {
        return Err(invalid_response());
    };
    if start > MAX_HEADERS {
        return Err(invalid_response());
    }
    let status = response.code.ok_or_else(invalid_response)?;
    // Only the bridge's public statuses can cross the boundary; never relay
    // redirects or any adapter headers to a browser.
    if !matches!(status, 200 | 400 | 411 | 413 | 415 | 502 | 503 | 504) {
        return Err(invalid_response());
    }
    if response
        .headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case("transfer-encoding"))
    {
        return Err(invalid_response());
    }
    let mut lengths = response
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("content-length"));
    let size = lengths
        .next()
        .and_then(|header| std::str::from_utf8(header.value).ok())
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|&n| n <= MAX_RESPONSE && lengths.next().is_none())
        .ok_or_else(invalid_response)?;
    let end = start + size;
    if data.len() > end {
        return Err(invalid_response());
    }
    while data.len() < end {
        stream.set_read_timeout(Some(remaining(deadline)?))?;
        let max = buffer.len().min(end - data.len());
        let count = stream.read(&mut buffer[..max])?;
        if count == 0 {
            return Err(invalid_response());
        }
        data.extend_from_slice(&buffer[..count]);
    }
    let value = serde_json::from_slice(&data[start..end]).map_err(|_| invalid_response())?;
    Ok((status, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    const TOKEN: &str = "01234567890123456789012345678900";

    #[test]
    fn only_a_literal_loopback_authority_is_accepted() {
        assert!(
            EditorServices::configured("", String::new())
                .unwrap()
                .is_none()
        );
        for url in [
            "http://localhost:1",
            "https://127.0.0.1:1",
            "http://127.0.0.1:0",
            "http://127.0.0.1:+1",
            "http://127.0.0.1:1/",
            "http://127.0.0.1:1@other.local",
        ] {
            assert!(EditorServices::configured(url, TOKEN.into()).is_err());
        }
        assert!(EditorServices::configured("http://127.0.0.1:1", "invalid".into()).is_err());
    }

    #[test]
    fn forwards_one_fixed_route_and_never_follows_redirects() {
        for (status, expected) in [("200 OK", true), ("307 Temporary Redirect", false)] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let endpoint = EditorServices::configured(
                &format!("http://{}", listener.local_addr().unwrap()),
                TOKEN.into(),
            )
            .unwrap()
            .unwrap();
            let requester = thread::spawn(move || {
                endpoint.call(
                    Action::Rewrite,
                    br#"{"text":"some text","instruction":"edit"}"#,
                )
            });
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = BufReader::new(&mut stream);
            let mut request = String::new();
            loop {
                let previous = request.len();
                req.read_line(&mut request).unwrap();
                if &request[previous..] == "\r\n" {
                    break;
                }
            }
            assert!(request.starts_with("POST /api/rewrite HTTP/1.1\r\n"));
            assert!(request.contains(&format!("\r\nAuthorization: Bearer {TOKEN}\r\n")));
            assert!(!request.contains("some text"));
            let mut body = [0; 41];
            req.read_exact(&mut body).unwrap();
            assert_eq!(&body, br#"{"text":"some text","instruction":"edit"}"#);
            write!(
                stream,
                "HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 2\r\n\r\n{{}}"
            )
            .unwrap();
            assert_eq!(requester.join().unwrap().is_ok(), expected);
        }
    }
}
