use p4knob_bsp::sdio::Interrupts;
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
    width: Option<u8>,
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
        Ok(write.or(self.0.width).unwrap_or(2))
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

#[test]
fn register_windows_have_room_for_the_value_and_address() -> Result<(), Fault> {
    use Function::Wifi;
    let mut trace = Trace::default();
    drop(Link::open(Slot(&mut trace))?);
    let read = |index| Step::Write(Wifi, 0x84, [index, 0x80, 0, 0].to_vec(), false);
    let value = || Step::Read(Wifi, 0x64, 4, false);
    assert_eq!(
        &trace.steps[9..],
        &[
            read(0x18),
            value(),
            Step::Write(
                Wifi,
                0x80,
                [0x61, 0, 0, 0, 0x18, 0xc0, 0, 0].to_vec(),
                false
            ),
            read(0x18),
            value(),
            read(0x39),
            value(),
            Step::Write(Wifi, 0x80, [1, 0, 0, 1, 0x39, 0xc0, 0, 0].to_vec(), false),
            read(0x39),
            value(),
            Step::Read(Wifi, 0xdc, 4, false),
            Step::Write(Wifi, 0xdc, [1, 0, 0, 2].to_vec(), false),
        ]
    );
    Ok(())
}

fn fail_start(fault: Fault) -> Result<(), Fault> {
    for at in 1..=21 {
        let mut trace = Trace {
            fail: Some((at, fault)),
            ..Default::default()
        };
        assert_eq!(Link::open(Slot(&mut trace)).err(), Some(fault), "step {at}");
        assert_eq!(trace.releases.get(), 1);
        assert_eq!(trace.steps.len(), at);
        trace.fail = None;
        trace.steps.clear();
        drop(Link::open(Slot(&mut trace))?);
        assert_eq!(trace.steps.len(), 21);
        assert_eq!(trace.releases.get(), 2);
    }
    Ok(())
}

#[test]
fn each_bus_error_releases_the_slot_before_retry() -> Result<(), Fault> {
    fail_start(Fault::Bus(-1))
}

#[test]
fn exhausted_dma_buffers_release_the_slot_before_retry() -> Result<(), Fault> {
    fail_start(Fault::NoMemory)
}

#[test]
fn firmware_writes_spend_no_credits_and_packets_count_the_final_block() -> Result<(), Fault> {
    let mut trace = Trace {
        registers: [(0x44, 0x1001_ffff)].to_vec(),
        ..Default::default()
    };
    let mut link = Link::open(Slot(&mut trace))?;
    link.download(&mut [7; 16])?;
    assert_eq!(link.credits()?, 1);
    link.send(Function::Wifi, &mut [9; 516], 513)?;
    assert_eq!(link.credits()?, 4095);
    link.send(Function::Bluetooth, &mut [1; 512], 512)?;
    assert_eq!(link.credits()?, 4095);
    drop(link);
    use Function::{Bluetooth, Wifi};
    assert_eq!(
        &trace.steps[21..],
        &[
            Step::Write(Wifi, 0x1f7f0, vec![7; 16], false),
            Step::Read(Wifi, 0x44, 4, false),
            Step::Write(Wifi, 0x1f5ff, vec![9; 512], true),
            Step::Write(Wifi, 0x1f5ff, [9, 0, 0, 0].to_vec(), false),
            Step::Read(Wifi, 0x44, 4, false),
            Step::Write(Bluetooth, 0, vec![1; 512], true),
            Step::Read(Wifi, 0x44, 4, false),
        ]
    );
    Ok(())
}

#[test]
fn a_short_buffer_or_failed_write_spends_no_credit() -> Result<(), Fault> {
    let mut trace = Trace {
        registers: [(0x44, 0x0005_0000)].to_vec(),
        fail: Some((22, Fault::Bus(9))),
        ..Default::default()
    };
    let mut link = Link::open(Slot(&mut trace))?;
    for len in [0, 5, 6, usize::MAX] {
        assert_eq!(
            link.send(Function::Wifi, &mut [1; 5], len),
            Err(Fault::Size)
        );
    }
    assert_eq!(
        link.send(Function::Wifi, &mut [0; 4], 4),
        Err(Fault::Bus(9))
    );
    assert_eq!(link.credits()?, 5);
    Ok(())
}

#[test]
fn interrupts_acknowledge_wifi_and_refresh_bluetooth_credit_separately() -> Result<(), Fault> {
    let mut trace = Trace {
        registers: [(0x50, 0x0080_0030), (0x54, 0x0200_0001), (0x70, 3)].to_vec(),
        ..Default::default()
    };
    let mut link = Link::open(Slot(&mut trace))?;
    assert_eq!(
        link.interrupts()?,
        Interrupts {
            wifi: true,
            bluetooth: true,
            credit: true
        }
    );
    drop(link);
    use Function::Wifi;
    assert_eq!(
        &trace.steps[21..],
        &[
            Step::Read(Wifi, 0x50, 4, false),
            Step::Read(Wifi, 0x54, 4, false),
            Step::Write(Wifi, 0xd4, [0x30, 0, 0x80, 0].to_vec(), false),
            Step::Write(Wifi, 0xd8, [1, 0, 0, 0].to_vec(), false),
            Step::Read(Wifi, 0x70, 4, false),
        ]
    );
    for (status, expected) in [(0, false), (2, false), (1, true)] {
        let mut trace = Trace {
            registers: [(0x50, 0), (0x54, 1), (0x70, status)].to_vec(),
            ..Default::default()
        };
        assert_eq!(
            Link::open(Slot(&mut trace))?.interrupts()?,
            Interrupts {
                wifi: false,
                bluetooth: false,
                credit: expected
            }
        );
    }
    Ok(())
}

#[test]
fn radio_reads_use_independent_lengths_and_aligned_tails() -> Result<(), Fault> {
    use Function::{Bluetooth, Wifi};
    let mut trace = Trace {
        registers: [(0x60, 0xaaa0_0201), (0x4c, 0x0b00_00ff)].to_vec(),
        ..Default::default()
    };
    let mut link = Link::open(Slot(&mut trace))?;
    let mut buffer = [0; 516];
    assert_eq!(link.receive(Wifi, &mut buffer[..513]), Err(Fault::Size));
    assert_eq!(link.receive(Wifi, &mut buffer), Ok(513));
    assert_eq!(link.receive(Bluetooth, &mut buffer), Ok(11));
    assert_eq!(link.receive(Wifi, &mut buffer), Ok(0));
    drop(link);
    assert_eq!(
        &trace.steps[21..],
        &[
            Step::Read(Wifi, 0x60, 4, false),
            Step::Read(Wifi, 0x60, 4, false),
            Step::Read(Wifi, 0x1f5ff, 512, true),
            Step::Read(Wifi, 0x1f7ff, 4, false),
            Step::Read(Wifi, 0x4c, 4, false),
            Step::Read(Bluetooth, 0, 12, false),
            Step::Read(Wifi, 0x60, 4, false),
        ]
    );
    Ok(())
}

#[test]
fn opening_a_link_keeps_enabled_functions_and_interrupts_enabled() -> Result<(), Fault> {
    use Function::Wifi;
    let mut trace = Trace {
        width: Some(0x22),
        registers: [(0x64, 0x01000061), (0xdc, 0x02000008)].to_vec(),
        ..Default::default()
    };
    drop(Link::open(Slot(&mut trace))?);
    assert!(trace.steps.contains(&Step::Byte(7, Some(0x22))));
    for index in [0x18, 0x39] {
        assert!(trace.steps.contains(&Step::Write(
            Wifi,
            0x80,
            [0x61, 0, 0, 1, index, 0xc0, 0, 0].to_vec(),
            false
        )));
    }
    assert!(
        trace
            .steps
            .contains(&Step::Write(Wifi, 0xdc, [8, 0, 0, 2].to_vec(), false))
    );
    Ok(())
}

#[test]
fn firmware_writes_require_one_to_sixty_four_words() -> Result<(), Fault> {
    let mut trace = Trace::default();
    let mut link = Link::open(Slot(&mut trace))?;
    for len in [0, 1, 2, 3, 5, 254, 255, 257, 260] {
        assert_eq!(link.download(&mut vec![0; len]), Err(Fault::Size));
    }
    link.download(&mut [1; 4])?;
    link.download(&mut [2; 256])?;
    drop(link);
    assert_eq!(
        &trace.steps[21..],
        &[
            Step::Write(Function::Wifi, 0x1f7fc, vec![1; 4], false),
            Step::Write(Function::Wifi, 0x1f700, vec![2; 256], false),
        ]
    );
    Ok(())
}

#[test]
fn a_packet_can_fill_the_entire_transfer_window() -> Result<(), Fault> {
    let mut trace = Trace::default();
    let mut link = Link::open(Slot(&mut trace))?;
    let mut data = vec![0x33; 0x1f804];
    assert_eq!(
        link.send(Function::Wifi, &mut data, 0x1f801),
        Err(Fault::Size)
    );
    link.send(Function::Wifi, &mut data, 0x1f800)?;
    drop(link);
    assert_eq!(
        &trace.steps[21..],
        &[Step::Write(Function::Wifi, 0, vec![0x33; 0x1f800], true)]
    );
    Ok(())
}

#[test]
fn receiving_bluetooth_data_does_not_grant_send_credit() -> Result<(), Fault> {
    let mut trace = Trace {
        registers: [(0x50, 0), (0x54, 1 << 25), (0x70, 1)].to_vec(),
        ..Default::default()
    };
    let mut link = Link::open(Slot(&mut trace))?;
    assert_eq!(
        link.interrupts()?,
        Interrupts {
            wifi: false,
            bluetooth: true,
            credit: false
        }
    );
    drop(link);
    assert_eq!(
        &trace.steps[21..],
        &[
            Step::Read(Function::Wifi, 0x50, 4, false),
            Step::Read(Function::Wifi, 0x54, 4, false)
        ]
    );
    Ok(())
}
