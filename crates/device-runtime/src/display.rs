use crate::{
    pace::{RESTART_PAUSE_US, pause, pause_ms},
    ports::{PanelFault, PanelIo, Timebase},
    slots::Slots,
    state::{Scene, System},
};
use co5300::{
    Brightness, DISPLAY_OFF, DISPLAY_ON, PARAMETER_CAPACITY, RESET, ResetStep,
    SLEEP_COMMAND_GAP_MS, SLEEP_IN, SLEEP_OUT, SLEEP_SETTLE_MS, Step, start,
};
use core::convert::Infallible;
use device_core::{
    app::{Light, View},
    binding::Profile,
    diagnostics::{
        AudioCounters, BusAnswers, LinkCounters, MicrophoneReading, ProgramReading, UsbCounters,
        WifiReading,
    },
    host::HostGauges,
    mqtt::ClientPhase,
    power::Battery,
    settings::Settings,
    shift::Shift,
    system::Radios,
    time::Micros,
};
use device_ui::{
    canvas::{Canvas, PIXELS},
    scene::{self, Status},
    screen::Shelf,
};

pub const FRAME_BYTES: usize = 2 * PIXELS;

async fn begin(
    panel: &mut impl PanelIo,
    time: &impl Timebase,
    brightness: Brightness,
) -> Result<(), PanelFault> {
    for step in RESET {
        match step {
            ResetStep::Line { asserted } => panel.reset(asserted)?,
            ResetStep::Wait { ms } => pause_ms(time, ms).await,
        }
    }
    for step in start(brightness) {
        match step {
            Step::Wait { ms } => pause_ms(time, ms).await,
            Step::Read { opcode, length } => {
                let mut identity = [0; PARAMETER_CAPACITY];
                if let Some(bytes) = identity.get_mut(..usize::from(length)) {
                    let _diagnostic = panel.read(opcode, bytes);
                }
            }
            Step::Write(command) => panel.write(command.opcode(), command.parameters())?,
            Step::Stream => panel.stream()?,
        }
    }
    Ok(())
}

async fn show(
    panel: &mut impl PanelIo,
    pixels: &mut [u8; PIXELS],
    slots: Slots<'_>,
    scene: &Scene,
) -> Result<(), PanelFault> {
    let mut canvas = Canvas::new(pixels);
    let profile = slots.get(scene.slot).unwrap_or(slots.first());
    scene::draw(
        &mut canvas,
        profile,
        scene.view,
        scene.settings,
        Status {
            volume: scene.volume,
            battery: scene.battery,
            bus: scene.bus,
            usb: scene.usb,
            card: scene.card,
            link: scene.link,
            audio: scene.audio,
            microphones: scene.microphones,
            program: scene.program,
            wifi: scene.wifi,
            broker: scene.broker,
            gauges: scene.gauges,
            radios: scene.radios,
            carrier: scene.carrier,
            shelf: Shelf {
                names: core::array::from_fn(|index| {
                    u8::try_from(index)
                        .ok()
                        .and_then(|slot| slots.get(slot))
                        .map(Profile::name)
                }),
                in_use: scene.slot,
            },
        },
    );
    let frame = panel.frame();
    if frame.len() != FRAME_BYTES {
        return Err(PanelFault);
    }
    let (pairs, _) = frame.as_chunks_mut::<2>();
    let turned = canvas.turned_pixels(scene.settings.rotation(), scene.shift);
    for (bytes, pixel) in pairs.iter_mut().zip(turned) {
        *bytes = pixel.to_le_bytes();
    }
    panel.present().await
}

fn brightness(scene: &Scene) -> Option<Brightness> {
    scene
        .light
        .brightness(scene.settings)
        .map(|percent| Brightness::percent(percent.value()).unwrap_or(Brightness::FULL))
}

fn kept(settings: Settings) -> Brightness {
    Brightness::percent(settings.brightness().value()).unwrap_or(Brightness::FULL)
}

struct Taken {
    brightness: Brightness,
    lit: bool,
    asleep: Option<Micros>,
}

const fn after_ms(earlier: Micros, ms: u16) -> Micros {
    Micros(earlier.0.saturating_add(ms as u64 * 1_000))
}

async fn apply(
    panel: &mut impl PanelIo,
    time: &impl Timebase,
    pixels: &mut [u8; PIXELS],
    slots: Slots<'_>,
    scene: &Scene,
    taken: &mut Taken,
) -> Result<(), PanelFault> {
    let Some(wanted) = brightness(scene) else {
        if taken.lit {
            panel.write(DISPLAY_OFF.opcode(), DISPLAY_OFF.parameters())?;
            taken.lit = false;
        }
        if taken.asleep.is_none() {
            panel.write(SLEEP_IN.opcode(), SLEEP_IN.parameters())?;
            taken.asleep = Some(time.now());
            pause_ms(time, SLEEP_COMMAND_GAP_MS).await;
        }
        return Ok(());
    };
    let awake = match taken.asleep.take() {
        Some(slept) => {
            time.wait_until(after_ms(slept, SLEEP_SETTLE_MS)).await;
            panel.write(SLEEP_OUT.opcode(), SLEEP_OUT.parameters())?;
            let woke = time.now();
            pause_ms(time, SLEEP_COMMAND_GAP_MS).await;
            Some(after_ms(woke, SLEEP_SETTLE_MS))
        }
        None => None,
    };
    if wanted != taken.brightness {
        let command = wanted.command();
        panel.write(command.opcode(), command.parameters())?;
        taken.brightness = wanted;
    }
    show(panel, pixels, slots, scene).await?;
    if let Some(awake) = awake {
        time.wait_until(awake).await;
    }
    if !taken.lit {
        panel.write(DISPLAY_ON.opcode(), DISPLAY_ON.parameters())?;
        taken.lit = true;
    }
    Ok(())
}

pub async fn display_task(
    system: &System,
    time: &impl Timebase,
    mut panel: impl PanelIo,
    pixels: &mut [u8; PIXELS],
    slots: Slots<'_>,
    settings: Settings,
) -> Infallible {
    let mut scene = Scene {
        view: View::Layer(slots.first().home()),
        settings,
        slot: 0,
        volume: None,
        light: Light::Full,
        battery: Battery::Unread,
        shift: Shift::MIDDLE,
        bus: BusAnswers::UNREAD,
        usb: UsbCounters::UNREAD,
        card: None,
        link: LinkCounters::START,
        audio: AudioCounters::START,
        microphones: MicrophoneReading::START,
        program: ProgramReading::UNREAD,
        wifi: WifiReading::START,
        broker: ClientPhase::Unset,
        gauges: HostGauges::Unset,
        radios: Radios::NONE,
        carrier: None,
    };
    loop {
        if let Some(entered) = system.scene.try_take() {
            scene = entered;
        }
        let mut taken = Taken {
            brightness: brightness(&scene).unwrap_or_else(|| kept(scene.settings)),
            lit: true,
            asleep: None,
        };
        system
            .panel_starts
            .set(system.panel_starts.get().wrapping_add(1));
        if begin(&mut panel, time, taken.brightness).await.is_ok() {
            loop {
                if let Some(entered) = system.scene.try_take() {
                    scene = entered;
                }
                if apply(&mut panel, time, pixels, slots, &scene, &mut taken)
                    .await
                    .is_err()
                {
                    break;
                }
                scene = system.scene.wait().await;
            }
        }
        pause(time, RESTART_PAUSE_US).await;
    }
}
