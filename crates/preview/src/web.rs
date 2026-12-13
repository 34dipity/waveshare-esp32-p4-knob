use crate::{
    image::{ImageFault, png},
    replay::Taken,
    script::{self, Step},
};
use std::{
    collections::VecDeque,
    fmt,
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    time::Duration,
};

pub const INPUT_HEADER: &str = "X-Knob-Input";
pub const KEPT_LINES: usize = 1000;
const REQUEST_LIMIT: usize = 64 * 1024;
const READ_LIMIT: Duration = Duration::from_millis(500);

const PAGE: &str = include_str!("../web/index.html");
const SHEET: &str = include_str!("../web/page.css");

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Wheel(f32),
    Step(Step),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputFault {
    pub line: String,
    pub reason: &'static str,
}

impl fmt::Display for InputFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.line, self.reason)
    }
}

pub fn inputs(text: &str) -> Result<Vec<Input>, InputFault> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let fault = |reason| InputFault {
                line: line.to_owned(),
                reason,
            };
            if let Some(rest) = line.strip_prefix("wheel") {
                return rest
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|movement| movement.is_finite())
                    .map(Input::Wheel)
                    .ok_or_else(|| fault("a wheel line takes a finite movement"));
            }
            match script::parse(line)
                .map_err(|_| fault("no step of an event script"))?
                .as_slice()
            {
                [Step::Wait { .. }] => Err(fault("the page takes no wait")),
                [step] => Ok(Input::Step(step.clone())),
                _ => Err(fault("one line holds one step")),
            }
        })
        .collect()
}

pub struct Page {
    pub script: String,
    pub wasm: Vec<u8>,
}

pub struct Server {
    page: Page,
    listener: TcpListener,
    address: SocketAddr,
    frame: Option<(u64, Vec<u8>)>,
    lines: VecDeque<String>,
    first_line: u64,
}

impl Server {
    pub fn bind(address: SocketAddr, page: Page) -> io::Result<Self> {
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        Ok(Self {
            page,
            listener,
            address,
            frame: None,
            lines: VecDeque::new(),
            first_line: 0,
        })
    }

    #[must_use]
    pub const fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn publish(&mut self, taken: Taken) -> Result<(), ImageFault> {
        self.lines.extend(taken.lines);
        while self.lines.len() > KEPT_LINES {
            self.lines.pop_front();
            self.first_line += 1;
        }
        if let Some(frame) = taken.frame {
            let number = self.frame.as_ref().map_or(1, |(number, _)| number + 1);
            self.frame = Some((number, png(&frame)?));
        }
        Ok(())
    }

    pub fn poll(&mut self) -> io::Result<Vec<Input>> {
        let mut taken = Vec::new();
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let _answered = self.answer(stream, &mut taken);
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(taken),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }

    fn answer(&self, mut stream: TcpStream, taken: &mut Vec<Input>) -> io::Result<()> {
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(READ_LIMIT))?;
        let reply = match read_request(&mut stream)? {
            Some(request) => self.route(&request, taken),
            None => Reply::text(400, "Bad Request", "the request is incomplete or too long"),
        };
        reply.send(&mut stream)
    }

    fn route(&self, request: &Request, taken: &mut Vec<Input>) -> Reply {
        if !self.hosts(request.header("host")) {
            return Reply::text(403, "Forbidden", "the request names another host");
        }
        let (path, query) = request
            .target
            .split_once('?')
            .unwrap_or((&request.target, ""));
        match (request.method.as_str(), path) {
            ("GET", "/") => Reply::asset("text/html; charset=utf-8", PAGE),
            ("GET", "/page.css") => Reply::asset("text/css; charset=utf-8", SHEET),
            ("GET", "/page.js") => {
                Reply::asset("text/javascript; charset=utf-8", &self.page.script)
            }
            ("GET", "/page_bg.wasm") => Reply {
                status: (200, "OK"),
                kind: "application/wasm",
                body: self.page.wasm.clone(),
            },
            ("GET", "/state") => Reply {
                status: (200, "OK"),
                kind: "application/json",
                body: self.state(query).into_bytes(),
            },
            ("GET", "/frame.png") => match &self.frame {
                Some((_, image)) => Reply {
                    status: (200, "OK"),
                    kind: "image/png",
                    body: image.clone(),
                },
                None => Reply::text(404, "Not Found", "no frame yet"),
            },
            ("POST", "/input") => {
                if request.header(&INPUT_HEADER.to_ascii_lowercase()).is_none() {
                    return Reply::text(403, "Forbidden", "an input needs its header");
                }
                match inputs(&String::from_utf8_lossy(&request.body)) {
                    Ok(inputs) => {
                        taken.extend(inputs);
                        Reply {
                            status: (204, "No Content"),
                            kind: "text/plain; charset=utf-8",
                            body: Vec::new(),
                        }
                    }
                    Err(fault) => Reply::text(400, "Bad Request", &fault.to_string()),
                }
            }
            (
                _,
                "/" | "/page.css" | "/page.js" | "/page_bg.wasm" | "/state" | "/frame.png"
                | "/input",
            ) => Reply::text(405, "Method Not Allowed", "the path takes another method"),
            _ => Reply::text(404, "Not Found", "no such path"),
        }
    }

    fn hosts(&self, host: Option<&str>) -> bool {
        let port = self.address.port();
        host.is_some_and(|host| {
            host == self.address.to_string() || host == format!("localhost:{port}")
        })
    }

    fn state(&self, query: &str) -> String {
        let from = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("from="))
            .and_then(|text| text.parse::<u64>().ok())
            .unwrap_or(0);
        let next = self.first_line + self.lines.len() as u64;
        let skip = usize::try_from(from.saturating_sub(self.first_line)).unwrap_or(usize::MAX);
        let lines: Vec<String> = self
            .lines
            .iter()
            .skip(skip)
            .map(|line| quoted(line))
            .collect();
        let frame = self.frame.as_ref().map_or(0, |(number, _)| *number);
        format!(
            "{{\"frame\":{frame},\"next\":{next},\"lines\":[{}]}}",
            lines.join(",")
        )
    }
}

fn quoted(text: &str) -> String {
    let mut quoted = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            control if control.is_control() => {
                quoted.push_str(&format!("\\u{:04x}", u32::from(control)));
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

struct Request {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

fn read_request(stream: &mut TcpStream) -> io::Result<Option<Request>> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];
    let head_end = loop {
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break end;
        }
        if bytes.len() > REQUEST_LIMIT {
            return Ok(None);
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(None),
            Ok(count) => bytes.extend_from_slice(chunk.get(..count).unwrap_or_default()),
            Err(error)
                if error.kind() == ErrorKind::WouldBlock || error.kind() == ErrorKind::TimedOut =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }
    };
    let head = String::from_utf8_lossy(bytes.get(..head_end).unwrap_or_default()).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (Some(method), Some(target)) = (first.next(), first.next()) else {
        return Ok(None);
    };
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let length = headers
        .iter()
        .find(|(key, _)| key == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    if length > REQUEST_LIMIT {
        return Ok(None);
    }
    let mut body = bytes.get(head_end + 4..).unwrap_or_default().to_vec();
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(None),
            Ok(count) => body.extend_from_slice(chunk.get(..count).unwrap_or_default()),
            Err(error)
                if error.kind() == ErrorKind::WouldBlock || error.kind() == ErrorKind::TimedOut =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }
    }
    body.truncate(length);
    Ok(Some(Request {
        method: method.to_owned(),
        target: target.to_owned(),
        headers,
        body,
    }))
}

struct Reply {
    status: (u16, &'static str),
    kind: &'static str,
    body: Vec<u8>,
}

impl Reply {
    fn text(code: u16, reason: &'static str, text: &str) -> Self {
        Self {
            status: (code, reason),
            kind: "text/plain; charset=utf-8",
            body: text.as_bytes().to_vec(),
        }
    }

    fn asset(kind: &'static str, text: &str) -> Self {
        Self {
            status: (200, "OK"),
            kind,
            body: text.as_bytes().to_vec(),
        }
    }

    fn send(&self, stream: &mut TcpStream) -> io::Result<()> {
        let (code, reason) = self.status;
        let head = format!(
            "HTTP/1.1 {code} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
            self.kind,
            self.body.len()
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(&self.body)?;
        stream.flush()
    }
}
