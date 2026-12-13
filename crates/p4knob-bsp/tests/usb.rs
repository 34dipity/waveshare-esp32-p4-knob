use p4knob_bsp::usb::{Event::*, Usb};

#[test]
fn configuration_counts_a_down_before_exposing_the_link() {
    let mut bus = Usb::default();
    assert!(!bus.ready());
    for epoch in 1..=3 {
        bus.event(Configured);
        assert!(bus.ready());
        assert_eq!(bus.counts().downs, epoch);
        bus.event(Reset);
        assert!(!bus.ready());
        bus.event(Resume);
        assert!(!bus.ready());
    }
}

const KICK: [[u8; 4]; 2] = [[9, 0x99, 36, 100], [8, 0x89, 36, 64]];

#[test]
fn a_note_pair_leaves_in_order() {
    let mut bus = connected();
    assert!(bus.queue_midi(&KICK, 1));
    assert_eq!(bus.midi_packets(), KICK);
    bus.midi_written(1, 2);
    assert!(bus.midi_packets().is_empty());
    assert_eq!(bus.midi_dropped(), 0);
}

#[test]
fn the_instrument_interface_requires_a_host() {
    let mut bus = Usb::default();
    assert!(!bus.queue_midi(&KICK, 0));
    bus.event(Configured);
    bus.event(Suspend);
    assert!(!bus.queue_midi(&KICK, 2));
    bus.event(Detached);
    assert!(!bus.queue_midi(&KICK, 3));
    assert_eq!(bus.midi_dropped(), 3);
}

#[test]
fn the_instrument_queue_refuses_malformed_and_excess_sets() {
    let mut bus = connected();
    assert!(!bus.queue_midi(&[], 1));
    assert!(!bus.queue_midi(&[[0; 4]; 3], 1));
    for _ in 0..16 {
        assert!(bus.queue_midi(&KICK, 1));
    }
    assert!(!bus.queue_midi(&KICK, 1));
}

#[test]
fn suspension_counts_every_queued_set_as_dropped() {
    let mut bus = connected();
    for _ in 0..3 {
        assert!(bus.queue_midi(&KICK, 1));
    }
    bus.event(Suspend);
    assert_eq!(bus.midi_dropped(), 3);
    assert!(bus.midi_packets().is_empty());
}

#[test]
fn a_full_instrument_queue_counts_the_dropped_set() {
    let mut bus = connected();
    for _ in 0..16 {
        assert!(bus.queue_midi(&KICK, 1));
    }
    assert!(!bus.queue_midi(&KICK, 1));
    assert_eq!(bus.midi_dropped(), 1);
    assert_eq!(bus.midi_packets(), KICK);
}

#[test]
fn an_abandoned_held_report_cannot_leave() {
    let mut bus = connected();
    let old = queued(&mut bus, 2);
    bus.abandon();
    assert!(bus.offer().is_none());
    bus.armed(old);
    bus.complete(old, true);
    assert_eq!(bus.counts().taken, 0);
}

#[test]
fn clearing_a_halt_releases_the_endpoint_for_the_next_report() {
    let mut bus = connected();
    let first = queued(&mut bus, 2);
    bus.armed(first);
    bus.abandon();
    let next = queued(&mut bus, 3);
    assert_ne!(first, next);
    assert!(bus.ready());
    assert_eq!(bus.counts().failed, 0);
}

#[test]
fn a_refusal_cannot_assign_the_previous_completion_to_the_held_report() {
    let mut bus = connected();
    let old = queued(&mut bus, 2);
    bus.armed(old);
    bus.abandon();
    let held = queued(&mut bus, 2);
    bus.complete(old, true);
    assert_eq!(bus.counts().taken, 0);
    assert_eq!(bus.offer().map(|tx| tx.token), Some(held));
}

#[test]
fn a_late_completion_of_an_abandoned_report_counts_nowhere() {
    let mut bus = connected();
    let first = queued(&mut bus, 2);
    bus.armed(first);
    bus.abandon();
    let second = queued(&mut bus, 2);
    bus.armed(second);
    bus.complete(first, true);
    bus.complete(first, false);
    assert_eq!(bus.counts().taken, 0);
    assert_eq!(bus.counts().failed, 0);
    bus.complete(second, true);
    assert_eq!(bus.counts().taken, 1);
}

#[test]
fn abandonment_keeps_the_queue_available_behind_a_busy_endpoint() {
    let mut bus = connected();
    let first = queued(&mut bus, 2);
    bus.armed(first);
    for _ in 0..32 {
        assert!(bus.queue_report(2, &[1, 0], 1));
        bus.abandon();
    }
    bus.complete(first, true);
    assert_eq!(bus.counts().taken, 0);
    assert!(bus.offer().is_none());
    queued(&mut bus, 2);
}

#[test]
fn a_refusal_holds_the_report_until_the_bus_takes_it() {
    let mut bus = connected();
    let token = queued(&mut bus, 2);
    for _ in 0..5 {
        assert_eq!(bus.offer().map(|tx| tx.token), Some(token));
    }
    bus.armed(token);
    assert!(bus.offer().is_none());
    bus.complete(token, true);
    assert_eq!(bus.counts().taken, 1);
}

#[test]
fn a_refusal_preserves_readiness_and_the_delivery_counters() {
    let mut bus = connected();
    let before = bus.counts();
    queued(&mut bus, 2);
    assert!(bus.ready());
    assert_eq!(bus.counts(), before);
}

#[test]
fn a_reset_cancels_a_refused_report_without_counting_a_second_loss() {
    let mut bus = connected();
    let token = queued(&mut bus, 2);
    bus.event(Reset);
    bus.armed(token);
    bus.event(Configured);
    assert!(bus.offer().is_none());
    assert_eq!(bus.counts().downs, 2);
    assert_eq!(bus.counts().failed, 0);
}

#[test]
fn a_report_behind_a_held_report_waits_its_turn() {
    let mut bus = connected();
    let first = queued(&mut bus, 2);
    assert!(bus.queue_report(3, &[0; 5], 1));
    assert_eq!(bus.offer().map(|tx| tx.token), Some(first));
    bus.armed(first);
    assert!(bus.offer().is_none());
    bus.complete(first, true);
    assert_eq!(bus.offer().map(|tx| tx.packet()[0]), Some(3));
}

#[test]
fn an_oversize_report_never_enters_the_queue() {
    let mut bus = connected();
    assert!(!bus.queue_report(1, &[0; 9], 1));
    assert!(bus.offer().is_none());
    for _ in 0..16 {
        assert!(bus.queue_report(1, &[0; 8], 1));
    }
    assert!(!bus.queue_report(1, &[0; 8], 1));
}

#[test]
fn suspend_invalidates_the_link_and_reset_prevents_a_false_resume() {
    let mut bus = Usb::default();
    bus.event(Configured);
    bus.event(Suspend);
    assert!(!bus.ready());
    assert_eq!(bus.counts().downs, 2);
    bus.event(Resume);
    assert!(bus.ready());
    assert_eq!(bus.counts().downs, 2);
    bus.event(Suspend);
    bus.event(Reset);
    bus.event(Resume);
    assert!(!bus.ready());
    bus.event(Configured);
    bus.event(Detached);
    assert!(!bus.ready());
    assert_eq!(bus.counts().downs, 5);
}

fn connected() -> Usb {
    let mut bus = Usb::default();
    bus.event(Configured);
    bus
}

#[test]
fn a_current_report_leaves_once_and_waits_for_a_host_completion() {
    let mut bus = connected();
    assert!(bus.queue_report(2, &[1, 0], 1));
    let Some(report) = bus.offer() else {
        unreachable!()
    };
    assert_eq!(report.packet(), &[2, 1, 0]);
    bus.armed(report.token);
    assert_eq!(bus.offer(), None);
    assert_eq!(bus.counts().taken, 0);
    bus.complete(report.token, true);
    bus.complete(report.token, true);
    assert_eq!(bus.counts().taken, 1);
    assert_eq!(bus.counts().failed, 0);
}

#[test]
fn a_failed_transfer_counts_once_and_never_as_delivered() {
    let mut bus = connected();
    assert!(bus.queue_report(1, &[0; 8], 1));
    let Some(report) = bus.offer() else {
        unreachable!()
    };
    bus.armed(report.token);
    bus.complete(report.token, false);
    bus.complete(report.token, false);
    assert_eq!(bus.counts().failed, 1);
    assert_eq!(bus.counts().taken, 0);
}

fn queued(bus: &mut Usb, id: u8) -> u32 {
    assert!(bus.queue_report(id, &[1, 0], bus.counts().downs));
    let Some(report) = bus.offer() else {
        unreachable!()
    };
    report.token
}

#[test]
fn a_departure_empties_a_queued_report() {
    let mut bus = connected();
    queued(&mut bus, 2);
    bus.event(Detached);
    bus.event(Configured);
    assert!(bus.offer().is_none());
    assert_eq!(bus.counts().downs, 3);
}

#[test]
fn a_report_from_a_departed_host_cannot_enter_without_a_host() {
    let mut bus = connected();
    bus.event(Detached);
    assert!(!bus.queue_report(2, &[1, 0], 1));
    assert!(!bus.queue_report(2, &[1, 0], 2));
}

#[test]
fn a_report_from_before_a_suspend_never_leaves_after_resume() {
    let mut bus = connected();
    queued(&mut bus, 2);
    bus.event(Suspend);
    bus.event(Resume);
    assert!(bus.offer().is_none());
    assert!(!bus.queue_report(2, &[1, 0], 1));
}

#[test]
fn a_late_sender_cannot_queue_a_report_after_a_quick_return() {
    let mut bus = connected();
    bus.event(Detached);
    bus.event(Configured);
    assert!(!bus.queue_report(2, &[1, 0], 1));
    assert!(bus.offer().is_none());
}

#[test]
fn a_current_report_behind_a_stale_one_reaches_the_endpoint() {
    let mut bus = connected();
    queued(&mut bus, 2);
    bus.event(Reset);
    bus.event(Configured);
    queued(&mut bus, 3);
    assert_eq!(bus.offer().map(|tx| tx.packet()[0]), Some(3));
}

#[test]
fn a_bus_reset_cancels_the_endpoint_and_counts_one_loss_on_configuration() {
    let mut bus = connected();
    let old = queued(&mut bus, 2);
    bus.armed(old);
    bus.event(Reset);
    bus.complete(old, true);
    bus.event(Configured);
    assert_eq!(bus.counts().downs, 2);
    assert_eq!(bus.counts().taken, 0);
    assert_eq!(bus.counts().failed, 0);
    assert!(bus.offer().is_none());
}

#[test]
fn late_completions_cannot_acknowledge_a_report_on_another_connection() {
    for loss in [Reset, Detached, Suspend] {
        for success in [false, true] {
            let mut bus = connected();
            let old = queued(&mut bus, 2);
            bus.armed(old);
            bus.event(loss);
            bus.event(if matches!(loss, Suspend) {
                Resume
            } else {
                Configured
            });
            let new = queued(&mut bus, 2);
            bus.armed(new);
            bus.complete(old, success);
            assert_eq!(bus.counts().taken, 0);
            assert_eq!(bus.counts().failed, 0);
            bus.complete(new, true);
            assert_eq!(bus.counts().taken, 1);
        }
    }
}

#[test]
fn a_partial_pair_retries_note_off_before_the_next_note_on() {
    let mut bus = connected();
    assert!(bus.queue_midi(&KICK, 1));
    assert!(bus.queue_midi(&KICK, 1));
    bus.midi_written(1, 1);
    for _ in 0..3 {
        assert_eq!(bus.midi_packets(), &KICK[1..]);
        bus.midi_written(1, 0);
    }
    bus.midi_written(1, 1);
    assert_eq!(bus.midi_packets(), KICK);
    assert_eq!(bus.midi_dropped(), 0);
}

#[test]
fn no_space_for_the_first_packet_drops_the_set() {
    let mut bus = connected();
    assert!(bus.queue_midi(&KICK, 1));
    bus.midi_written(1, 0);
    assert!(bus.midi_packets().is_empty());
    assert_eq!(bus.midi_dropped(), 1);
}

#[test]
fn stale_sets_and_partial_notes_never_cross_a_connection() {
    let mut bus = connected();
    assert!(bus.queue_midi(&KICK, 1));
    bus.midi_written(1, 1);
    bus.event(Reset);
    bus.event(Configured);
    assert!(!bus.queue_midi(&KICK, 1));
    assert!(bus.midi_packets().is_empty());
    assert!(bus.queue_midi(&KICK, 2));
    bus.midi_written(1, 2);
    assert_eq!(bus.midi_packets(), KICK);
}

fn opened() -> Usb {
    let mut bus = connected();
    bus.line(true);
    assert!(bus.serial_open());
    bus
}

#[test]
fn serial_bytes_reach_the_reader_in_order() {
    let mut bus = opened();
    let epoch = bus.departures();
    let frame = core::array::from_fn::<_, 512, _>(|n| n as u8);
    assert!(bus.receive(&frame, epoch));
    for chunk in frame.chunks(64) {
        assert_eq!(bus.read().as_deref(), Some(chunk));
    }
    assert_eq!(bus.read(), None);
}

#[test]
fn departure_discards_unread_bytes_from_the_previous_program() {
    let mut bus = opened();
    let epoch = bus.departures();
    assert!(bus.receive(b"half", epoch));
    bus.line(false);
    bus.line(false);
    assert_eq!(bus.departures(), epoch + 1);
    assert!(!bus.serial_open());
    bus.line(true);
    assert!(!bus.receive(b"rest", epoch));
    assert_eq!(bus.read(), None);
}

#[test]
fn a_queued_chunk_cannot_reach_the_bus_after_departure() {
    let mut bus = opened();
    assert!(bus.write(b"old", bus.departures()));
    bus.line(false);
    bus.line(true);
    assert!(bus.outgoing().is_none());
}

#[test]
fn a_reply_to_the_previous_program_is_refused() {
    let mut bus = opened();
    let epoch = bus.departures();
    bus.line(false);
    bus.line(true);
    assert!(!bus.write(b"old", epoch));
    assert!(bus.outgoing().is_none());
}

#[test]
fn a_departure_during_a_write_cannot_consume_the_next_reply() {
    let mut bus = opened();
    let epoch = bus.departures();
    assert!(bus.write(b"old", epoch));
    assert_eq!(bus.outgoing(), Some(&b"old"[..]));
    bus.line(false);
    bus.line(true);
    assert!(bus.write(b"reply", bus.departures()));
    bus.written(epoch);
    assert_eq!(bus.outgoing(), Some(&b"reply"[..]));
}

#[test]
fn a_closed_or_full_serial_queue_refuses_a_whole_frame() {
    let mut bus = connected();
    assert!(!bus.write(b"no program", bus.departures()));
    bus.line(true);
    assert!(!bus.write(&[1; 40 * 64 + 1], bus.departures()));
    assert!(bus.outgoing().is_none());
    assert!(bus.write(&[1; 40 * 64], bus.departures()));
    assert!(!bus.write(&[1], bus.departures()));
    assert!(bus.receive(&[2; 39 * 64], bus.departures()));
    assert!(!bus.receive(&[3; 65], bus.departures()));
    for _ in 0..39 {
        assert_eq!(bus.read().as_deref(), Some(&[2; 64][..]));
    }
    assert!(bus.read().is_none());
}

#[test]
fn a_bus_departure_also_ends_the_serial_session() {
    for event in [Reset, Detached, Suspend, Configured] {
        let mut bus = opened();
        let epoch = bus.departures();
        assert!(bus.receive(b"half", epoch));
        bus.event(event);
        assert_eq!(bus.departures(), epoch + 1);
        assert!(!bus.serial_open());
        assert_eq!(bus.read(), None);
    }
}

#[test]
fn a_serial_reply_reaches_the_present_program_in_order() {
    let mut bus = opened();
    let epoch = bus.departures();
    let frame = core::array::from_fn::<_, 96, _>(|n| n as u8);
    assert!(bus.write(&frame, epoch));
    for part in frame.chunks(64) {
        assert_eq!(bus.outgoing(), Some(part));
        bus.written(epoch);
    }
    assert!(bus.outgoing().is_none());
}

#[test]
fn a_suspended_device_stays_configured_until_reset() {
    let mut bus = connected();
    bus.event(Suspend);
    assert!(bus.mounted());
    assert!(!bus.ready());
    bus.event(Reset);
    assert!(!bus.mounted());
}

#[test]
fn unfinished_transfers_leave_the_device_buffer_before_the_link_is_reused() {
    let mut bus = connected();
    let mut endpoints = Vec::new();
    assert!(bus.discard_pending(|_| unreachable!()));
    bus.event(Line(true));
    bus.event(Line(false));
    bus.event(Line(true));
    assert!(!bus.discard_pending(|endpoint| {
        endpoints.push(endpoint);
        false
    }));
    assert!(bus.discard_pending(|endpoint| {
        endpoints.push(endpoint);
        true
    }));
    assert_eq!(endpoints, [2, 2]);
    assert!(bus.discard_pending(|_| unreachable!()));
    assert!(bus.queue_report(2, &[1, 0], 1));
    let Some(report) = bus.offer() else {
        unreachable!()
    };
    bus.armed(report.token);
    bus.abandon();
    assert!(bus.discard_pending(|endpoint| {
        endpoints.push(endpoint);
        true
    }));
    assert_eq!(endpoints, [2, 2, 3]);
    bus.complete(report.token, true);
    assert_eq!(bus.counts().taken, 0);
    bus.event(Suspend);
    bus.event(Resume);
    assert!(!bus.discard_pending(|endpoint| {
        endpoints.push(endpoint);
        endpoint != 3
    }));
    assert!(bus.discard_pending(|endpoint| {
        endpoints.push(endpoint);
        true
    }));
    assert_eq!(endpoints, [2, 2, 3, 2, 3, 4, 3]);
    bus.event(Suspend);
    bus.event(Reset);
    bus.event(Configured);
    assert!(bus.discard_pending(|_| unreachable!()));
}

#[test]
fn a_packet_is_read_only_when_every_chunk_has_room() {
    for occupied in 0..=40 {
        for length in [0, 1, 63, 64, 65, 511, 512] {
            let mut bus = opened();
            assert!(bus.receive(&[0; 40 * 64][..occupied * 64], bus.departures()));
            let fits = occupied * 64 + length <= 40 * 64;
            assert_eq!(bus.can_receive(length), fits);
            assert_eq!(bus.receive(&[1; 512][..length], bus.departures()), fits);
            if occupied > 0 {
                assert!(bus.read().is_some());
                assert!(bus.can_receive(64));
            }
        }
    }
}

#[test]
fn only_an_open_unblocked_line_has_a_serial_epoch() {
    for end in [Line(false), Suspend, Reset, Detached, Configured] {
        let mut bus = connected();
        assert_eq!(bus.serial_epoch(false), None);
        bus.line(true);
        let before = bus.departures();
        assert_eq!(bus.serial_epoch(false), Some(before));
        assert_eq!(bus.serial_epoch(true), None);
        assert_eq!(bus.serial_epoch(false), Some(before));
        bus.event(end);
        assert_eq!(bus.serial_epoch(false), None);
        assert_eq!(bus.serial_epoch(true), None);
        if end == Suspend {
            bus.event(Resume);
        } else if !bus.ready() {
            bus.event(Configured);
        }
        assert_eq!(bus.serial_epoch(false), None);
        bus.line(true);
        assert_eq!(bus.serial_epoch(false), Some(before + 1));
        assert_eq!(bus.serial_epoch(true), None);
    }
}
