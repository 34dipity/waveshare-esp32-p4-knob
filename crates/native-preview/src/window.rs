use device_core::registry::DESK;
use device_preview::{
    board::{Bench, Key, Memory, PIXELS, Rig, Slots, System, Turn, canvas, fakes, run, slots},
    image::{SIDE, window_pixels},
    input::{Wheel, catch_up_us, point},
    replay::{play, take},
    script::Step,
    socket::SerialSocket,
};
use minifb::{Key as WindowKey, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use std::{io, num::NonZeroU32, path::Path, pin::pin, time::Instant};

const TITLE: &str = "Knob: wheel or arrows turn, mouse touches, B and P press, L links, Esc closes";
const UPDATES_PER_SECOND: usize = 60;

struct Desk {
    wheel: Wheel,
    linked: bool,
}

fn input(bench: &mut Bench<'_>, window: &Window, desk: &mut Desk) -> io::Result<()> {
    let wheel = window
        .get_scroll_wheel()
        .and_then(|(_, vertical)| desk.wheel.turn(vertical));
    if let Some((turn, detents)) = wheel {
        (0..detents).try_for_each(|_| bench.detent(turn))?;
    }
    for (key, turn) in [
        (WindowKey::Right, Turn::Clockwise),
        (WindowKey::Left, Turn::Counterclockwise),
    ] {
        if window.is_key_pressed(key, KeyRepeat::Yes) {
            bench.detent(turn)?;
        }
    }
    for (key, side_key) in [(WindowKey::B, Key::Boot), (WindowKey::P, Key::Power)] {
        if window.is_key_pressed(key, KeyRepeat::No) {
            bench.press(side_key)?;
        }
    }
    if window.is_key_pressed(WindowKey::L, KeyRepeat::No) {
        desk.linked = !desk.linked;
        bench.link(desk.linked)?;
    }
    if window.is_key_pressed(WindowKey::T, KeyRepeat::No) {
        bench.motion().tilt();
    }
    let finger = window
        .get_mouse_down(MouseButton::Left)
        .then(|| window.get_mouse_pos(MouseMode::Discard))
        .flatten()
        .and_then(|(x, y)| point(x, y));
    bench.finger(finger);
    Ok(())
}

pub fn show(
    steps: &[Step],
    frames: Option<NonZeroU32>,
    serial: Option<&Path>,
    card: Option<&Path>,
) -> io::Result<()> {
    let side = usize::from(SIDE);
    let rig = Rig::new();
    if let Some(directory) = card {
        rig.card.insert(directory.to_path_buf());
    }
    let mut socket = serial.map(SerialSocket::bind).transpose()?;
    let mut window =
        Window::new(TITLE, side, side, WindowOptions::default()).map_err(io::Error::other)?;
    window.set_target_fps(UPDATES_PER_SECOND);
    let mut window_pixels_shown = vec![0_u32; side * side];
    let mut updates = 0_u32;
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
        let mut desk = Desk {
            wheel: Wheel::default(),
            linked: true,
        };
        bench.link(desk.linked)?;
        let started = Instant::now();
        let origin = bench.now_us();
        while !bench.restarted() {
            if !window.is_open()
                || window.is_key_down(WindowKey::Escape)
                || frames.is_some_and(|limit| updates >= limit.get())
            {
                return Ok(());
            }
            input(&mut bench, &window, &mut desk)?;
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
            if let Some(frame) = taken.frame {
                window_pixels_shown = window_pixels(&frame).map_err(io::Error::other)?;
            }
            window
                .update_with_buffer(&window_pixels_shown, side, side)
                .map_err(io::Error::other)?;
            updates = updates.saturating_add(1);
        }
        println!("knob restarts after a profile write");
        if let Some(socket) = socket.as_mut() {
            socket.drop_program();
        }
    }
}
