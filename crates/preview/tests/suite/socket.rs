use device_core::registry::DESK;
use device_preview::{
    bench,
    board::{payload, payloads},
    socket::SerialSocket,
};
use host_link::{
    FRAME_CAPACITY, frame,
    message::{Message, Slot},
};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    process,
    time::Duration,
};

fn framed(message: &Message<'_>) -> Vec<u8> {
    let mut out = vec![0; FRAME_CAPACITY];
    let length = frame::encode(&payload(message), &mut out).unwrap_or_default();
    out.truncate(length);
    out
}

fn socket_path(name: &str) -> PathBuf {
    env::temp_dir().join(format!("knob-{}-{name}.sock", process::id()))
}

#[test]
fn a_program_on_the_socket_greets_the_tasks_and_hears_the_welcome() -> io::Result<()> {
    bench!(rig, bench, DESK);
    let path = socket_path("greet");
    let mut socket = SerialSocket::bind(&path)?;
    let mut program = UnixStream::connect(&path)?;
    program.set_read_timeout(Some(Duration::from_millis(200)))?;
    socket.pass(&mut bench)?;
    program.write_all(&framed(&Message::Hello))?;
    let mut heard = Vec::new();
    let mut bytes = [0; 256];
    for _ in 0..20 {
        socket.pass(&mut bench)?;
        if let Ok(count) = program.read(&mut bytes) {
            heard.extend_from_slice(bytes.get(..count).unwrap_or_default());
        }
        if heard.contains(&0) {
            break;
        }
    }
    let welcome = payload(&Message::Welcome {
        active: Slot::FIRST,
        filled: [true, false, false, false],
        firmware: concat!("knob ", env!("CARGO_PKG_VERSION")).as_bytes(),
    });
    assert_eq!(payloads(&heard), [welcome]);
    drop(program);
    socket.pass(&mut bench)?;
    program = UnixStream::connect(&path)?;
    program.set_read_timeout(Some(Duration::from_millis(50)))?;
    socket.pass(&mut bench)?;
    assert!(
        program.read(&mut bytes).is_err(),
        "a new program hears nothing of the earlier one"
    );
    fs::remove_file(&path)?;
    Ok(())
}
