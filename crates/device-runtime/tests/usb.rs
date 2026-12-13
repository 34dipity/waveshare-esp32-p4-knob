use device_runtime::usb::{Buffers, build};
use embassy_futures::block_on;
use embassy_usb::{
    device::test_utils::{TestDriver, TestEndpoint},
    driver::{
        Bus, Driver, EndpointAddress, EndpointAllocError, EndpointConfig, EndpointDisabledError,
        EndpointError, Event, Speed, Unsupported,
    },
};
use std::{cell::RefCell, collections::VecDeque};

struct Host<'a> {
    driver: TestDriver,
    events: VecDeque<Event>,
    answers: &'a RefCell<Vec<Vec<u8>>>,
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
        self.events.pop_front().unwrap_or(Event::Suspend)
    }
    fn control_max_packet_size(&self) -> usize {
        64
    }
    async fn control_data_out(&mut self, buf: &mut [u8]) -> Result<usize, EndpointError> {
        Ok(buf.len())
    }
    async fn control_data_in(&mut self, data: &[u8], _: bool) -> Result<(), EndpointDisabledError> {
        self.answers.borrow_mut().push(data.to_vec());
        Ok(())
    }
    async fn control_accept(&mut self) {}
    async fn control_reject(&mut self) {
        self.answers.borrow_mut().push(Vec::new());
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
    let answers = RefCell::new(Vec::new());
    let host = Host {
        driver: TestDriver::new(Speed::High),
        events: [Event::PowerDetected, Event::Reset(speed)]
            .into_iter()
            .chain(commands.iter().copied())
            .collect(),
        answers: &answers,
    };
    let mut buffers = Buffers::default();
    block_on(build(host, &mut buffers).device.run_until_suspend());
    answers.into_inner()
}

fn string(text: &str) -> Vec<u8> {
    let mut bytes = vec![2 + 2 * text.len() as u8, 3];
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
