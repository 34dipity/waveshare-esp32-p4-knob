#![cfg(unix)]

use device_core::{input::contact::Point, registry::DESK};
use device_preview::{
    bench,
    board::{Bench, Key, Turn, payload},
    socket::SerialSocket,
};
use host_link::message::Message;
use std::{
    env, fs,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    process::{self, Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(10);

fn socket_path(name: &str) -> PathBuf {
    env::temp_dir().join(format!("knobctl-{}-{name}.sock", process::id()))
}

fn dial_program(path: &Path) -> io::Result<Child> {
    Command::new(env!("CARGO_BIN_EXE_knobctl"))
        .arg("--simulator")
        .arg(path)
        .args(["dial", "--label", "Lamp", "--value", "30"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

fn lines_of(child: &mut Child) -> io::Result<Receiver<String>> {
    let output = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("the output is piped"))?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    Ok(receiver)
}

fn pass_until(
    socket: &mut SerialSocket,
    bench: &mut Bench<'_>,
    mut done: impl FnMut(&Bench<'_>) -> bool,
) -> io::Result<bool> {
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        socket.pass(bench)?;
        if done(bench) {
            return Ok(true);
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(false)
}

fn pass_until_exit(
    socket: &mut SerialSocket,
    bench: &mut Bench<'_>,
    child: &mut Child,
) -> io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        socket.pass(bench)?;
        if let Some(status) = child.try_wait()? {
            socket.pass(bench)?;
            return Ok(Some(status));
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(None)
}

fn knob_turns_the_layer(bench: &mut Bench<'_>) -> io::Result<bool> {
    let sent = bench.sent.len();
    bench.detent(Turn::Clockwise)?;
    Ok(bench.sent.len() > sent)
}

#[test]
fn knobctl_dial_prints_each_turn_and_tap_and_ends_when_the_device_closes_the_dial() -> io::Result<()>
{
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(700_000)?;
    let path = socket_path("lines");
    let mut socket = SerialSocket::bind(&path)?;
    let mut child = dial_program(&path)?;
    let lines = lines_of(&mut child)?;
    let shown = payload(&Message::Shown);
    let shows = pass_until(&mut socket, &mut bench, |bench| {
        bench.host_heard().contains(&shown)
    })?;
    assert!(shows, "the device shows the dial of the program");
    bench.detent(Turn::Clockwise)?;
    bench.rest(Point { x: 233, y: 233 }, 60_000)?;
    bench.lift()?;
    let mut heard = Vec::new();
    pass_until(&mut socket, &mut bench, |_| {
        heard.extend(lines.try_iter());
        heard.len() >= 2
    })?;
    assert_eq!(heard, ["turn +1 31", "tap 31"]);
    bench.press(Key::Power)?;
    let status = pass_until_exit(&mut socket, &mut bench, &mut child)?;
    assert_eq!(
        status.map(|status| status.success()),
        Some(true),
        "the program ends without a fault once the device closed the dial"
    );
    fs::remove_file(&path)?;
    Ok(())
}

#[test]
fn a_reader_that_stops_reading_ends_knobctl_dial_and_the_dial_closes() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(700_000)?;
    let path = socket_path("reader");
    let mut socket = SerialSocket::bind(&path)?;
    let mut child = dial_program(&path)?;
    drop(child.stdout.take());
    let shown = payload(&Message::Shown);
    let shows = pass_until(&mut socket, &mut bench, |bench| {
        bench.host_heard().contains(&shown)
    })?;
    assert!(shows, "the device shows the dial of the program");
    bench.detent(Turn::Clockwise)?;
    let status = pass_until_exit(&mut socket, &mut bench, &mut child)?;
    assert_eq!(
        status.map(|status| status.success()),
        Some(true),
        "a closed output ends the program without a fault"
    );
    assert!(knob_turns_the_layer(&mut bench)?, "the dial closed");
    fs::remove_file(&path)?;
    Ok(())
}

#[test]
fn a_killed_knobctl_dial_leaves_the_channel_and_its_departure_closes_the_dial() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(700_000)?;
    let path = socket_path("killed");
    let mut socket = SerialSocket::bind(&path)?;
    let mut child = dial_program(&path)?;
    let shown = payload(&Message::Shown);
    let shows = pass_until(&mut socket, &mut bench, |bench| {
        bench.host_heard().contains(&shown)
    })?;
    assert!(shows, "the device shows the dial of the program");
    assert!(
        !knob_turns_the_layer(&mut bench)?,
        "the dial takes the knob"
    );
    child.kill()?;
    let status = pass_until_exit(&mut socket, &mut bench, &mut child)?;
    assert!(status.is_some(), "the killed program ends");
    assert!(
        knob_turns_the_layer(&mut bench)?,
        "the departure of the program closed the dial"
    );
    fs::remove_file(&path)?;
    Ok(())
}
