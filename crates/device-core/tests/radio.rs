use device_core::{
    radio::{
        Advertisement, Hosts, Peer, RECORD_CAPACITY, Radio, RadioAsk, RadioEvent, Slot, address,
        decode, encode,
    },
    record::RecordFault,
    settings::RadioHost,
};

const CHIP: [u8; 6] = [0x10, 0x20, 0x30, 0x40, 0x50, 0x60];
const MAC_A: Peer = Peer {
    random: false,
    address: [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5],
};
const MAC_B: Peer = Peer {
    random: true,
    address: [0xD0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5],
};

fn asks(radio: &mut Radio, event: RadioEvent) -> Vec<RadioAsk> {
    radio.take(event).as_slice().to_vec()
}

fn bonded(host: RadioHost, count: u8, peer: Peer) -> Hosts {
    let mut hosts = Hosts::default();
    if let Some(slot) = hosts.slots.get_mut(usize::from(host.number() - 1)) {
        *slot = Slot {
            count,
            peer: Some(peer),
        };
    }
    hosts
}

const fn advertised(host: RadioHost, count: u8, discoverable: bool) -> Advertisement {
    Advertisement {
        address: address(CHIP, host, count),
        discoverable,
    }
}

#[test]
fn each_slot_and_count_advertises_its_own_static_random_address() {
    let mut seen = Vec::new();
    for host in RadioHost::ALL {
        for count in [0, 1, 2, 255] {
            let chosen = address(CHIP, host, count);
            assert_eq!(
                chosen[0] & 0xC0,
                0xC0,
                "the two highest bits mark a static address"
            );
            assert_eq!(
                chosen,
                address(CHIP, host, count),
                "the address follows its inputs"
            );
            assert!(
                !seen.contains(&chosen),
                "{host:?} {count} repeats an address"
            );
            seen.push(chosen);
        }
    }
    for chip in [[0; 6], [0xFF; 6], [0, 0, 0, 1, 0, 0]] {
        let chosen = address(chip, RadioHost::First, 0);
        let random = (u64::from(chosen[0] & 0x3F) << 40)
            | chosen
                .iter()
                .skip(1)
                .fold(0, |bits, byte| (bits << 8) | u64::from(*byte));
        assert!(
            random != 0 && random != (1 << 46) - 1,
            "the random part of {chosen:02x?} is neither all zeros nor all ones"
        );
    }
}

#[test]
fn each_slot_and_count_keeps_the_address_that_its_hosts_bonded() {
    for (chip, host, count, kept) in [
        (
            CHIP,
            RadioHost::Second,
            3,
            [0xD0, 0x20, 0x30, 0x42, 0x53, 0x60],
        ),
        (
            [0xFF, 0x00, 0x7E, 0x43, 0x0F, 0x81],
            RadioHost::Third,
            5,
            [0xFF, 0x00, 0x7E, 0x40, 0x0A, 0x81],
        ),
        (
            [0x00, 0x00, 0x00, 0x01, 0x00, 0x00],
            RadioHost::First,
            0,
            [0xC0, 0x00, 0x00, 0x00, 0x00, 0x01],
        ),
        (
            [0x00, 0x00, 0x00, 0x01, 0x00, 0x60],
            RadioHost::First,
            0,
            [0xC0, 0x00, 0x00, 0x00, 0x00, 0x60],
        ),
        (
            [0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0xFF],
            RadioHost::First,
            0,
            [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE],
        ),
        (
            [0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0x60],
            RadioHost::First,
            0,
            [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x60],
        ),
    ] {
        assert_eq!(
            address(chip, host, count),
            kept,
            "{chip:02x?} {host:?} {count}"
        );
    }
}

#[test]
fn the_record_of_the_hosts_keeps_each_slot_and_refuses_damage() {
    let mut hosts = bonded(RadioHost::Second, 7, MAC_B);
    if let Some(slot) = hosts.slots.first_mut() {
        *slot = Slot {
            count: 3,
            peer: Some(MAC_A),
        };
    }
    let mut record = [0; RECORD_CAPACITY];
    let length = encode(&hosts, &mut record);
    assert_eq!(length, Ok(RECORD_CAPACITY));
    assert_eq!(decode(&record), Ok(hosts));
    let mut damaged = record;
    if let Some(byte) = damaged.get_mut(8) {
        *byte ^= 0x01;
    }
    assert_eq!(decode(&damaged), Err(RecordFault::Checksum));
    assert_eq!(
        decode(record.get(..RECORD_CAPACITY - 1).unwrap_or_default()),
        Err(RecordFault::Truncated)
    );
}

#[test]
fn a_first_host_pairs_with_an_empty_slot_and_the_slot_then_keeps_it() {
    let mut radio = Radio::new(CHIP, Hosts::default(), RadioHost::First);
    assert_eq!(
        radio.advertisement(),
        advertised(RadioHost::First, 0, true),
        "an empty slot lets hosts find it"
    );
    assert_eq!(asks(&mut radio, RadioEvent::Connected), []);
    assert_eq!(
        asks(&mut radio, RadioEvent::SecurityRequest),
        [RadioAsk::Accept(true)]
    );
    let kept = bonded(RadioHost::First, 0, MAC_A);
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_A)),
        [RadioAsk::Keep(kept), RadioAsk::Link(true)]
    );
    assert_eq!(radio.hosts(), kept);
    assert_eq!(
        radio.advertisement(),
        advertised(RadioHost::First, 0, false),
        "a bonded slot hides from hosts that look for a new device"
    );
}

#[test]
fn a_bonded_slot_refuses_a_pairing_and_a_stranger() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 2, MAC_A), RadioHost::First);
    assert_eq!(asks(&mut radio, RadioEvent::Connected), []);
    assert_eq!(
        asks(&mut radio, RadioEvent::SecurityRequest),
        [RadioAsk::Accept(false)]
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_B)),
        [RadioAsk::Disconnect],
        "a peer of another bond leaves the slot"
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_A)),
        [],
        "the link that the radio drops secures nothing"
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::Disconnected),
        [RadioAsk::Advertise(advertised(RadioHost::First, 2, false))]
    );
    assert_eq!(asks(&mut radio, RadioEvent::Connected), []);
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_A)),
        [RadioAsk::Link(true)],
        "the peer of the bond secures its own link"
    );
}

#[test]
fn a_pairing_advertises_the_next_count_and_keeps_the_earlier_bond_until_a_new_host_bonds() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 2, MAC_A), RadioHost::First);
    assert_eq!(
        asks(&mut radio, RadioEvent::Pair),
        [RadioAsk::Advertise(advertised(RadioHost::First, 3, true))]
    );
    assert_eq!(radio.hosts(), bonded(RadioHost::First, 2, MAC_A));
    assert_eq!(
        asks(&mut radio, RadioEvent::SecurityRequest),
        [RadioAsk::Accept(true)]
    );
    let kept = bonded(RadioHost::First, 3, MAC_B);
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_B)),
        [
            RadioAsk::Forget(MAC_A),
            RadioAsk::Keep(kept),
            RadioAsk::Link(true)
        ]
    );
    assert_eq!(
        radio.advertisement(),
        advertised(RadioHost::First, 3, false)
    );
}

#[test]
fn a_choice_of_the_same_host_ends_a_pairing_and_keeps_the_earlier_bond() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 2, MAC_A), RadioHost::First);
    asks(&mut radio, RadioEvent::Pair);
    assert_eq!(
        asks(&mut radio, RadioEvent::Choose(RadioHost::First)),
        [RadioAsk::Advertise(advertised(RadioHost::First, 2, false))]
    );
    assert_eq!(radio.hosts(), bonded(RadioHost::First, 2, MAC_A));
    assert_eq!(
        asks(&mut radio, RadioEvent::Choose(RadioHost::First)),
        [],
        "the chosen host without a pairing changes nothing"
    );
}

#[test]
fn a_choice_drops_the_link_first_and_advertises_the_next_host_after_the_loss() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 0, MAC_A), RadioHost::First);
    asks(&mut radio, RadioEvent::Connected);
    asks(&mut radio, RadioEvent::Secured(MAC_A));
    assert_eq!(
        asks(&mut radio, RadioEvent::Choose(RadioHost::Second)),
        [RadioAsk::Link(false), RadioAsk::Disconnect]
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::Disconnected),
        [RadioAsk::Advertise(advertised(RadioHost::Second, 0, true))],
        "the loss that the choice asked for reports no second loss"
    );
}

#[test]
fn a_lost_link_reports_the_loss_and_advertises_the_chosen_host_again() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 0, MAC_A), RadioHost::First);
    asks(&mut radio, RadioEvent::Connected);
    asks(&mut radio, RadioEvent::Secured(MAC_A));
    assert_eq!(
        asks(&mut radio, RadioEvent::Disconnected),
        [
            RadioAsk::Link(false),
            RadioAsk::Advertise(advertised(RadioHost::First, 0, false))
        ]
    );
}

#[test]
fn a_peer_that_bonds_a_second_slot_leaves_its_first_one() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 4, MAC_A), RadioHost::Second);
    asks(&mut radio, RadioEvent::Connected);
    let mut moved = bonded(RadioHost::Second, 0, MAC_A);
    if let Some(slot) = moved.slots.first_mut() {
        slot.count = 4;
    }
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_A)),
        [RadioAsk::Keep(moved), RadioAsk::Link(true)],
        "the stack keeps one bond for each peer, so the first slot loses its peer and nothing forgets the bond"
    );
}

#[test]
fn a_pairing_with_the_same_peer_forgets_no_bond() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 1, MAC_A), RadioHost::First);
    asks(&mut radio, RadioEvent::Pair);
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_A)),
        [
            RadioAsk::Keep(bonded(RadioHost::First, 2, MAC_A)),
            RadioAsk::Link(true)
        ]
    );
}

#[test]
fn a_link_that_a_pairing_asked_to_drop_secures_nothing() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 2, MAC_A), RadioHost::First);
    asks(&mut radio, RadioEvent::Choose(RadioHost::First));
    asks(&mut radio, RadioEvent::Connected);
    assert_eq!(
        asks(&mut radio, RadioEvent::Pair),
        [RadioAsk::Disconnect],
        "the pairing drops the central whose stored key hasn't secured the link yet"
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_A)),
        [],
        "the stored key completes before the loss and bonds nothing"
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::SecurityRequest),
        [RadioAsk::Accept(false)]
    );
    assert_eq!(radio.hosts(), bonded(RadioHost::First, 2, MAC_A));
    assert_eq!(
        asks(&mut radio, RadioEvent::Disconnected),
        [RadioAsk::Advertise(advertised(RadioHost::First, 3, true))]
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::Connected),
        [],
        "the next central meets the pairing"
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_B)),
        [
            RadioAsk::Forget(MAC_A),
            RadioAsk::Keep(bonded(RadioHost::First, 3, MAC_B)),
            RadioAsk::Link(true)
        ]
    );
}

#[test]
fn a_central_that_met_an_earlier_advertising_is_dropped_before_the_moved_slot_advertises() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 2, MAC_A), RadioHost::First);
    asks(&mut radio, RadioEvent::Choose(RadioHost::First));
    assert_eq!(
        asks(&mut radio, RadioEvent::Choose(RadioHost::Second)),
        [RadioAsk::Advertise(advertised(RadioHost::Second, 0, true))]
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::StaleCentral),
        [RadioAsk::Disconnect],
        "the host of the first slot connected before the stop of its advertising"
    );
    assert_eq!(asks(&mut radio, RadioEvent::Connected), []);
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_A)),
        [],
        "the empty slot takes no bond from the dropped link"
    );
    assert_eq!(radio.hosts(), bonded(RadioHost::First, 2, MAC_A));
    assert_eq!(
        asks(&mut radio, RadioEvent::Disconnected),
        [RadioAsk::Advertise(advertised(RadioHost::Second, 0, true))]
    );
}

#[test]
fn an_unsecured_event_without_a_link_leaves_the_next_link_to_secure() {
    let mut radio = Radio::new(CHIP, bonded(RadioHost::First, 0, MAC_A), RadioHost::First);
    asks(&mut radio, RadioEvent::Choose(RadioHost::First));
    asks(&mut radio, RadioEvent::Connected);
    asks(&mut radio, RadioEvent::Disconnected);
    assert_eq!(
        asks(&mut radio, RadioEvent::Unsecured),
        [],
        "the security of the lost link failed after its loss"
    );
    asks(&mut radio, RadioEvent::Connected);
    assert_eq!(
        asks(&mut radio, RadioEvent::Secured(MAC_A)),
        [RadioAsk::Link(true)]
    );
}

#[test]
fn a_failed_security_drops_the_link() {
    let mut radio = Radio::new(CHIP, Hosts::default(), RadioHost::First);
    asks(&mut radio, RadioEvent::Connected);
    assert_eq!(
        asks(&mut radio, RadioEvent::Unsecured),
        [RadioAsk::Disconnect]
    );
}

#[test]
fn the_first_choice_advertises_its_slot_even_for_the_slot_that_the_radio_started_with() {
    let mut radio = Radio::new(CHIP, Hosts::default(), RadioHost::First);
    assert_eq!(
        asks(&mut radio, RadioEvent::Choose(RadioHost::First)),
        [RadioAsk::Advertise(advertised(RadioHost::First, 0, true))],
        "the radio advertises nothing until the first choice"
    );
    assert_eq!(
        asks(&mut radio, RadioEvent::Choose(RadioHost::First)),
        [],
        "a later choice of the chosen host changes nothing"
    );
}
