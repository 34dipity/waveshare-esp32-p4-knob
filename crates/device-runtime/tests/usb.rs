use device_runtime::usb::{Buffers, build};
use embassy_futures::block_on;
use embassy_usb::{
    device::test_utils::{TestDriver, TestEndpoint},
    driver::{
        Bus, Driver, EndpointAddress, EndpointAllocError, EndpointConfig, EndpointDisabledError,
        EndpointError, Event, Speed, Unsupported,
    },
};
use std::collections::VecDeque;

struct Host<'a> {
    driver: TestDriver,
    events: VecDeque<Event>,
    answers: &'a mut Vec<Vec<u8>>,
}

impl<'a> Driver<'a> for Host<'a> {
    type EndpointIn = TestEndpoint;
    type EndpointOut = TestEndpoint;
    type Bus = Self;

    fn max_speed(&self) -> Speed {
        Speed::High
    }

    fn alloc_endpoint_in(
        &mut self,
        config: &EndpointConfig,
    ) -> Result<TestEndpoint, EndpointAllocError> {
        self.driver.alloc_endpoint_in(config)
    }

    fn alloc_endpoint_out(
        &mut self,
        config: &EndpointConfig,
    ) -> Result<TestEndpoint, EndpointAllocError> {
        self.driver.alloc_endpoint_out(config)
    }

    fn start(self, packet: u16) -> Self {
        assert_eq!(packet, 64);
        self
    }
}

impl Bus for Host<'_> {
    async fn enable(&mut self) {}
    async fn disable(&mut self) {}
    async fn poll(&mut self) -> Event {
        match self.events.pop_front() {
            Some(event) => event,
            None => core::future::pending().await,
        }
    }
    fn control_max_packet_size(&self) -> usize {
        64
    }
    async fn control_data_out(&mut self, buf: &mut [u8]) -> Result<usize, EndpointError> {
        if buf.len() == 7 {
            buf.copy_from_slice(&[0x80, 0x25, 0, 0, 0, 0, 8]);
        }
        Ok(buf.len())
    }
    async fn control_data_in(&mut self, data: &[u8], _: bool) -> Result<(), EndpointDisabledError> {
        self.answers.push(data.to_vec());
        Ok(())
    }
    async fn control_accept(&mut self) {}
    async fn control_reject(&mut self) {
        self.answers.push(Vec::new());
    }
    async fn control_accept_set_address(&mut self, _: u8) {}
    async fn endpoint_set_enabled(&mut self, addr: EndpointAddress, enable: bool) {
        self.driver.io().set_enabled(addr, enable);
    }
    fn endpoint_is_enabled(&mut self, addr: EndpointAddress) -> bool {
        self.driver.io().is_enabled(addr)
    }
    async fn endpoint_set_stalled(&mut self, _: EndpointAddress, _: bool) {}
    fn endpoint_is_stalled(&mut self, _: EndpointAddress) -> bool {
        false
    }
    async fn remote_wakeup(&mut self) -> Result<(), Unsupported> {
        Err(Unsupported)
    }
}

fn get(kind: u8, index: u8) -> Event {
    let lang = if kind == 3 { [9, 4] } else { [0, 0] };
    Event::Setup([0x80, 6, index, kind, lang[0], lang[1], 0xff, 1])
}

fn requests(speed: Speed, commands: &[Event]) -> Vec<Vec<u8>> {
    let mut answers = Vec::new();
    let host = Host {
        driver: TestDriver::new(Speed::High),
        events: [Event::PowerDetected, Event::Reset(speed)]
            .into_iter()
            .chain(commands.iter().copied())
            .chain([Event::Suspend])
            .collect(),
        answers: &mut answers,
    };
    let mut ignore = |_| {};
    let mut buffers = Buffers::new(&mut ignore);
    block_on(build(host, &mut buffers).device.run_until_suspend());
    answers
}

fn string(text: &str) -> Vec<u8> {
    let mut bytes = Vec::from([2 + 2 * text.len() as u8, 3]);
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

#[test]
fn the_device_keeps_its_identity_at_both_speeds() {
    for speed in [Speed::Full, Speed::High] {
        let data = requests(
            speed,
            &[get(1, 0), get(3, 1), get(3, 2), get(3, 3), get(6, 0)],
        );
        assert_eq!(
            data[0],
            [18, 1, 0, 2, 0xef, 2, 1, 64, 9, 0x12, 1, 0, 0, 1, 1, 2, 3, 1]
        );
        assert_eq!(data[1], string("P4 knob firmware"));
        assert_eq!(data[2], string("P4 knob"));
        assert_eq!(data[3], string("000000000001"));
        assert_eq!(data[4], [10, 6, 0, 2, 0xef, 2, 1, 64, 1, 0]);
    }
}

fn descriptors(mut bytes: &[u8]) -> Vec<&[u8]> {
    let mut result = Vec::new();
    while !bytes.is_empty() {
        let size = usize::from(bytes[0]);
        assert!((2..=bytes.len()).contains(&size));
        result.push(&bytes[..size]);
        bytes = &bytes[size..];
    }
    result
}

fn check_configuration(data: &[u8], kind: u8, bulk: u16, interval: u8) {
    assert_eq!(data[..2], [9, kind]);
    assert_eq!(
        usize::from(u16::from_le_bytes([data[2], data[3]])),
        data.len()
    );
    assert_eq!(data[4..9], [5, 1, 0, 0x80, 250]);
    let parts = descriptors(data);
    let interfaces: Vec<_> = parts
        .iter()
        .filter(|d| d[1] == 4)
        .map(|d| (d[2], d[4], d[5], d[6]))
        .collect();
    assert_eq!(
        interfaces,
        [
            (0, 1, 2, 2),
            (1, 2, 10, 0),
            (2, 1, 3, 0),
            (3, 0, 1, 1),
            (4, 2, 1, 3)
        ]
    );
    let endpoints: Vec<_> = parts
        .iter()
        .filter(|d| d[1] == 5)
        .map(|d| (d[2], d[3], u16::from_le_bytes([d[4], d[5]])))
        .collect();
    assert_eq!(
        endpoints,
        [
            (0x81, 3, 8),
            (2, 2, bulk),
            (0x82, 2, bulk),
            (0x83, 3, 64),
            (4, 2, bulk),
            (0x84, 2, bulk)
        ]
    );
    assert!(
        parts
            .iter()
            .any(|d| d[1] == 5 && d[2] == 0x83 && d[6] == interval)
    );
    assert!(
        parts
            .iter()
            .any(|d| d[1] == 0x21 && d[6..] == [0x22, 171, 0])
    );
    assert_eq!(
        parts.iter().filter(|d| d[1] == 0x25 && d[3] == 1).count(),
        2
    );
}

#[test]
fn the_host_can_read_both_configurations_and_the_report_descriptor() {
    for speed in [Speed::Full, Speed::High] {
        let data = requests(
            speed,
            &[
                get(2, 0),
                get(7, 0),
                get(2, 0),
                get(3, 4),
                get(3, 5),
                get(3, 6),
                Event::Setup([0, 5, 1, 0, 0, 0, 0, 0]),
                Event::Setup([0, 9, 1, 0, 0, 0, 0, 0]),
                Event::Setup([0x81, 6, 0, 0x22, 2, 0, 255, 0]),
            ],
        );
        let (full, high) = if speed == Speed::Full { (0, 1) } else { (1, 0) };
        check_configuration(&data[full], if full == 0 { 2 } else { 7 }, 64, 1);
        check_configuration(&data[high], if high == 0 { 2 } else { 7 }, 512, 4);
        assert_eq!(data[2], data[0]);
        assert_eq!(data[3], string("P4 knob host link"));
        assert_eq!(data[4], string("P4 knob input"));
        assert_eq!(data[5], string("P4 knob controller"));
        assert_eq!(data[6], device_core::hid::REPORT_DESCRIPTOR);
    }
}

#[test]
fn serial_line_changes_reach_the_queue_even_between_two_polls() {
    use p4knob_bsp::usb::Event as Change;
    let mut answers = Vec::new();
    let mut changes = Vec::new();
    let mut changed = |change| changes.push(change);
    let host = Host {
        driver: TestDriver::new(Speed::High),
        events: [
            Event::PowerDetected,
            Event::Reset(Speed::High),
            Event::Setup([0, 5, 1, 0, 0, 0, 0, 0]),
            Event::Setup([0, 9, 1, 0, 0, 0, 0, 0]),
            Event::Setup([0xa1, 0x21, 0, 0, 0, 0, 7, 0]),
            Event::Setup([0x21, 0x20, 0, 0, 0, 0, 7, 0]),
            Event::Setup([0xa1, 0x21, 0, 0, 0, 0, 7, 0]),
            Event::Setup([0x21, 0x22, 3, 0, 0, 0, 0, 0]),
            Event::Setup([0x21, 0x22, 2, 0, 0, 0, 0, 0]),
            Event::Setup([0x21, 0x22, 1, 0, 0, 0, 0, 0]),
            Event::Setup([0, 9, 0, 0, 0, 0, 0, 0]),
            Event::Setup([0, 9, 1, 0, 0, 0, 0, 0]),
            Event::PowerRemoved,
            Event::PowerDetected,
            Event::Reset(Speed::Full),
            Event::Suspend,
        ]
        .into(),
        answers: &mut answers,
    };
    let mut buffers = Buffers::new(&mut changed);
    block_on(build(host, &mut buffers).device.run_until_suspend());
    assert_eq!(
        answers,
        [[0, 0xc2, 1, 0, 0, 0, 8], [0x80, 0x25, 0, 0, 0, 0, 8]]
    );
    assert_eq!(
        changes,
        [
            Change::Reset,
            Change::Configured,
            Change::Line(true),
            Change::Line(false),
            Change::Line(true),
            Change::Detached,
            Change::Configured,
            Change::Detached,
            Change::Reset,
            Change::Suspend
        ]
    );
}

#[test]
fn the_class_writes_wait_for_a_separate_input_completion() {
    let mut answers = Vec::new();
    let driver = TestDriver::new(Speed::High);
    let io = driver.io();
    let host = Host {
        driver,
        events: VecDeque::new(),
        answers: &mut answers,
    };
    let mut ignore = |_| {};
    let mut buffers = Buffers::new(&mut ignore);
    let mut device = build(host, &mut buffers);
    let mut bus = p4knob_bsp::usb::Usb::default();
    bus.event(p4knob_bsp::usb::Event::Configured);
    bus.event(p4knob_bsp::usb::Event::Line(true));
    let epoch = bus.departures();
    for addr in [2u8, 0x82, 0x83, 4, 0x84] {
        io.set_enabled(addr, true);
    }
    io.push_read(2, b"ping");
    assert!(bus.write(b"pong", epoch));
    assert!(bus.queue_report(2, &[1, 0], 1));
    assert!(bus.queue_midi(&[[9, 0x99, 36, 100], [8, 0x89, 36, 64]], 1));
    let token = device.interfaces.service(&mut bus, true);
    assert_eq!(io.data(0x82), [b"pong"]);
    assert_eq!(io.data(0x83), [[2, 1, 0]]);
    assert_eq!(io.data(0x84), [[9, 0x99, 36, 100, 8, 0x89, 36, 64]]);
    assert_eq!(bus.read().as_deref(), Some(&b"ping"[..]));
    assert!(token.is_some());
    assert_eq!(bus.counts().taken, 0);
    assert_eq!(device.interfaces.service(&mut bus, false), None);
    assert_eq!(io.data(0x83).len(), 1);
    if let Some(token) = token {
        bus.complete(token, true);
    }
    assert_eq!(bus.counts().taken, 1);
}

#[test]
fn a_busy_input_endpoint_allows_the_serial_interface_to_run() {
    let mut answers = Vec::new();
    let driver = TestDriver::new(Speed::High);
    let io = driver.io();
    let host = Host {
        driver,
        events: VecDeque::new(),
        answers: &mut answers,
    };
    let mut ignore = |_| {};
    let mut buffers = Buffers::new(&mut ignore);
    let mut device = build(host, &mut buffers);
    let mut bus = p4knob_bsp::usb::Usb::default();
    bus.event(p4knob_bsp::usb::Event::Configured);
    bus.event(p4knob_bsp::usb::Event::Line(true));
    io.set_enabled(0x82u8, true);
    io.set_enabled(0x83u8, true);
    assert!(bus.queue_report(2, &[1, 0], 1));
    assert!(bus.write(b"status", bus.departures()));
    assert_eq!(device.interfaces.service(&mut bus, false), None);
    assert!(io.data(0x83).is_empty());
    assert_eq!(io.data(0x82), [b"status"]);
    bus.event(p4knob_bsp::usb::Event::Reset);
    assert_eq!(device.interfaces.service(&mut bus, true), None);
    assert!(io.data(0x83).is_empty());
}

#[test]
fn the_end_of_a_full_serial_packet_is_visible_without_replaying_data() {
    use p4knob_bsp::usb::{Event::*, Usb};
    for speed in [Speed::Full, Speed::High] {
        for length in [63, 64, 65, 128] {
            let driver = TestDriver::new(speed);
            let io = driver.io();
            let mut ignore = |_| {};
            let mut buffers = Buffers::new(&mut ignore);
            let mut device = build(driver, &mut buffers);
            io.set_enabled(0x82u8, true);
            let mut bus = Usb::default();
            bus.event(Configured);
            bus.event(Line(true));
            let data = vec![0xaa; length];
            assert!(bus.write(&data, bus.departures()));
            for _ in 0..5 {
                device.interfaces.service(&mut bus, true);
            }
            let mut chunks = data.chunks(64).map(<[u8]>::to_vec).collect::<Vec<_>>();
            if speed == Speed::Full && length % 64 == 0 {
                chunks.push(Vec::new());
            }
            assert_eq!(io.data(0x82), chunks, "{speed:?} {length}");
        }
    }
}

#[test]
fn an_empty_terminator_does_not_cross_a_serial_departure() {
    use p4knob_bsp::usb::{Event::*, Usb};
    let driver = TestDriver::new(Speed::Full);
    let io = driver.io();
    let mut ignore = |_| {};
    let mut buffers = Buffers::new(&mut ignore);
    let mut device = build(driver, &mut buffers);
    io.set_enabled(0x82u8, true);
    let mut bus = Usb::default();
    bus.event(Configured);
    bus.event(Line(true));
    assert!(bus.write(&[0xaa; 64], bus.departures()));
    device.interfaces.service(&mut bus, true);
    bus.event(Line(false));
    bus.event(Line(true));
    device.interfaces.service(&mut bus, true);
    assert_eq!(io.data(0x82), [vec![0xaa; 64]]);
}

#[test]
fn only_class_requests_to_the_serial_control_interface_read_line_coding() {
    for speed in [Speed::Full, Speed::High] {
        let responses = requests(
            speed,
            &[
                Event::Setup([0, 5, 1, 0, 0, 0, 0, 0]),
                Event::Setup([0, 9, 1, 0, 0, 0, 0, 0]),
                Event::Setup([0xa0, 0x21, 0, 0, 0, 0, 7, 0]),
                Event::Setup([0xc1, 0x21, 0, 0, 0, 0, 7, 0]),
                Event::Setup([0xa1, 0x21, 0, 0, 1, 0, 7, 0]),
                Event::Setup([0xa1, 0x21, 0, 0, 0, 1, 7, 0]),
                Event::Setup([0xa1, 0x23, 0, 0, 0, 0, 7, 0]),
                Event::Setup([0x21, 0x20, 0, 0, 0, 0, 6, 0]),
                Event::Setup([0x21, 0x22, 1, 0, 1, 0, 0, 0]),
                Event::Setup([0xa1, 0x21, 0, 0, 0, 0, 7, 0]),
            ],
        );
        assert_eq!(responses.len(), 8);
        assert!(responses[..7].iter().all(Vec::is_empty), "{responses:?}");
        assert_eq!(responses[7], [0, 0xc2, 1, 0, 0, 0, 8]);
    }
}

#[test]
fn pending_serial_input_belongs_to_the_program_that_sent_it() {
    use p4knob_bsp::usb::{Event as Change, Usb};
    for speed in [Speed::Full, Speed::High] {
        let line = |value| Event::Setup([0x21, 0x22, value, 0, 0, 0, 0, 0]);
        let address = Event::Setup([0, 5, 1, 0, 0, 0, 0, 0]);
        let config = |value| Event::Setup([0, 9, value, 0, 0, 0, 0, 0]);
        for (boundary, reconnect) in [
            (&[line(0)][..], true),
            (&[line(3)], false),
            (&[Event::Suspend, Event::Resume], true),
            (&[config(0), config(1)], true),
            (&[Event::Reset(speed), address, config(1)], true),
            (
                &[
                    Event::PowerRemoved,
                    Event::PowerDetected,
                    Event::Reset(speed),
                    address,
                    config(1),
                ],
                true,
            ),
        ] {
            let driver = TestDriver::new(Speed::High);
            let io = driver.io();
            let mut answers = Vec::new();
            let host = Host {
                driver,
                events: [
                    Event::PowerDetected,
                    Event::Reset(speed),
                    address,
                    config(1),
                    line(1),
                ]
                .into_iter()
                .chain(boundary.iter().copied())
                .chain([line(1)])
                .collect(),
                answers: &mut answers,
            };
            let bus = std::cell::Cell::new(Usb::default());
            let mut change = |event| {
                let mut state = bus.take();
                if event == Change::Line(true) && !state.serial_open() {
                    io.push_read(
                        2,
                        if state.departures() == 0 {
                            b"first"
                        } else {
                            b"fresh"
                        },
                    );
                }
                state.event(event);
                bus.set(state);
            };
            let mut buffers = Buffers::new(&mut change);
            let mut composite = build(host, &mut buffers);
            let mut run = std::pin::pin!(composite.device.run());
            assert!(embassy_futures::poll_once(run.as_mut()).is_pending());
            let mut bus = bus.take();
            assert!(bus.serial_open());
            composite.interfaces.service(&mut bus, true);
            let expected = if reconnect { b"fresh" } else { b"first" };
            assert_eq!(
                bus.read().as_deref(),
                Some(expected.as_slice()),
                "{speed:?} {boundary:?}"
            );
            composite.interfaces.service(&mut bus, true);
            assert!(bus.read().is_none());
        }
    }
}

#[test]
fn the_endpoint_keeps_a_full_packet_until_all_its_chunks_fit() {
    use p4knob_bsp::usb::{Event::*, SERIAL_CHUNK, Usb};
    for (speed, length) in [(Speed::Full, 64), (Speed::High, 512)] {
        let driver = TestDriver::new(speed);
        let io = driver.io();
        let mut ignore = |_| {};
        let mut buffers = Buffers::new(&mut ignore);
        let mut device = build(driver, &mut buffers);
        let mut bus = Usb::default();
        bus.event(Configured);
        bus.event(Line(true));
        let epoch = bus.departures();
        for _ in 0..64 {
            if !bus.receive(&[7; SERIAL_CHUNK], epoch) {
                break;
            }
        }
        assert!(!bus.can_receive(SERIAL_CHUNK));
        for _ in 1..(length / SERIAL_CHUNK) {
            assert!(bus.read().is_some());
        }
        assert!(!bus.can_receive(length));
        let payload = vec![9; length];
        io.set_enabled(2u8, true);
        io.push_read(2, &payload);
        device.interfaces.service(&mut bus, true);
        assert_eq!(bus.read().as_deref(), Some(&[7; SERIAL_CHUNK][..]));
        assert!(bus.can_receive(length));
        device.interfaces.service(&mut bus, true);
        let mut heard = Vec::new();
        while let Some(part) = bus.read() {
            if part[0] != 7 {
                heard.extend_from_slice(&part);
            }
        }
        assert_eq!(heard, payload, "{speed:?}");
    }
}
