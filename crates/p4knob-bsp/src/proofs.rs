use crate::card::{Controller, Driver, Slot};

#[derive(Default)]
struct Supply {
    active: [bool; 2],
    powered: bool,
    started: u8,
    stopped: u8,
}

impl Driver for Supply {
    type Error = ();

    fn start(&mut self) -> Result<(), ()> {
        assert!(!self.powered);
        if kani::any() {
            return Err(());
        }
        self.started += 1;
        self.powered = true;
        Ok(())
    }

    fn open(&mut self, slot: Slot) -> Result<(), ()> {
        assert!(self.powered && !self.active[slot as usize]);
        if kani::any() {
            return Err(());
        }
        self.active[slot as usize] = true;
        Ok(())
    }

    fn close(&mut self, slot: Slot) -> Result<(), ()> {
        assert!(self.powered && self.active[slot as usize]);
        if kani::any() {
            return Err(());
        }
        self.active[slot as usize] = false;
        Ok(())
    }

    fn stop(&mut self, _empty: bool) -> Result<(), ()> {
        assert!(self.powered && self.active == [false; 2]);
        if kani::any() {
            return Err(());
        }
        self.stopped += 1;
        self.powered = false;
        Ok(())
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn power_stays_on_until_the_last_close() {
    let mut controller = Controller::new(Supply::default());
    let mut shared = false;
    for _ in 0..5 {
        let slot = if kani::any() { Slot::Card } else { Slot::Radio };
        let claim: bool = kani::any();
        let done = if claim {
            controller.claim(slot)
        } else {
            controller.release(slot)
        };
        let supply = controller.driver();
        shared |= supply.active == [true; 2];
        assert!(supply.powered || supply.active == [false; 2]);
        assert!(supply.started == supply.stopped + u8::from(supply.powered));
        if done.is_ok() {
            assert!(supply.active[slot as usize] == claim);
            assert!(supply.powered == (supply.active != [false; 2]));
        }
    }
    let supply = controller.driver();
    kani::cover!(shared && !supply.powered);
    kani::cover!(shared && supply.active == [true, false]);
    kani::cover!(shared && supply.active == [false, true]);
    kani::cover!(supply.powered && supply.active == [false; 2]);
}

#[kani::proof]
#[kani::unwind(3)]
fn stale_input_cannot_cross_a_reconnect() {
    use crate::link::Chunk;
    use crate::usb::{Event, Usb};
    let seen: u32 = kani::any();
    let arrived: u32 = kani::any();
    let live: u32 = kani::any();
    let sorted = Chunk::sort(seen, arrived, live);
    assert!((sorted == Chunk::Current) == (arrived == seen && arrived == live));
    assert!((sorted == Chunk::Stale) == (arrived != live));
    let mut bus = Usb::default();
    bus.event(Event::Configured);
    bus.line(true);
    let serial = bus.departures();
    assert!(bus.serial_epoch(false) == Some(serial));
    assert!(bus.serial_epoch(true).is_none());
    let connection = bus.counts().downs;
    let byte: u8 = kani::any();
    assert!(bus.queue_report(1, &[byte], connection));
    let Some(old) = bus.offer() else {
        unreachable!()
    };
    if kani::any() {
        bus.armed(old.token)
    }
    bus.event(if kani::any() {
        Event::Detached
    } else {
        Event::Reset
    });
    bus.event(Event::Configured);
    assert!(bus.serial_epoch(false).is_none());
    bus.line(true);
    let current = serial.wrapping_add(1);
    assert!(bus.serial_epoch(false) == Some(current));
    assert!(bus.offer().is_none());
    assert!(!bus.queue_report(1, &[byte], connection));
    assert!(bus.queue_report(1, &[byte], bus.counts().downs));
    let Some(new) = bus.offer() else {
        unreachable!()
    };
    bus.armed(new.token);
    bus.complete(old.token, kani::any());
    assert!(bus.counts().taken == 0 && bus.counts().failed == 0);
    bus.complete(new.token, true);
    assert!(bus.counts().taken == 1);
    kani::cover!(sorted == Chunk::Current && bus.counts().taken == 1);
    kani::cover!(sorted == Chunk::Stale && arrived == u32::MAX && live == 0);
    kani::cover!(sorted == Chunk::Later);
    kani::cover!(bus.serial_epoch(false) == Some(current) && current != serial);
}

#[kani::proof]
#[kani::unwind(3)]
fn serial_bytes_cannot_cross_a_reconnect() {
    use crate::usb::{Event, Usb};
    let mut bus = Usb::default();
    bus.event(Event::Configured);
    bus.line(true);
    let byte: u8 = kani::any();
    let serial = bus.departures();
    assert!(bus.serial_epoch(false) == Some(serial));
    assert!(bus.serial_epoch(true).is_none());
    assert!(bus.receive(&[byte], serial));
    let unplug: bool = kani::any();
    bus.event(if unplug {
        Event::Detached
    } else {
        Event::Line(false)
    });
    assert!(bus.serial_epoch(false).is_none());
    if unplug {
        bus.event(Event::Configured);
    }
    bus.line(true);
    let current = serial.wrapping_add(1);
    assert!(bus.serial_epoch(false) == Some(current));
    assert!(bus.read().is_none());
    assert!(!bus.receive(&[byte], serial));
    assert!(!bus.write(&[byte], serial));
    kani::cover!(unplug && current != serial);
    kani::cover!(!unplug && current != serial);
}
