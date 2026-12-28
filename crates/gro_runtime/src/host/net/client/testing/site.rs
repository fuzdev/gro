//! A server on loopback with the routes of `tests/net_fetch_cases.js`, by `http:`
//! or `https:`.

use std::io::{self, BufRead as _, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rustls::ServerConfig;
use serde_json::{Value, json};

use super::super::super::coding::ACCEPTED;
use super::tls_server::{Serving, TlsSocket, accept, close_notify, reset_on_close};

/// What a client sends of its own, which the cases leave out, as they do the
/// codings it accepts where the program names none.
const UNRECORDED: [&str; 4] = ["connection", "content-length", "host", "transfer-encoding"];

/// The server, whose threads go on to the test's end.
#[derive(Debug)]
pub struct Site {
    /// Its `host:port`.
    pub host: String,
    /// Its scheme and the same.
    pub origin: String,
}

/// A connection, whose drop ends it as the server's own end does.
enum Socket {
    Plain(TcpStream),
    Tls {
        socket: Box<TlsSocket>,
        is_reset: bool,
    },
}

impl Socket {
    /// Has its close be a reset, as a plain one's is by what a request leaves
    /// unread, which TLS may have read.
    fn reset(&mut self) {
        if let Self::Tls { socket, is_reset } = self {
            reset_on_close(&socket.sock);
            *is_reset = true;
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        if let Self::Tls {
            socket,
            is_reset: false,
        } = self
        {
            close_notify(socket);
        }
    }
}

impl Read for Socket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.read(buffer),
            Self::Tls { socket, .. } => socket.read(buffer),
        }
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.write(bytes),
            Self::Tls { socket, .. } => socket.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(socket) => socket.flush(),
            Self::Tls { socket, .. } => socket.flush(),
        }
    }
}

#[derive(Debug, Default)]
struct State {
    seen: Vec<Value>,
    left: usize,
}

impl Site {
    /// Starts one by `http:` on a port of its own.
    ///
    /// # Errors
    ///
    /// Returns why it couldn't listen.
    pub fn start() -> io::Result<Self> {
        Self::listen(None)
    }

    /// Starts one by `https:`, made of `serving`.
    ///
    /// # Errors
    ///
    /// Returns why it couldn't listen.
    pub fn start_tls(serving: Serving) -> io::Result<Self> {
        Self::listen(Some(serving.config()))
    }

    fn listen(tls: Option<Arc<ServerConfig>>) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let host = listener.local_addr()?.to_string();
        let scheme = if tls.is_some() { "https" } else { "http" };
        let origin = format!("{scheme}://{host}");
        let state = Arc::default();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = Arc::clone(&state);
                let tls = tls.clone();
                std::thread::spawn(move || {
                    let socket = match tls {
                        None => Socket::Plain(stream),
                        Some(config) => Socket::Tls {
                            socket: Box::new(accept(&config, stream)),
                            is_reset: false,
                        },
                    };
                    // a client may leave at any moment
                    answer(socket, &state).ok();
                });
            }
        });
        Ok(Self { host, origin })
    }
}

/// A request's head, and its body still to be read.
struct Asked {
    method: String,
    path: String,
    fields: Vec<(String, String)>,
    reader: BufReader<Socket>,
}

impl Asked {
    fn read(socket: Socket) -> io::Result<Self> {
        let mut reader = BufReader::new(socket);
        let line = line(&mut reader)?;
        let mut words = line.split(' ').map(str::to_owned);
        let (method, path) = (words.next(), words.next());
        let mut fields = Vec::new();
        loop {
            let line = self::line(&mut reader)?;
            let Some((name, value)) = line.split_once(':') else {
                break;
            };
            fields.push((name.to_ascii_lowercase(), value.trim().to_owned()));
        }
        fields.sort_by(|(a, _), (b, _)| a.cmp(b));
        Ok(Self {
            method: method.unwrap_or_default(),
            path: path.unwrap_or_default(),
            fields,
            reader,
        })
    }

    fn say(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.reader.get_mut().write_all(bytes)
    }

    fn field(&self, name: &str) -> Option<&str> {
        let field = self.fields.iter().find(|(held, _)| held == name);
        field.map(|(_, value)| value.as_str())
    }

    fn body(&mut self) -> io::Result<Vec<u8>> {
        let mut body = Vec::new();
        if self.field("transfer-encoding").is_none() {
            let length = self.field("content-length").and_then(|n| n.parse().ok());
            body.resize(length.unwrap_or(0), 0);
            self.reader.read_exact(&mut body)?;
            return Ok(body);
        }
        loop {
            let size = line(&mut self.reader)?;
            let size = usize::from_str_radix(&size, 16).map_err(io::Error::other)?;
            let from = body.len();
            body.resize(from + size, 0);
            self.reader.read_exact(&mut body[from..])?;
            line(&mut self.reader)?;
            if size == 0 {
                return Ok(body);
            }
        }
    }

    fn recorded(&self, body: &[u8]) -> Value {
        // a name sent twice shows as Node's server has it, joined
        let mut headers = std::collections::BTreeMap::<&str, String>::new();
        for (name, value) in &self.fields {
            let is_default = name == "accept-encoding" && value == ACCEPTED;
            if is_default || UNRECORDED.contains(&name.as_str()) {
                continue;
            }
            headers
                .entry(name)
                .and_modify(|held| *held = format!("{held}, {value}"))
                .or_insert_with(|| value.clone());
        }
        json!({
            "method": self.method,
            "path": self.path,
            "host": self.field("host"),
            "headers": headers,
            "framing": self.field("transfer-encoding").or_else(|| self.field("content-length")),
            "body": String::from_utf8_lossy(body),
        })
    }
}

/// A line less its end, each byte a character.
fn line(reader: &mut BufReader<Socket>) -> io::Result<String> {
    let mut line = Vec::new();
    reader.read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let line: String = line.into_iter().map(char::from).collect();
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

/// `text` with its percent-encoded bytes decoded.
fn decoded(text: &str) -> Vec<u8> {
    let mut parts = text.split('%');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let (code, rest) = part.split_at(2);
        bytes.extend(u8::from_str_radix(code, 16));
        bytes.extend_from_slice(rest.as_bytes());
    }
    bytes
}

fn answer(socket: Socket, state: &Mutex<State>) -> io::Result<()> {
    let mut asked = Asked::read(socket)?;
    let state = || state.lock().unwrap_or_else(PoisonError::into_inner);
    let (path, query) = match asked.path.split_once('?') {
        Some((path, query)) => (path.to_owned(), Some(query.to_owned())),
        None => (asked.path.clone(), None),
    };
    let mut parts = path.split('/').skip(1);
    let mut next = || parts.next().unwrap_or_default();
    let (route, value, count) = (next(), next(), next());
    if matches!(route, "early" | "early_unread" | "stall") {
        let record = asked.recorded(b"");
        state().seen.push(record);
        if route == "early" {
            asked.say(b"HTTP/1.1 200 OK\r\n\r\nearly")?;
            asked.body()?;
        } else if route == "early_unread" {
            asked.say(b"HTTP/1.1 200 OK\r\n\r\nearly")?;
            // open and unread to the test's end, so no request past what the
            // kernel's buffers have room for is ever sent whole
            loop {
                std::thread::park();
            }
        } else {
            // whatever else is sent, until it leaves
            io::copy(&mut asked.reader, &mut io::sink()).ok();
            state().left += 1;
        }
        return Ok(());
    }
    if matches!(route, "reset" | "half_reset") {
        if route == "half_reset" {
            asked.say(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc")?;
        }
        // far past what the client takes to read what came. What's unread then
        // makes the close a reset
        std::thread::sleep(Duration::from_millis(200));
        asked.reader.get_mut().reset();
        return Ok(());
    }
    let body = asked.body()?;
    if !matches!(route, "seen" | "left") {
        let record = asked.recorded(&body);
        state().seen.push(record);
    }
    let whole = |body: &str| {
        let length = body.len();
        let body = if asked.method == "HEAD" { "" } else { body };
        format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n{body}").into_bytes()
    };
    let said: Vec<u8> = match route {
        "seen" => {
            let seen = std::mem::take(&mut state().seen);
            whole(&Value::from(seen).to_string())
        }
        "left" => {
            let left = state().left;
            whole(&left.to_string())
        }
        "to" => {
            // a relative `Location` leads here too
            let status = value.parse().unwrap_or(200_u16);
            let mut said = format!("HTTP/1.1 {status} \r\nContent-Length: 0\r\n").into_bytes();
            if let Some(query) = query {
                said.extend_from_slice(b"Location: ");
                said.extend(decoded(&query));
                said.extend_from_slice(b"\r\n");
            }
            said.extend_from_slice(b"\r\n");
            said
        }
        "policy" => {
            let mut said = b"HTTP/1.1 302 \r\nContent-Length: 0\r\n".to_vec();
            for policy in decoded(value).split(|byte| *byte == b'|') {
                said.extend_from_slice(b"Referrer-Policy: ");
                said.extend_from_slice(policy);
                said.extend_from_slice(b"\r\n");
            }
            said.extend_from_slice(b"Location: ");
            said.extend(decoded(&query.unwrap_or_default()));
            said.extend_from_slice(b"\r\n\r\n");
            said
        }
        "twice" => {
            let location = decoded(&query.unwrap_or_default());
            let field = [b"Location: ", &*location, b"\r\n"].concat();
            let head = b"HTTP/1.1 302 \r\nContent-Length: 0\r\n".as_slice();
            [head, &field, &field, b"\r\n"].concat()
        }
        "coded" => {
            let mut body = decoded(&query.unwrap_or_default());
            let mut said =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n", body.len()).into_bytes();
            for coding in decoded(value).split(|byte| *byte == b'|') {
                said.extend_from_slice(b"Content-Encoding: ");
                said.extend_from_slice(coding);
                said.extend_from_slice(b"\r\n");
            }
            said.extend_from_slice(b"\r\n");
            if asked.method != "HEAD" {
                body.truncate(body.len() - count.parse().unwrap_or(0));
                said.extend(body);
            }
            said
        }
        "bodiless" => format!(
            "HTTP/1.1 {value} \r\nContent-Encoding: gzip, gzip, gzip, gzip, gzip, gzip\r\n\r\n"
        )
        .into_bytes(),
        "count" => value.parse().unwrap_or(0_u32).checked_sub(1).map_or_else(
            || whole("counted"),
            |next| format!("HTTP/1.1 302 \r\nLocation: /count/{next}\r\n\r\n").into_bytes(),
        ),
        "status" => {
            let has_body = !matches!(value, "204" | "205" | "304");
            let body = if has_body { "ok" } else { "" };
            format!("HTTP/1.1 {value} Said\r\n\r\n{body}").into_bytes()
        }
        "headers" => b"HTTP/1.1 200 OK\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nX-Many: 1\r\n\
                       x-many: 2\r\nX-Latin: \xe9\r\n\r\n"
            .to_vec(),
        "drop" => Vec::new(),
        "short" => b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc".to_vec(),
        "open" => b"HTTP/1.1 200 OK\r\n\r\nabc".to_vec(),
        "half" => {
            asked.say(b"HTTP/1.1 200 OK\r\n\r\nabc")?;
            io::copy(&mut asked.reader, &mut io::sink()).ok();
            state().left += 1;
            return Ok(());
        }
        _ => whole("ok"),
    };
    asked.say(&said)
}
