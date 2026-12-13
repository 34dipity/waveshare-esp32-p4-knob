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
