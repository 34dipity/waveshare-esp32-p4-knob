#![cfg(unix)]

use device_core::registry::DESK;
use device_preview::{bench, board::Bench, socket::SerialSocket};
use std::{
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{self, Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(10);

fn socket_path(name: &str) -> PathBuf {
    env::temp_dir().join(format!("knobctl-{}-{name}.sock", process::id()))
}

fn time_program(path: &Path) -> io::Result<Child> {
    Command::new(env!("CARGO_BIN_EXE_knobctl"))
        .arg("--simulator")
        .arg(path)
        .arg("time")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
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

#[test]
fn knobctl_time_sends_the_clock_of_the_mac_and_the_device_keeps_it() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(700_000)?;
    let before = rig.calendar.registers();
    let path = socket_path("time");
    let mut socket = SerialSocket::bind(&path)?;
    let mut child = time_program(&path)?;
    let status = pass_until_exit(&mut socket, &mut bench, &mut child)?;
    let mut printed = String::new();
    if let Some(mut output) = child.stdout.take() {
        output.read_to_string(&mut printed)?;
    }
    let mut complaint = String::new();
    if let Some(mut errors) = child.stderr.take() {
        errors.read_to_string(&mut complaint)?;
    }
    assert_eq!(
        status.map(|status| status.success()),
        Some(true),
        "the program ends without a fault: {complaint}"
    );
    assert!(
        printed.starts_with("the device keeps "),
        "the program names the time that it sent: {printed}"
    );
    bench.advance_us(200_000)?;
    assert_ne!(
        rig.calendar.registers(),
        before,
        "the clock chip took the time"
    );
    fs::remove_file(&path)?;
    Ok(())
}
