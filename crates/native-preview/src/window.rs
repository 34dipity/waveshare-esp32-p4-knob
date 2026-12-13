use device_core::registry::DESK;
use device_preview::{
    board::{Bench, Memory, PIXELS, Rig, Slots, System, canvas, fakes, run, slots},
    image::{SIDE, window_pixels},
    input::{Wheel, catch_up_us},
    replay::{play, take},
    script::Step,
    socket::SerialSocket,
};
use native_preview::{Input, Viewport, shortcut, vertical};
use softbuffer::{Context, Surface};
use std::{
    io,
    num::NonZeroU32,
    path::Path,
    pin::pin,
    thread,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, OwnedDisplayHandle},
    keyboard::PhysicalKey,
    platform::pump_events::{EventLoopExtPumpEvents, PumpStatus},
    window::{Window, WindowId},
};

const TITLE: &str = "Knob: wheel or arrows turn, mouse touches, B and P press, L links, Esc closes";
const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 60);
type Panel = Surface<OwnedDisplayHandle, Window>;

#[derive(Default)]
struct Desk {
    surface: Option<Panel>,
    failure: Option<io::Error>,
    pixels: Vec<u32>,
    actions: Vec<Input>,
    wheel: Wheel,
    pointer: Option<PhysicalPosition<f64>>,
    pressed: bool,
}

fn viewport(window: &Window) -> Viewport {
    let size = window.inner_size();
    Viewport {
        width: size.width,
        height: size.height,
    }
}

fn failure(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

fn create(events: &ActiveEventLoop) -> io::Result<Panel> {
    let options = Window::default_attributes()
        .with_title(TITLE)
        .with_inner_size(LogicalSize::new(SIDE, SIDE))
        .with_resizable(false);
    let window = events.create_window(options).map_err(failure)?;
    let context = Context::new(events.owned_display_handle()).map_err(failure)?;
    Surface::new(&context, window).map_err(failure)
}

fn present(surface: &mut Panel, pixels: &[u32]) -> io::Result<()> {
    let view = viewport(surface.window());
    let (Some(width), Some(height)) = (NonZeroU32::new(view.width), NonZeroU32::new(view.height))
    else {
        return Ok(());
    };
    surface.resize(width, height).map_err(failure)?;
    surface.window().pre_present_notify();
    let mut buffer = surface.buffer_mut().map_err(failure)?;
    if !view.draw(pixels, &mut buffer) {
        return Err(io::Error::other("invalid panel dimensions"));
    }
    buffer.present().map_err(failure)
}

impl ApplicationHandler for Desk {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.surface.is_none() {
            match create(events) {
                Ok(surface) => self.surface = Some(surface),
                Err(error) => {
                    self.failure = Some(error);
                    events.exit();
                }
            }
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.surface = None;
        self.pointer = None;
        self.pressed = false;
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "The simulator handles the window events that affect the panel and its controls."
    )]
    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(surface) = self
            .surface
            .as_mut()
            .filter(|surface| surface.window().id() == id)
        else {
            return;
        };
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => events.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = present(surface, &self.pixels) {
                    self.failure = Some(error);
                    events.exit();
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => {
                if let PhysicalKey::Code(code) = event.physical_key
                    && let Some(action) = shortcut(code, event.repeat)
                {
                    if action == Input::Close {
                        events.exit()
                    } else {
                        self.actions.push(action)
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some((turn, count)) = self
                    .wheel
                    .turn(vertical(delta, surface.window().scale_factor()))
                {
                    self.actions
                        .extend(std::iter::repeat_n(Input::Turn(turn), count as usize));
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.pointer = Some(position),
            WindowEvent::CursorLeft { .. } => self.pointer = None,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => self.pressed = state == ElementState::Pressed,
            WindowEvent::Focused(false) => {
                self.pointer = None;
                self.pressed = false;
            }
            _ => {}
        }
    }
}

impl Desk {
    fn pump(&mut self, events: &mut EventLoop<()>) -> io::Result<bool> {
        let status = events.pump_app_events(Some(Duration::ZERO), self);
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        Ok(matches!(status, PumpStatus::Continue))
    }

    fn input(&mut self, bench: &mut Bench<'_>, linked: &mut bool) -> io::Result<()> {
        for action in self.actions.drain(..) {
            match action {
                Input::Turn(turn) => bench.detent(turn)?,
                Input::Press(key) => bench.press(key)?,
                Input::Tilt => bench.motion().tilt(),
                Input::Link => {
                    *linked = !*linked;
                    bench.link(*linked)?;
                }
                Input::Close => {}
            }
        }
        let finger = match (self.pressed, self.pointer, self.surface.as_ref()) {
            (true, Some(p), Some(surface)) => viewport(surface.window()).touch(p.x, p.y),
            _ => None,
        };
        bench.finger(finger);
        Ok(())
    }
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
    let mut events = EventLoop::new().map_err(failure)?;
    let mut desk = Desk {
        pixels: vec![0; side * side],
        ..Desk::default()
    };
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
        desk.wheel = Wheel::default();
        let mut linked = true;
        bench.link(linked)?;
        let started = Instant::now();
        let origin = bench.now_us();
        while !bench.restarted() {
            let tick = Instant::now();
            if frames.is_some_and(|limit| updates >= limit.get()) || !desk.pump(&mut events)? {
                return Ok(());
            }
            desk.input(&mut bench, &mut linked)?;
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
                desk.pixels = window_pixels(&frame).map_err(io::Error::other)?;
            }
            if let Some(surface) = &desk.surface {
                surface.window().request_redraw();
                if !desk.pump(&mut events)? {
                    return Ok(());
                }
                updates = updates.saturating_add(1);
            }
            thread::sleep(PERIOD.saturating_sub(tick.elapsed()));
        }
        println!("knob restarts after a profile write");
        if let Some(socket) = socket.as_mut() {
            socket.drop_program();
        }
    }
}
