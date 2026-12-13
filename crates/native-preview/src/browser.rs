use device_core::registry::DESK;
use device_preview::{
    board::{Bench, Memory, PIXELS, Rig, Slots, System, canvas, fakes, run, slots},
    input::{Wheel, catch_up_us},
    replay::{play, take},
    script::Step,
    socket::SerialSocket,
    web::{Input, Server},
};
use std::{io, net::SocketAddr, path::Path, pin::pin, thread, time::Duration, time::Instant};

const UPDATE: Duration = Duration::from_millis(16);

fn input(bench: &mut Bench<'_>, wheel: &mut Wheel, inputs: Vec<Input>) -> io::Result<()> {
    for input in inputs {
        match input {
            Input::Wheel(movement) => {
                if let Some((turn, detents)) = wheel.turn(movement) {
                    (0..detents).try_for_each(|_| bench.detent(turn))?;
                }
            }
            Input::Step(step) => play(bench, &[step])?,
        }
    }
    Ok(())
}

pub fn serve(
    address: SocketAddr,
    steps: &[Step],
    serial: Option<&Path>,
    card: Option<&Path>,
) -> io::Result<()> {
    let rig = Rig::new();
    if let Some(directory) = card {
        rig.card.insert(directory.to_path_buf());
    }
    let mut socket = serial.map(SerialSocket::bind).transpose()?;
    let mut server = Server::bind(address, native_preview::page::build()?)?;
    println!("knob simulator serves http://{}/", server.address());
    let mut steps = steps;
    loop {
        let (mut board, wires) = fakes(&rig);
        let profiles = slots(&mut board.profiles, DESK);
        let slots = Slots::new(&profiles).ok_or_else(|| io::Error::other("no first profile"))?;
        let mut memory = Memory::new();
        let mut panel = vec![0; PIXELS];
        let system = System::new();
        let root = pin!(run(
            board,
            &system,
            slots,
            canvas(&mut panel)?,
            memory.lend()?
        ));
        let mut bench = Bench::new(root, &rig, &system, wires)?;
        play(&mut bench, steps)?;
        steps = &[];
        let mut wheel = Wheel::default();
        bench.link(true)?;
        let started = Instant::now();
        let origin = bench.now_us();
        while !bench.restarted() {
            let inputs = server.poll()?;
            input(&mut bench, &mut wheel, inputs)?;
            if let Some(socket) = socket.as_mut() {
                socket.pass(&mut bench)?;
            }
            let passed = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            let wanted = origin.saturating_add(passed);
            bench.advance_us(catch_up_us(bench.now_us(), wanted))?;
            let taken = take(&mut bench)?;
            for line in &taken.lines {
                println!("{line}");
            }
            server.publish(taken).map_err(io::Error::other)?;
            thread::sleep(UPDATE);
        }
        println!("knob restarts after a profile write");
        if let Some(socket) = socket.as_mut() {
            socket.drop_program();
        }
    }
}
