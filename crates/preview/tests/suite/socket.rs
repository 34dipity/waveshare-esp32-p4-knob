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

#[test]
fn a_lost_reply_abandons_the_update_and_the_next_program_gets_its_own_reply() -> io::Result<()> {
    bench!(rig, bench, DESK);
    let path = socket_path("lost-reply");
    let mut socket = SerialSocket::bind(&path)?;
    let mut program = UnixStream::connect(&path)?;
    socket.pass(&mut bench)?;
    program.write_all(&framed(&Message::Update { length: 2400 }))?;
    drop(program);
    socket.pass(&mut bench)?;
    assert_eq!(payloads(&bench.serial), [payload(&Message::Opened)]);
    assert_eq!(
        (rig.update.written(), rig.update.image(), rig.update.boots()),
        (None, None, 0)
    );

    let mut next = UnixStream::connect(&path)?;
    next.set_read_timeout(Some(Duration::from_secs(1)))?;
    next.write_all(&framed(&Message::Hello))?;
    socket.pass(&mut bench)?;
    let welcome = framed(&Message::Welcome {
        active: Slot::FIRST,
        filled: [true, false, false, false],
        firmware: concat!("knob ", env!("CARGO_PKG_VERSION")).as_bytes(),
    });
    let mut reply = vec![0; welcome.len()];
    next.read_exact(&mut reply)?;
    assert_eq!(reply, welcome);
    fs::remove_file(&path)?;
    Ok(())
}

#[test]
fn a_full_socket_leaves_the_loop_free_and_resumes_at_the_unsent_byte() -> io::Result<()> {
    bench!(rig, bench, DESK);
    let path = socket_path("slow-reader");
    let mut socket = SerialSocket::bind(&path)?;
    let mut program = UnixStream::connect(&path)?;
    program.set_read_timeout(Some(Duration::from_secs(1)))?;
    socket.pass(&mut bench)?;
    bench.serial.extend((0..=250).cycle().take(4 * 1024 * 1024));

    let mut guard = program.try_clone()?;
    let length = bench.serial.len();
    let (sent, returned) = std::sync::mpsc::channel();
    let watchdog = std::thread::spawn(move || {
        let timely = returned.recv_timeout(Duration::from_secs(2)).is_ok();
        if !timely {
            let _ = guard.read_exact(&mut vec![0; length]);
        }
        timely
    });
    socket.pass(&mut bench)?;
    socket.pass(&mut bench)?;
    let _ = sent.send(());
    assert!(
        watchdog.join().unwrap_or(false),
        "a blocked writer stopped the simulator"
    );

    let mut received = vec![0; bench.serial.len()];
    let mut pending = received.as_mut_slice();
    while !pending.is_empty() {
        socket.pass(&mut bench)?;
        let n = program.read(pending)?;
        assert!(n > 0);
        pending = pending.split_at_mut(n).1;
    }
    assert!(received == bench.serial);
    fs::remove_file(&path)?;
    Ok(())
}
