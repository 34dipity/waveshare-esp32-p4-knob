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
    link::{Generation, Transport, carrier, handover},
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

const COUNT_PERIOD_US: u64 = 1_000_000;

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

async fn knob_task(system: &System, mut knob: impl KnobIo) -> Infallible {
    loop {
        let sample = knob.next().await;
        system.events.send(Event::Knob(sample)).await;
    }
}

async fn keys_task(system: &System, mut keys: impl KeysIo) -> Infallible {
    loop {
        let sample = keys.next().await;
        system.events.send(Event::Keys(sample)).await;
    }
}

async fn tick_task(system: &System, time: &impl Timebase) -> Infallible {
    let mut next = time.now();
    loop {
        next = Micros(next.0.saturating_add(u64::from(TICK_US)));
        time.wait_until(next).await;
        let now = time.now();
        next = next.max(now);
        let _ = system.events.try_send(Event::Tick(now));
    }
}

struct CorePorts<S, M, U, C, P> {
    store: S,
    midi: M,
    usb: U,
    card: C,
    program: P,
}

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

impl Counters {
    fn changed(&self, prior: &Self, _view: View) -> bool {
        self != prior
    }
}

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
    let mut shown_carrier = None;
    let mut sound = settings.sound();
    let mut app = App::new(TUNING, slots.first().home(), settings).with_radios(radios);
    let mut radio_host = settings.radio_host();
    let mut link_changes = Generation::default();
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
    let mut reads_before: Option<Counted> = None;
    let mut listening = false;
    let mut owed: Option<u8> = None;
    loop {
        let held = Holdings::of(system.gauges.get(), system.wifi.get().station);
        let (event, selected) = if let Some(event) = app.holdings_event(held) {
            (event, false)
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
                    if let Event::Tick(at) = event
                        && at >= next_count
                    {
                        next_count = Micros(at.0.saturating_add(COUNT_PERIOD_US));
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
            link_changes.change();
        }
        let profile = slots.get(active).unwrap_or(slots.first());
        let sent = {
            let Transition { state, effects } = app.transition(profile, event);
            app = state;
            if app.listening() != listening {
                listening = app.listening();
                system.listening.signal(listening);
            }
            if let Some(id) = effects.host {
                let _dropped = system.asks.try_send(HostAsk::Action(id));
            }
            if let Some(slot) = effects
                .select
                .and_then(|change| profile::chosen(slots.filled(), active, change))
            {
                owed = Some(slot);
            }
            if let Some(event) = effects.dial {
                let _dropped = system.asks.try_send(HostAsk::Dial(event));
            }
            if effects.dial_closed {
                system.dial_closed.signal(());
            }
            if let Some(event) = effects.assistant {
                let _dropped = system.assistant.try_send(event);
            }
            if let Some(sent) = effects.midi {
                let _dropped = midi.send(sent.packets().as_slice());
            }
            if let Some(strength) = effects.haptic {
                system.haptic.signal(strength);
            }
            if effects.signal {
                system.signal.signal(());
            }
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
                let kept = Kept {
                    seconds: set.seconds,
                    offset_minutes: set.offset_minutes,
                };
                system.clock_writes.signal((kept, set.at));
            }
            if let Some(kept) = effects.kept
                && written != Some(kept)
            {
                written = save(&mut store, &kept).ok().map(|()| kept);
            }
            if effects.pair {
                system.pairings.signal(());
            }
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

#[derive(Clone, Copy)]
enum RadioAsk {
    Choose(RadioHost),
    Pair,
}

async fn hid_task(
    system: &System,
    mut usb: impl HidIo,
    mut radio: impl HidIo + BluetoothIo,
    mut host: RadioHost,
) -> Infallible {
    let mut link_changes = Generation::default();
    let mut usb_held = false;
    let mut radio_held = false;
    let mut carrying = None;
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
                let sent = match link_changes.route(outgoing.link_changes, carrying) {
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
        system.carrier.set(next);
        if carrying.is_some() {
            link_changes.change();
            system.events.send(Event::LinkDown).await;
        }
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
            link_changes.change();
            system.events.send(Event::LinkUp).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::{
        cell::Cell,
        future::poll_fn,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    struct Clock {
        now: Cell<Micros>,
        next: Cell<Micros>,
    }
    impl Timebase for Clock {
        fn now(&self) -> Micros {
            self.now.get()
        }
        async fn wait_until(&self, at: Micros) {
            self.next.set(at);
            poll_fn(|_| {
                if self.now.get() >= at {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await
        }
    }

    #[test]
    fn a_late_tick_skips_missed_periods_and_schedules_from_now() {
        let system = System::new();
        let clock = Clock {
            now: Cell::new(Micros(0)),
            next: Cell::new(Micros(0)),
        };
        let step = u64::from(TICK_US);
        let mut ticks = pin!(tick_task(&system, &clock));
        let mut context = Context::from_waker(Waker::noop());
        assert!(ticks.as_mut().poll(&mut context).is_pending());
        assert_eq!(clock.next.get(), Micros(step));
        for now in [step, 4 * step + 1, 5 * step + 1] {
            clock.now.set(Micros(now));
            assert!(ticks.as_mut().poll(&mut context).is_pending());
            assert!(matches!(system.events.try_receive(),Ok(Event::Tick(at)) if at==Micros(now)));
            assert!(system.events.try_receive().is_err());
            assert_eq!(clock.next.get(), Micros(now + step));
        }
    }

    #[test]
    fn a_counter_refreshes_its_visible_sheet_once() -> Result<(), &'static str> {
        let start = Counters {
            usb: UsbCounters::UNREAD,
            link: LinkCounters::START,
            audio: AudioCounters::START,
            microphones: MicrophoneReading::START,
            program: ProgramReading::UNREAD,
            wifi: WifiReading::START,
            broker: ClientPhase::Unset,
            gauges: HostGauges::Unset,
        };
        let mut usb = start;
        usb.usb.ready = true;
        let mut link = start;
        link.link.frames = 1;
        let mut audio = start;
        audio.audio.sounds = 1;
        let mut microphones = start;
        microphones.microphones = microphones.microphones.with_peaks([1, 2]);
        let mut program = start;
        program.program.lost = 1;
        let mut wifi = start;
        wifi.wifi.time = device_core::diagnostics::TimeSync::Synced;
        let mut broker = start;
        broker.broker = ClientPhase::Connected;
        let mut gauges = start;
        gauges.gauges = HostGauges::Live(
            device_core::host::Gauges::new(&[
                device_core::host::Gauge::new(b"CPU", 25).ok_or("invalid label")?
            ])
            .ok_or("missing gauges")?,
        );
        for (sample, expected) in [
            (usb, Sheet::Usb),
            (link, Sheet::Link),
            (audio, Sheet::Audio),
            (microphones, Sheet::Microphones),
            (program, Sheet::Program),
            (wifi, Sheet::Wifi),
            (broker, Sheet::Wifi),
            (gauges, Sheet::Gauges),
        ] {
            assert!(!sample.changed(&start, View::Layer(0)));
            for sheet in Sheet::ALL {
                let view = View::Sheet(sheet);
                assert_eq!(sample.changed(&start, view), sheet == expected);
                assert_eq!(start.changed(&sample, view), sheet == expected);
                assert!(!sample.changed(&sample, view));
            }
        }
        Ok(())
    }
}
