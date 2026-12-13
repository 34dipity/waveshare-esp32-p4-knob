use device_core::{
    radio::{Advertisement, Hosts, Peer, Radio, RadioAsk, RadioEvent, Slot, address},
    settings::RadioHost,
};
use p4knob_bsp::radio::{
    QUEUED, SENT, StartCause, carried, pair, protected, restart_after_failed_start,
};

const CHIP: [u8; 6] = [0x24, 0x0a, 0xc4, 0x12, 0x34, 0x56];
const EARLIER: Peer = Peer {
    random: false,
    address: [0x11, 0x22, 0x33, 0x44, 0x55, 0x66],
};
const OTHER: Peer = Peer {
    random: true,
    address: [0xc1, 0x22, 0x33, 0x44, 0x55, 0x77],
};

fn bonded() -> Radio {
    let mut radio = Radio::new(
        CHIP,
        Hosts {
            slots: [
                Slot {
                    count: 2,
                    peer: Some(EARLIER),
                },
                Slot {
                    count: 5,
                    peer: Some(OTHER),
                },
                Slot {
                    count: 0,
                    peer: None,
                },
            ],
        },
        RadioHost::First,
    );
    let _ = radio.take(RadioEvent::Choose(RadioHost::First));
    radio
}

fn pairing_advertising(host: RadioHost, count: u8) -> RadioAsk {
    RadioAsk::Advertise(Advertisement {
        address: address(CHIP, host, count),
        discoverable: true,
    })
}

#[test]
fn a_second_pairing_of_the_chosen_host_advertises_the_next_count_alone() {
    let mut radio = bonded();
    assert_eq!(
        pair(&mut radio, RadioHost::First).as_slice(),
        [pairing_advertising(RadioHost::First, 3)]
    );
    assert_eq!(
        pair(&mut radio, RadioHost::First).as_slice(),
        [pairing_advertising(RadioHost::First, 3)],
        "the earlier count never advertises between the choice and the pairing"
    );
}

#[test]
fn a_pairing_that_replaced_a_held_choice_advertises_that_pairing_alone() {
    let mut radio = bonded();
    assert_eq!(
        pair(&mut radio, RadioHost::Second).as_slice(),
        [pairing_advertising(RadioHost::Second, 6)],
        "the bonded host of the second slot never meets its own count"
    );
}

#[test]
fn a_pairing_under_a_central_asks_for_one_disconnect() {
    let mut radio = bonded();
    let _ = pair(&mut radio, RadioHost::First);
    let _ = radio.take(RadioEvent::Connected);
    assert_eq!(
        pair(&mut radio, RadioHost::First).as_slice(),
        [RadioAsk::Disconnect],
        "the advertising waits for the loss that the disconnect asks for"
    );
}

#[test]
fn the_peer_of_each_bonded_slot_keeps_its_bond_out_of_the_eviction() {
    let hosts = bonded().hosts();
    assert_eq!(
        protected(&hosts).collect::<Vec<_>>(),
        [EARLIER.address, OTHER.address],
        "the bonds of both slot hosts stay, and the empty slot protects nothing"
    );
    assert_eq!(
        protected(&Hosts::default()).count(),
        0,
        "no slot lists a peer"
    );
}

#[test]
fn a_notification_counts_as_carried_when_it_left_or_waits_in_the_congested_channel() {
    assert!(carried(SENT), "the stack sent the notification");
    assert!(
        carried(QUEUED),
        "the stack queued the notification before the channel became congested"
    );
}

#[test]
fn a_notification_that_the_stack_dropped_or_never_confirmed_counts_as_refused() {
    for status in [0x84, 0x85, 0x80, 0x82, 0x81, 0x87, 0x01, u32::MAX] {
        assert!(
            !carried(status),
            "status {status:#x} names a send that never left"
        );
    }
}

#[test]
fn a_failed_first_start_after_power_or_the_reset_line_restarts_the_program_once() {
    assert!(restart_after_failed_start(StartCause::PowerOn));
    assert!(restart_after_failed_start(StartCause::Pin));
}

#[test]
fn a_failed_start_after_a_restart_or_a_fault_keeps_the_schedule_of_tries() {
    for cause in [StartCause::Software, StartCause::Fault, StartCause::Other] {
        assert!(!restart_after_failed_start(cause), "{cause:?}");
    }
}
