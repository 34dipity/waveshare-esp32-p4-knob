//! Composite device for the knob's high-speed USB port.

use core::task::Poll;
use device_core::hid::REPORT_DESCRIPTOR;
use embassy_futures::poll_once;
use embassy_usb::driver::{Endpoint, EndpointIn, EndpointOut};
use embassy_usb::{
    Builder, Config, EndpointOptions, Handler, UsbDevice,
    class::{
        hid::{HidBootProtocol, HidSubclass, device as hid},
        midi::device::{MidiClass, MidiClassConfig, MidiClassState},
    },
    control::{InResponse, OutResponse, Recipient, Request, RequestType},
    driver::{Driver, EndpointAllocError, EndpointConfig, Speed},
    types::StringIndex,
};
use p4knob_bsp::usb::Event;
use p4knob_bsp::usb::Usb;

// The two bulk OUT addresses match their IN peers even on drivers that allocate each direction separately.
pub struct Wiring<D>(D);

impl<'d, D: Driver<'d>> Driver<'d> for Wiring<D> {
    type EndpointIn = D::EndpointIn;
    type EndpointOut = D::EndpointOut;
    type Bus = D::Bus;

    fn max_speed(&self) -> Speed {
        self.0.max_speed()
    }

    fn alloc_endpoint_in(
        &mut self,
        config: &EndpointConfig,
    ) -> Result<Self::EndpointIn, EndpointAllocError> {
        self.0.alloc_endpoint_in(config)
    }

    fn alloc_endpoint_out(
        &mut self,
        config: &EndpointConfig,
    ) -> Result<Self::EndpointOut, EndpointAllocError> {
        let mut config = *config;
        // The serial interface requests endpoint 2, and the MIDI class leaves the address open.
        config.addr.get_or_insert(4.into());
        self.0.alloc_endpoint_out(&config)
    }

    fn start(self, packet: u16) -> Self::Bus {
        self.0.start(packet)
    }
}

struct Control<'d> {
    event: &'d mut dyn FnMut(Event),
    name: Option<StringIndex>,
    coding: [u8; 7],
}

impl Handler for Control<'_> {
    fn get_string(&mut self, index: StringIndex, _: u16) -> Option<&str> {
        (Some(index) == self.name).then_some("P4 knob host link")
    }

    fn reset(&mut self) {
        (self.event)(Event::Reset);
    }

    fn enabled(&mut self, enabled: bool) {
        if !enabled {
            (self.event)(Event::Detached);
        }
    }

    fn configured(&mut self, configured: bool) {
        (self.event)(if configured {
            Event::Configured
        } else {
            Event::Detached
        });
    }

    fn suspended(&mut self, suspended: bool) {
        (self.event)(if suspended {
            Event::Suspend
        } else {
            Event::Resume
        });
    }

    fn control_in<'a>(&'a mut self, request: Request, _: &'a mut [u8]) -> Option<InResponse<'a>> {
        if serial_request(&request) && request.request == 0x21 {
            Some(InResponse::Accepted(&self.coding))
        } else {
            None
        }
    }

    fn control_out(&mut self, request: Request, bytes: &[u8]) -> Option<OutResponse> {
        if !serial_request(&request) {
            return None;
        }
        match (request.request, bytes.len()) {
            (0x20, 7) => self.coding.copy_from_slice(bytes),
            (0x22, 0) => (self.event)(Event::Line(request.value & 1 != 0)),
            _ => return Some(OutResponse::Rejected),
        }
        Some(OutResponse::Accepted)
    }
}

fn serial_request(request: &Request) -> bool {
    request.request_type == RequestType::Class
        && request.recipient == Recipient::Interface
        && request.index == 0
}

struct Serial<'d, D: Driver<'d>> {
    _interrupt: D::EndpointIn,
    input: D::EndpointOut,
    output: D::EndpointIn,
}

fn serial<'d, D: Driver<'d>>(
    builder: &mut Builder<'d, D>,
    control: &'d mut Control<'d>,
) -> Serial<'d, D> {
    let name = builder.string();
    control.name = Some(name);
    builder.handler(control);
    let mut function = builder.function(2, 2, 0);
    let mut commands = function.interface();
    let mut interface = commands.alt_setting(2, 2, 0, Some(name));
    // The host link advertises line coding and the two interfaces of one serial function.
    interface.descriptor(0x24, &[0, 0x20, 1]);
    interface.descriptor(0x24, &[1, 0, 1]);
    interface.descriptor(0x24, &[2, 2]);
    interface.descriptor(0x24, &[6, 0, 1]);
    let interrupt = interface.endpoint_interrupt_in(Some(0x81.into()), 8, 16);
    let mut data = function.interface();
    let mut interface = data.alt_setting(10, 0, 0, None);
    Serial {
        _interrupt: interrupt,
        input: interface.endpoint_bulk_out(Some(2.into()), EndpointOptions::new()),
        output: interface.endpoint_bulk_in(Some(0x82.into()), EndpointOptions::new()),
    }
}

pub struct Buffers<'d> {
    hid: hid::State<'d>,
    midi: MidiClassState<'d>,
    lines: Control<'d>,
    configuration: [u8; 512],
    bos: [u8; 64],
    control: [u8; 256],
}

impl<'d> Buffers<'d> {
    pub fn new(event: &'d mut dyn FnMut(Event)) -> Self {
        Self {
            hid: hid::State::new(),
            midi: MidiClassState::new(),
            lines: Control {
                event,
                name: None,
                coding: [0, 0xc2, 1, 0, 0, 0, 8],
            },
            configuration: [0; 512],
            bos: [0; 64],
            control: [0; 256],
        }
    }
}

pub struct Composite<'d, D: Driver<'d>> {
    pub device: UsbDevice<'d, D>,
    pub interfaces: Interfaces<'d, D>,
}

pub struct Interfaces<'d, D: Driver<'d>> {
    hid: hid::HidWriter<'d, D, 64>,
    midi: MidiClass<'d, D>,
    serial: Serial<'d, D>,
}

pub fn build<'d, D: Driver<'d>>(
    driver: D,
    buffers: &'d mut Buffers<'d>,
) -> Composite<'d, Wiring<D>> {
    // The pid.codes test allocation serves development builds.
    let mut config = Config::new(0x1209, 0x0001);
    config.bcd_usb = embassy_usb::UsbVersion::Two;
    config.device_release = 0x0100;
    config.max_power = 500;
    config.manufacturer = Some("P4 knob firmware");
    config.product = Some("P4 knob");
    config.serial_number = Some("000000000001");
    let bulk = if driver.max_speed() == Speed::High {
        512
    } else {
        64
    };
    let mut builder = Builder::new(
        Wiring(driver),
        config,
        &mut buffers.configuration,
        &mut buffers.bos,
        &mut [],
        &mut buffers.control,
    );
    let serial = serial(&mut builder, &mut buffers.lines);
    let hid = hid::HidWriter::new(
        &mut builder,
        &mut buffers.hid,
        hid::Config {
            report_descriptor: &REPORT_DESCRIPTOR,
            request_handler: None,
            poll_ms: 1,
            max_packet_size: 64,
            hid_subclass: HidSubclass::No,
            hid_boot_protocol: HidBootProtocol::None,
            interface_name: Some("P4 knob input"),
        },
    );
    let mut music = MidiClassConfig::default();
    music.max_packet_size = bulk;
    music.interface_name = Some("P4 knob controller");
    let midi = MidiClass::new_with_names(&mut builder, &mut buffers.midi, music);
    Composite {
        interfaces: Interfaces { hid, midi, serial },
        device: builder.build(),
    }
}

impl<'d, D: Driver<'d>> Interfaces<'d, D> {
    /// Runs one nonblocking pass while the driver serializes bus events and endpoint writes.
    /// The returned token belongs to a buffered report until the controller signals completion.
    pub fn service(&mut self, bus: &mut Usb, idle: bool) -> Option<u32> {
        if !bus.ready() {
            return None;
        }
        let mut bytes = [0; 512];
        let limit = usize::from(self.serial.input.info().max_packet_size);
        let packet = bytes.get_mut(..limit)?;
        let epoch = bus.departures();
        if bus.can_receive(limit)
            && let Poll::Ready(Ok(n)) = poll_once(self.serial.input.read_transfer(packet))
        {
            bus.receive(&packet[..n], epoch);
        }
        if let Some(chunk) = bus.outgoing()
            && let Poll::Ready(Ok(())) = poll_once(self.serial.output.write_transfer(chunk, false))
        {
            bus.written(epoch);
        }
        // Hosts may send instrument packets even though the knob has no incoming bindings.
        let _ = poll_once(self.midi.read_packet(packet));
        let packets = bus.midi_packets();
        if !packets.is_empty() {
            let sent = match poll_once(self.midi.write_packet(packets.as_flattened())) {
                Poll::Ready(Ok(())) => packets.len(),
                Poll::Pending | Poll::Ready(Err(_)) => 0,
            };
            bus.midi_written(bus.counts().downs, sent);
        }
        if !idle {
            return None;
        }
        let transfer = bus.offer()?;
        if let Poll::Ready(Ok(())) = poll_once(self.hid.write(transfer.packet())) {
            bus.armed(transfer.token);
            Some(transfer.token)
        } else {
            None
        }
    }
}
