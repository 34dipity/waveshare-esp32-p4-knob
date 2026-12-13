use p4knob_bsp::sdio::{Bus, Fault, Function, Link};
use std::cell::Cell;

#[derive(Debug, Eq, PartialEq)]
enum Step {
    Idle,
    Byte(u32, Option<u8>),
    Read(Function, u32, usize, bool),
    Write(Function, u32, Vec<u8>, bool),
}

#[derive(Default)]
struct Trace {
    steps: Vec<Step>,
    fail: Option<(usize, Fault)>,
    releases: Cell<usize>,
    registers: Vec<(u32, u32)>,
}

struct Slot<'a>(&'a mut Trace);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.releases.set(self.0.releases.get() + 1);
    }
}

impl Slot<'_> {
    fn step(&mut self, step: Step) -> Result<(), Fault> {
        self.0.steps.push(step);
        if let Some((at, fault)) = self.0.fail
            && self.0.steps.len() == at
        {
            Err(fault)
        } else {
            Ok(())
        }
    }
}

impl Bus for Slot<'_> {
    fn idle(&mut self) -> Result<(), Fault> {
        self.step(Step::Idle)
    }
    fn control(&mut self, address: u32, write: Option<u8>) -> Result<u8, Fault> {
        self.step(Step::Byte(address, write))?;
        Ok(write.unwrap_or(2))
    }
    fn transfer(
        &mut self,
        function: Function,
        address: u32,
        write: bool,
        blocks: bool,
        buffer: &mut [u8],
    ) -> Result<(), Fault> {
        if write {
            self.step(Step::Write(function, address, buffer.to_vec(), blocks))
        } else {
            self.step(Step::Read(function, address, buffer.len(), blocks))?;
            let value = self
                .0
                .registers
                .iter()
                .find(|r| r.0 == address)
                .map_or(1, |r| r.1);
            for (byte, source) in buffer
                .iter_mut()
                .zip(value.to_le_bytes().into_iter().cycle())
            {
                *byte = source;
            }
            Ok(())
        }
    }
}

#[test]
fn both_functions_use_512_byte_blocks_and_preserve_the_bus_width() -> Result<(), Fault> {
    let mut trace = Trace::default();
    let link = Link::open(Slot(&mut trace))?;
    drop(link);
    assert_eq!(trace.releases.get(), 1);
    assert!(trace.steps.starts_with(&[
        Step::Idle,
        Step::Byte(2, Some(6)),
        Step::Byte(4, Some(7)),
        Step::Byte(7, None),
        Step::Byte(7, Some(0x22)),
        Step::Byte(0x110, Some(0)),
        Step::Byte(0x111, Some(2)),
        Step::Byte(0x210, Some(0)),
        Step::Byte(0x211, Some(2)),
    ]));
    Ok(())
}
