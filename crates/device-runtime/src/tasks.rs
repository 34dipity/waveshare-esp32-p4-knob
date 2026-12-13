use crate::{
    audio::audio_task,
    board::{Board, Ports},
    broker::{BrokerPorts, broker_task},
    bus::bus_task,
    console::console_task,
    display::display_task,
    motor::motor_task,
    network::{NetworkPorts, network_task},
    ports::{
        BluetoothIo, CardIo, HidIo, KeysIo, KnobIo, MidiIo, ProgramIo, SettingsStore, Timebase,
        UsbWatch, WifiIo,
    },
    serial::{HostPorts, serial_task},
    slots::{LinkMemory, Restart, Slots},
    state::{BusReport, HostAsk, Outgoing, Scene, System},
    store::{load, save},
};
use core::convert::Infallible;
use device_core::{
    app::{App, Event, Transition, View},
    diagnostics::{
        AudioCounters, BusAnswers, CardAnswer, Counted, LinkCounters, MicrophoneReading,
        ProgramReading, Sheet, UsbCounters, WifiReading, per_second,
    },
    hid::RELEASES,
    host::HostGauges,
    link::{Transport, carrier, handover},
    mqtt::ClientPhase,
    power::Battery,
    profile,
    settings::{RadioHost, Settings},
    sound::Cue,
    system::{Holdings, Radios},
    time::Micros,
};
use device_ui::canvas::PIXELS;
use embassy_futures::{
    join::{join, join3, join5},
    select::{Either, Either4, select, select4},
};
use p4knob_bsp::timing::{TICK_US, TUNING};
use pcf85063::Kept;

/// How often the core task reads the counters of the USB port.
const COUNT_PERIOD_US: u64 = 1_000_000;

/// Runs every task of the device on the given board until the profile store takes a profile from the host.
///
/// One thread polls the returned future, and each task keeps running when another one waits.
/// The tasks borrow the frame that they draw and the buffers of the host link, so the returned future stays small.
pub async fn run<P: Ports>(
    board: Board<P>,
    system: &System,
    slots: Slots<'_>,
    pixels: &mut [u8; PIXELS],
    memory: LinkMemory<'_>,
) -> Restart {
    let Board {
        time,
        knob,
        keys,
        bus,
        panel,
        motor,
        audio,
        mut store,
        hid,
        midi,
        usb,
        card,
        profiles,
        credentials,
        brokers,
        update,
        serial,
        program,
        radio,
        wifi,
        network_time,
        console,
        broker,
    } = board;
    let (memory, line, announce) = memory.split();
    let written = load(&mut store);
    let settings = written.unwrap_or(Settings::DEFAULT);
    let radios = Radios {
        bluetooth: radio.present(),
        wifi: wifi.present(),
    };
    let inputs = join5(
        knob_task(system, knob),
        keys_task(system, keys),
        bus_task(system, &time, bus),
        tick_task(system, &time),
        console_task(system, console, &credentials, &brokers, line),
    );
    let network = NetworkPorts {
        credentials: &credentials,
        wifi,
        time: network_time,
    };
    let outputs = join5(
        hid_task(system, hid, radio, settings.radio_host()),
        display_task(system, &time, panel, pixels, slots, settings),
        motor_task(system, &time, motor),
        audio_task(system, &time, audio, settings.sound()),
        join(
            network_task(system, &time, network),
            broker_task(
                system,
                BrokerPorts {
                    store: &brokers,
                    client: broker,
                },
                announce,
            ),
        ),
    );
    let ports = CorePorts {
        store,
        midi,
        usb,
        card,
        program,
    };
    let core = app_task(system, slots, settings, ports, written, radios);
    let host_ports = HostPorts {
        serial,
        profiles,
        credentials: &credentials,
        brokers: &brokers,
        update,
    };
    let host = serial_task(system, &time, host_ports, slots, memory);
    match select(join3(inputs, core, outputs), host).await {
        Either::First(((never, ..), ..)) => match never {},
        Either::Second(restart) => restart,
    }
}

/// Passes each queued knob sample to the core.
async fn knob_task(system: &System, mut knob: impl KnobIo) -> Infallible {
    loop {
        let sample = knob.next().await;
        system.events.send(Event::Knob(sample)).await;
    }
}

/// Passes each queued key sample to the core.
async fn keys_task(system: &System, mut keys: impl KeysIo) -> Infallible {
    loop {
        let sample = keys.next().await;
        system.events.send(Event::Keys(sample)).await;
    }
}

/// Passes the time to the core, so a wait completes without another input.
async fn tick_task(system: &System, time: &impl Timebase) -> Infallible {
    let mut next = time.now();
    loop {
        next = Micros(next.0.saturating_add(u64::from(TICK_US)));
        time.wait_until(next).await;
        let now = time.now();
        if now > next {
            next = now;
        }
        // A full queue holds inputs that carry their own time, so the core needs no tick then.
        let _ = system.events.try_send(Event::Tick(now));
    }
}

/// The ports that the core task owns.
struct CorePorts<S, M, U, C, P> {
    store: S,
    midi: M,
    usb: U,
    card: C,
    program: P,
}

/// The counters that the core task reads once a second, with the reading of the microphones that it takes then.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Counters {
    usb: UsbCounters,
    link: LinkCounters,
    audio: AudioCounters,
    microphones: MicrophoneReading,
    program: ProgramReading,
    wifi: WifiReading,
    broker: ClientPhase,
    gauges: HostGauges,
}

/// What the panel has to show for the state of the core and the last status of each source.
fn scene(
    carrier: Option<Transport>,
    app: &App,
    slot: u8,
    volume: Option<u8>,
    report: BusReport,
    counters: Counters,
    card: Option<CardAnswer>,
) -> Scene {
    Scene {
        view: app.view(),
        settings: app.settings(),
        slot,
        volume,
        light: app.light(),
        battery: report.battery,
        bus: report.answers,
        usb: counters.usb,
        card,
        link: counters.link,
        audio: counters.audio,
        microphones: counters.microphones,
        program: counters.program,
        wifi: counters.wifi,
        broker: counters.broker,
        gauges: counters.gauges,
        radios: app.radios(),
        carrier,
        shift: app.shift(),
    }
}

/// Runs the core, hands each report that it asks for to the link task, and writes the settings that a key kept.
///
/// The store takes the kept settings when they differ from the record that it last gave or took.
/// The card slot answers when the core asks for a check, and the scene keeps the last answer.
async fn app_task(
    system: &System,
    slots: Slots<'_>,
    settings: Settings,
    ports: CorePorts<impl SettingsStore, impl MidiIo, impl UsbWatch, impl CardIo, impl ProgramIo>,
    mut written: Option<Settings>,
    radios: Radios,
) -> Infallible {
    let CorePorts {
        mut store,
        mut midi,
        mut usb,
        mut card,
        mut program,
    } = ports;
    let mut card_answer = None;
    // The carrying link that the last scene of an event named.
    let mut shown_carrier = None;
    let mut sound = settings.sound();
    let mut app = App::new(TUNING, slots.first().home(), settings).with_radios(radios);
    let mut radio_host = settings.radio_host();
    let mut link_changes = 0_u32;
    let mut active = 0;
    let mut volume = None;
    let mut report = BusReport {
        battery: Battery::Unread,
        answers: BusAnswers::UNREAD,
    };
    let mut counters = Counters {
        usb: UsbCounters::UNREAD,
        link: LinkCounters::START,
        audio: AudioCounters::START,
        microphones: MicrophoneReading::START,
        program: ProgramReading::UNREAD,
        wifi: WifiReading::START,
        broker: ClientPhase::Unset,
        gauges: HostGauges::Unset,
    };
    let mut next_count = Micros(0);
    // The reads of the sampler at the reading before, so the next reading divides their growth by the time between the two.
    let mut reads_before: Option<Counted> = None;
    let mut listening = false;
    // The slot that a profile action of the last transition selected, which goes before any event that waits.
    let mut owed: Option<u8> = None;
    loop {
        // The gauges of a host and the kept credentials decide rows of the lists, so the core takes each change before the next event.
        let held = Holdings::of(system.gauges.get(), system.wifi.get().station);
        let (event, selected) = if held != app.holdings() {
            (Event::Holdings(held), false)
        } else if let Some(slot) = owed.take() {
            active = slot;
            system.active.set(slot);
            (Event::Selected, true)
        } else {
            match select4(
                system.events.receive(),
                system.selections.wait(),
                system.volumes.wait(),
                system.reports.wait(),
            )
            .await
            {
                Either4::First(event) => {
                    // The counters change with each report, frame, and sound, so a tick reads them once a second, and they draw only while their sheet shows.
                    if let Event::Tick(at) = event
                        && at >= next_count
                    {
                        next_count = Micros(at.0.saturating_add(COUNT_PERIOD_US));
                        // The reading of the microphones covers the second since the last tick, so the tick takes its peaks.
                        let microphones = system.microphones.get();
                        system.microphones.set(microphones.without_peaks());
                        let kept = program.counters();
                        let reads = Counted {
                            at,
                            count: kept.reads,
                        };
                        let read_rate = reads_before.and_then(|before| per_second(before, reads));
                        reads_before = Some(reads);
                        let read = Counters {
                            usb: usb.counters(),
                            link: system.link.get(),
                            audio: system.audio.get(),
                            microphones,
                            program: ProgramReading {
                                start: Some(program.start()),
                                read_rate,
                                lost: kept.lost,
                                repairs: kept.repairs,
                                panel_starts: system.panel_starts.get(),
                                stack_free: kept.stack_free,
                            },
                            wifi: system.wifi.get(),
                            broker: system.broker.get(),
                            gauges: system.gauges.get(),
                        };
                        let view = app.view();
                        let shown = (read.usb != counters.usb && view == View::Sheet(Sheet::Usb))
                            || (read.link != counters.link && view == View::Sheet(Sheet::Link))
                            || (read.audio != counters.audio && view == View::Sheet(Sheet::Audio))
                            || (read.microphones != counters.microphones
                                && view == View::Sheet(Sheet::Microphones))
                            || (read.program != counters.program
                                && view == View::Sheet(Sheet::Program))
                            || ((read.wifi != counters.wifi || read.broker != counters.broker)
                                && view == View::Sheet(Sheet::Wifi))
                            || (read.gauges != counters.gauges
                                && view == View::Sheet(Sheet::Gauges));
                        counters = read;
                        if shown {
                            system.scene.signal(scene(
                                system.carrier.get(),
                                &app,
                                active,
                                volume,
                                report,
                                counters,
                                card_answer,
                            ));
                        }
                    }
                    (event, false)
                }
                Either4::Second(slot) => {
                    if slots.get(slot).is_none() {
                        continue;
                    }
                    active = slot;
                    system.active.set(slot);
                    (Event::Selected, true)
                }
                Either4::Third(percent) => {
                    volume = Some(percent);
                    system.scene.signal(scene(
                        system.carrier.get(),
                        &app,
                        active,
                        volume,
                        report,
                        counters,
                        card_answer,
                    ));
                    continue;
                }
                Either4::Fourth(read) => {
                    // The answers change with each reading, so they draw a frame only while their sheet shows.
                    let shown = read.battery != report.battery
                        || (read.answers != report.answers
                            && app.view() == View::Sheet(Sheet::Bus));
                    report = read;
                    if !shown {
                        continue;
                    }
                    system.scene.signal(scene(
                        system.carrier.get(),
                        &app,
                        active,
                        volume,
                        report,
                        counters,
                        card_answer,
                    ));
                    continue;
                }
            }
        };
        if matches!(event, Event::LinkUp | Event::LinkDown) {
            link_changes = link_changes.wrapping_add(1);
        }
        let profile = slots.get(active).unwrap_or(slots.first());
        // The effects end with this block, so no copy of them waits beside a report for the link.
        let sent = {
            let Transition { state, effects } = app.transition(profile, event);
            app = state;
            // Every way on and off the microphones page and every change of the light passes through a transition.
            if app.listening() != listening {
                listening = app.listening();
                system.listening.signal(listening);
            }
            if let Some(id) = effects.host {
                // A full queue drops the host action, so no wait for the host holds the core.
                let _dropped = system.asks.try_send(HostAsk::Action(id));
            }
            if let Some(slot) = effects
                .select
                .and_then(|change| profile::chosen(slots.filled(), active, change))
            {
                // The next round takes the slot before any event that waits, as a selection from a host, so it lets go of every key first.
                owed = Some(slot);
            }
            if let Some(event) = effects.dial {
                // A full queue drops the detent or the press, as it drops a host action.
                let _dropped = system.asks.try_send(HostAsk::Dial(event));
            }
            if effects.dial_closed {
                // The close keeps a slot of its own, so the host hears it even after a full queue.
                system.dial_closed.signal(());
            }
            if let Some(event) = effects.assistant {
                // A full queue drops the event, so no wait for the broker holds the core.
                let _dropped = system.assistant.try_send(event);
            }
            if let Some(sent) = effects.midi {
                // The port queues every packet of the transition or none without waiting, so a refused note drops whole.
                let _dropped = midi.send(sent.packets().as_slice());
            }
            if let Some(strength) = effects.haptic {
                system.haptic.signal(strength);
            }
            if effects.signal {
                system.signal.signal(());
            }
            // A changed sound reaches the audio task ahead of the sound of the same transition.
            if let Some(changed) = effects.settings.map(Settings::sound)
                && changed != sound
            {
                sound = changed;
                system.sounds.signal(sound);
            }
            match effects.cue {
                Some(Cue::Signal) => system.sound_signal.signal(()),
                Some(Cue::Tick(loudness)) => system.sound_tick.signal(loudness),
                None => {}
            }
            if let Some(set) = effects.clock {
                // A network time reaches the real-time clock as a host time does, with the instant of its arrival.
                let kept = Kept {
                    seconds: set.seconds,
                    offset_minutes: set.offset_minutes,
                };
                system.clock_writes.signal((kept, set.at));
            }
            if let Some(kept) = effects.kept
                && written != Some(kept)
            {
                // The kept value applies without its record, so a failed write leaves the next keep to write.
                written = save(&mut store, &kept).ok().map(|()| kept);
            }
            if effects.pair {
                system.pairings.signal(());
            }
            // A highlight previews no host, so the radio moves on a kept host alone.
            if let Some(kept) = effects.kept
                && kept.radio_host() != radio_host
            {
                radio_host = kept.radio_host();
                system.radio_hosts.signal(radio_host);
            }
            if effects.card {
                card.request();
                card_answer = None;
            }
            let checked = card.answer();
            if let Some(answer) = checked {
                card_answer = Some(answer);
            }
            // The report task sets the carrying link before it sends the link event of the change, so the change draws here.
            let carrier = system.carrier.get();
            if selected
                || effects.view.is_some()
                || effects.settings.is_some()
                || effects.light.is_some()
                || effects.shift.is_some()
                || effects.card
                || checked.is_some()
                || carrier != shown_carrier
            {
                shown_carrier = carrier;
                system.scene.signal(scene(
                    system.carrier.get(),
                    &app,
                    active,
                    volume,
                    report,
                    counters,
                    card_answer,
                ));
            }
            effects.send
        };
        if let Some(report) = sent {
            system
                .outbox
                .send(Outgoing {
                    link_changes,
                    report,
                })
                .await;
        }
    }
}

/// What a key asked of the radio, which moves its link away from the host that carried.
#[derive(Clone, Copy)]
enum RadioAsk {
    /// Move to another host.
    Choose(RadioHost),
    /// Forget the bond of the chosen host and accept a new one in its place.
    Pair,
}

/// Reports each change of the carrying link to the core and sends each report that the core asks for over that link.
///
/// The core chooses the carrying link from the hosts that the USB link and the radio link hold.
/// A change of the carrying link reaches the core as a loss and a new link, so the next link starts with the releases.
/// A link that stops carrying while its host stays takes the releases first, so no key stays down on that host.
/// The core asks for a report under the link changes that it has taken.
/// A report from before a change that the core hasn't taken yet belongs to an earlier link, so it goes nowhere.
async fn hid_task(
    system: &System,
    mut usb: impl HidIo,
    mut radio: impl HidIo + BluetoothIo,
    mut host: RadioHost,
) -> Infallible {
    let mut link_changes = 0_u32;
    let mut usb_held = false;
    let mut radio_held = false;
    let mut carrying = None;
    // The stored host reaches the radio ahead of any change of a link.
    radio.choose(host);
    loop {
        let waited = select(
            select4(
                usb.changed(),
                radio.changed(),
                system.outbox.receive(),
                system.radio_hosts.wait(),
            ),
            system.pairings.wait(),
        )
        .await;
        let ask = match waited {
            Either::First(Either4::First(held)) => {
                usb_held = held;
                None
            }
            Either::First(Either4::Second(held)) => {
                radio_held = held;
                None
            }
            Either::First(Either4::Third(outgoing)) => {
                if outgoing.link_changes != link_changes {
                    continue;
                }
                let sent = match carrying {
                    Some(Transport::Usb) => usb.send(outgoing.report).await,
                    Some(Transport::Radio) => radio.send(outgoing.report).await,
                    None => continue,
                };
                if sent.is_ok() {
                    system.events.send(Event::Sent).await;
                }
                continue;
            }
            Either::First(Either4::Fourth(chosen)) => {
                if chosen == host {
                    continue;
                }
                Some(RadioAsk::Choose(chosen))
            }
            Either::Second(()) => Some(RadioAsk::Pair),
        };
        if let Some(ask) = ask {
            // The radio host that carries takes the releases while it still holds the link.
            if carrying == Some(Transport::Radio) {
                for report in RELEASES {
                    if radio.send(report).await.is_err() {
                        break;
                    }
                }
            }
            match ask {
                RadioAsk::Choose(chosen) => {
                    radio.choose(chosen);
                    host = chosen;
                }
                RadioAsk::Pair => radio.pair(),
            }
            radio_held = false;
        }
        let next = carrier(usb_held, radio_held);
        if next == carrying {
            continue;
        }
        // The core task reads the link with the next link event, and the layer view names it.
        system.carrier.set(next);
        if carrying.is_some() {
            link_changes = link_changes.wrapping_add(1);
            system.events.send(Event::LinkDown).await;
        }
        // The core forgets what was down on a lost link, so a host that stays takes the releases from this task.
        let released = handover(carrying, usb_held, radio_held);
        for report in RELEASES {
            let sent = match released {
                Some(Transport::Usb) => usb.send(report).await,
                Some(Transport::Radio) => radio.send(report).await,
                None => break,
            };
            if sent.is_err() {
                break;
            }
        }
        carrying = next;
        if carrying.is_some() {
            link_changes = link_changes.wrapping_add(1);
            system.events.send(Event::LinkUp).await;
        }
    }
}
