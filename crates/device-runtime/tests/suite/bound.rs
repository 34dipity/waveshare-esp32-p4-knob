use device_core::{
    mqtt::{Device, NodeName},
    registry::DESK,
};
use device_preview::bench;
use device_preview::board::{Memory, Rig, Slots, canvas, fakes, slots};
use device_runtime::{System, broker::ANNOUNCE_BYTES, run};
use device_ui::canvas::PIXELS;
use p4knob_bsp::stack::TASKS_FUTURE_BYTES;
use std::io;

const RUN_BYTES: usize = TASKS_FUTURE_BYTES as usize;

#[test]
fn the_run_future_stays_within_its_size_bound() -> io::Result<()> {
    let rig = Rig::new();
    let (mut board, _wires) = fakes(&rig);
    let profiles = slots(&mut board.profiles, DESK);
    let slots = Slots::new(&profiles).ok_or_else(|| io::Error::other("no first profile"))?;
    let mut memory = Memory::new();
    let mut pixels = vec![0; PIXELS];
    let system = System::new();
    let future = run(board, &system, slots, canvas(&mut pixels)?, memory.lend()?);
    let bytes = size_of_val(&future);
    let shared = size_of::<System>();
    assert!(
        bytes + shared <= RUN_BYTES,
        "the future takes {bytes} bytes and the shared state {shared} bytes"
    );
    assert!(bytes > 0);
    Ok(())
}

#[test]
fn the_announcement_of_every_chip_fits_the_buffer_that_the_board_lends() {
    for chip in [[0; 6], [0xFF; 6], [0x24, 0x58, 0x7C, 0x0A, 0x1B, 0x2C]] {
        let named = NodeName::of(chip);
        let device = Device {
            node: named.id(),
            name: named.device(),
            firmware: env!("CARGO_PKG_VERSION"),
        };
        let mut out = [0; ANNOUNCE_BYTES];
        assert!(device.discovery_payload(&mut out).is_ok(), "{chip:02x?}");
    }
}

#[test]
fn each_runtime_test_bounds_pending_frames() -> io::Result<()> {
    use device_preview::board::FRAME_BYTES;

    let limit = 128 * 1024 * 1024 / FRAME_BYTES;
    bench!(_rig, plain, DESK);
    assert!((1..=limit).contains(&plain.frame_limit));
    bench!(_rig, prepared, DESK, |_| {});
    assert!((1..=limit).contains(&prepared.frame_limit));
    Ok(())
}
