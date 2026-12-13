use device_core::{input::contact::Point, registry::DESK};
use device_preview::{
    board::{Key, Turn},
    image::png,
    replay::{Taken, replay},
    script::{Step, parse},
    web::{INPUT_HEADER, Input, Page, Server},
};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::Duration,
};

const ANSWER_LIMIT: Duration = Duration::from_secs(2);

#[test]
fn a_server_that_takes_no_connection_ends_the_wait_at_its_limit() -> io::Result<()> {
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))?;
    let stream = TcpStream::connect(listener.local_addr()?)?;
    let (done, outcome) = mpsc::channel();
    thread::spawn(move || {
        let _sent = done.send(await_answer(&stream, || Ok(())).map_err(|error| error.kind()));
    });
    let waited = outcome
        .recv_timeout(ANSWER_LIMIT * 2)
        .map_err(|_| io::Error::other("the wait outlasted twice its limit"))?;
    assert_eq!(waited, Err(ErrorKind::TimedOut));
    drop(listener);
    Ok(())
}

struct Answer {
    head: String,
    body: Vec<u8>,
    inputs: Vec<Input>,
}

impl Answer {
    fn status(&self) -> &str {
        self.head
            .lines()
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .unwrap_or("")
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn bound() -> io::Result<Server> {
    Server::bind(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Page {
            script: GLUE.into(),
            wasm: WASM.to_vec(),
        },
    )
}

fn ask(
    server: &mut Server,
    method: &str,
    path: &str,
    headers: &[&str],
    body: &str,
) -> io::Result<Answer> {
    let host = format!("Host: {}", server.address());
    ask_as(server, method, path, &host, headers, body)
}

fn ask_as(
    server: &mut Server,
    method: &str,
    path: &str,
    host: &str,
    headers: &[&str],
    body: &str,
) -> io::Result<Answer> {
    let mut stream = TcpStream::connect(server.address())?;
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\n{host}\r\nContent-Length: {}\r\n",
        body.len()
    );
    for header in headers {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes())?;
    let mut inputs = Vec::new();
    await_answer(&stream, || {
        inputs.extend(server.poll()?);
        Ok(())
    })?;
    stream.set_read_timeout(Some(ANSWER_LIMIT))?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let split = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| io::Error::other("the answer has no end of its head"))?;
    let (head, rest) = answer.split_at(split);
    Ok(Answer {
        head: String::from_utf8_lossy(head).into_owned(),
        body: rest.get(4..).unwrap_or_default().to_vec(),
        inputs,
    })
}

fn await_answer(stream: &TcpStream, mut poll: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let started = std::time::Instant::now();
    stream.set_nonblocking(true)?;
    let arrived = loop {
        poll()?;
        match stream.peek(&mut [0_u8; 1]) {
            Ok(_) => break Ok(()),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) => break Err(error),
        }
        if started.elapsed() >= ANSWER_LIMIT {
            break Err(io::Error::new(
                ErrorKind::TimedOut,
                "the server answered nothing within the limit",
            ));
        }
        thread::sleep(Duration::from_millis(1));
    };
    stream.set_nonblocking(false)?;
    arrived
}

fn input_header() -> String {
    format!("{INPUT_HEADER}: 1")
}

#[test]
fn the_page_its_sheet_and_its_script_reach_a_browser() -> io::Result<()> {
    let mut server = bound()?;
    let page = ask(&mut server, "GET", "/", &[], "")?;
    assert_eq!(page.status(), "200");
    assert_eq!(
        page.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    assert!(page.text().contains("<h1>"), "{}", page.text());
    for (path, kind) in [
        ("/page.css", "text/css; charset=utf-8"),
        ("/page.js", "text/javascript; charset=utf-8"),
    ] {
        let asset = ask(&mut server, "GET", path, &[], "")?;
        assert_eq!(asset.status(), "200", "{path}");
        assert_eq!(asset.header("Content-Type"), Some(kind), "{path}");
        assert!(page.text().contains(path), "the page links {path}");
    }
    assert_eq!(
        ask(&mut server, "GET", "/missing", &[], "")?.status(),
        "404"
    );
    assert_eq!(ask(&mut server, "DELETE", "/", &[], "")?.status(), "405");
    Ok(())
}

#[test]
fn the_input_lines_of_the_page_reach_the_loop_in_order() -> io::Result<()> {
    let mut server = bound()?;
    let answer = ask(
        &mut server,
        "POST",
        "/input",
        &[&input_header()],
        "turn cw\nwheel -1.5\ntouch 10 20\nlift\npress boot\n",
    )?;
    assert_eq!(answer.status(), "204");
    assert_eq!(
        answer.inputs,
        [
            Input::Step(Step::Turn {
                turn: Turn::Clockwise,
                detents: 1
            }),
            Input::Wheel(-1.5),
            Input::Step(Step::Touch(Point { x: 10, y: 20 })),
            Input::Step(Step::Lift),
            Input::Step(Step::Press(Key::Boot)),
        ]
    );
    Ok(())
}

#[test]
fn an_input_from_another_page_or_host_or_with_a_faulty_line_reaches_nothing() -> io::Result<()> {
    let mut server = bound()?;
    let unmarked = ask(&mut server, "POST", "/input", &[], "turn cw")?;
    assert_eq!(unmarked.status(), "403");
    assert_eq!(unmarked.inputs, []);
    let foreign = ask_as(
        &mut server,
        "POST",
        "/input",
        "Host: knob.example:8466",
        &[&input_header()],
        "turn cw",
    )?;
    assert_eq!(foreign.status(), "403");
    assert_eq!(foreign.inputs, []);
    for faulty in ["turn cw\nspin cw", "wait 100", "wheel nan", "wheel"] {
        let refused = ask(&mut server, "POST", "/input", &[&input_header()], faulty)?;
        assert_eq!(refused.status(), "400", "{faulty}");
        assert_eq!(
            refused.inputs,
            [],
            "a faulty line drops the whole request: {faulty}"
        );
        assert!(
            !refused.text().is_empty(),
            "the answer names the fault of {faulty}"
        );
    }
    Ok(())
}

#[test]
fn the_state_names_each_output_line_and_the_frame_serves_as_an_image() -> io::Result<()> {
    let mut server = bound()?;
    let empty = ask(&mut server, "GET", "/state?from=0", &[], "")?;
    assert_eq!(empty.status(), "200");
    assert_eq!(empty.header("Content-Type"), Some("application/json"));
    assert_eq!(empty.text(), r#"{"frame":0,"next":0,"lines":[]}"#);
    assert_eq!(
        ask(&mut server, "GET", "/frame.png", &[], "")?.status(),
        "404"
    );

    let recording = replay(
        &DESK,
        &parse("link up\nwait 600\n").map_err(io::Error::other)?,
    )?;
    let frame = recording.frame().map_err(io::Error::other)?.to_vec();
    server
        .publish(Taken {
            lines: ["600 frame a1", "610 report \"b\"\\c"]
                .map(str::to_owned)
                .to_vec(),
            frame: Some(frame.clone()),
        })
        .map_err(io::Error::other)?;
    assert_eq!(
        ask(&mut server, "GET", "/state?from=0", &[], "")?.text(),
        r#"{"frame":1,"next":2,"lines":["600 frame a1","610 report \"b\"\\c"]}"#
    );
    assert_eq!(
        ask(&mut server, "GET", "/state?from=1", &[], "")?.text(),
        r#"{"frame":1,"next":2,"lines":["610 report \"b\"\\c"]}"#
    );
    let image = ask(&mut server, "GET", "/frame.png?frame=1", &[], "")?;
    assert_eq!(image.status(), "200");
    assert_eq!(image.header("Content-Type"), Some("image/png"));
    assert_eq!(image.body, png(&frame).map_err(io::Error::other)?);
    Ok(())
}

const WASM: &[u8] = b"\0asm\x01\0\0\0\0\x02\0\xff";
const GLUE: &str = "generated module";

#[test]
fn the_page_loads_generated_bindings_and_binary_webassembly() -> io::Result<()> {
    let mut server = bound()?;
    let module = ask(&mut server, "GET", "/page_bg.wasm", &[], "")?;
    assert_eq!(module.status(), "200");
    assert_eq!(module.header("Content-Type"), Some("application/wasm"));
    assert_eq!(module.body, WASM);
    assert_eq!(ask(&mut server, "GET", "/page.js", &[], "")?.text(), GLUE);
    assert!(
        ask(&mut server, "GET", "/", &[], "")?
            .text()
            .contains(r#"<script type="module" src="/page.js"></script>"#)
    );
    assert_eq!(
        ask(&mut server, "POST", "/page_bg.wasm", &[], "")?.status(),
        "405"
    );
    assert_eq!(
        ask_as(
            &mut server,
            "GET",
            "/page_bg.wasm",
            "Host: elsewhere",
            &[],
            ""
        )?
        .status(),
        "403"
    );
    Ok(())
}
