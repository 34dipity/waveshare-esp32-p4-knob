use device_core::time::Micros;
use p4knob_bsp::link::{
    Backoff, Central, Chunk, DELIVERY_LIMIT_US, DISCONNECT_AGAIN_US, Delivery, Dropping, LinkLevel,
    LinkWatch, Outcome,
};

const FIRST_CENTRAL: [u8; 6] = [0xc0, 0x11, 0x22, 0x33, 0x44, 0x55];
const SECOND_CENTRAL: [u8; 6] = [0xd0, 0x66, 0x77, 0x88, 0x99, 0xaa];

#[test]
fn a_connection_without_a_security_event_names_its_central_for_a_disconnect() {
    let mut central = Central::new();
    assert_eq!(central.address(), None, "no central before a connection");
    central.connect(FIRST_CENTRAL);
    assert_eq!(
        central.address(),
        Some(FIRST_CENTRAL),
        "a disconnect reaches a central that never secured the link"
    );
    assert_eq!(Central::default(), Central::new());
}

#[test]
fn a_connection_while_a_central_holds_the_link_keeps_that_central() {
    let mut central = Central::new();
    central.connect(FIRST_CENTRAL);
    central.connect(SECOND_CENTRAL);
    assert_eq!(
        central.address(),
        Some(FIRST_CENTRAL),
        "the input profile serves the first central and ignores the second"
    );
}

#[test]
fn a_loss_forgets_the_central_and_a_later_connection_names_its_own() {
    let mut central = Central::new();
    central.connect(FIRST_CENTRAL);
    central.lose();
    assert_eq!(
        central.address(),
        None,
        "a loss leaves no central to address"
    );
    central.connect(SECOND_CENTRAL);
    assert_eq!(central.address(), Some(SECOND_CENTRAL));
}

#[test]
fn a_central_that_left_before_the_look_met_the_advertising_while_the_profile_holds_its_connection()
{
    let mut central = Central::new();
    assert!(
        !central.met(false),
        "no central and no untaken connection met the advertising"
    );
    central.connect(FIRST_CENTRAL);
    assert!(central.met(false), "a central that holds the link met it");
    central.lose();
    assert!(
        central.met(true),
        "the connection of a central that left during the wait still waits in the profile"
    );
    assert!(
        !central.met(false),
        "the core took the connection of a central that left"
    );
}

#[test]
fn a_central_that_stays_after_a_disconnect_meets_another_ask_each_second() {
    let mut dropping = Dropping::new();
    dropping.ask(FIRST_CENTRAL, Micros(5_000));
    assert_eq!(
        dropping.due(Some(FIRST_CENTRAL), Micros(5_000 + DISCONNECT_AGAIN_US - 1)),
        None,
        "the first ask gets a second to reach the controller"
    );
    assert_eq!(
        dropping.due(Some(FIRST_CENTRAL), Micros(5_000 + DISCONNECT_AGAIN_US)),
        Some(FIRST_CENTRAL),
        "a central that stayed a second meets another ask"
    );
    assert_eq!(
        dropping.due(
            Some(FIRST_CENTRAL),
            Micros(5_000 + DISCONNECT_AGAIN_US + DISCONNECT_AGAIN_US / 2)
        ),
        None,
        "the second ask counts from its own instant"
    );
    assert_eq!(
        dropping.due(Some(FIRST_CENTRAL), Micros(5_000 + 2 * DISCONNECT_AGAIN_US)),
        Some(FIRST_CENTRAL),
        "the asks go on while the central stays"
    );
}

#[test]
fn a_loss_or_another_central_ends_the_asks_to_drop_a_central() {
    let mut dropping = Dropping::new();
    dropping.ask(FIRST_CENTRAL, Micros(0));
    assert_eq!(dropping.due(None, Micros(DISCONNECT_AGAIN_US)), None);
    assert_eq!(
        dropping.due(Some(FIRST_CENTRAL), Micros(3 * DISCONNECT_AGAIN_US)),
        None,
        "a loss ended the asks, so the same address that connects again stays"
    );
    dropping.ask(FIRST_CENTRAL, Micros(0));
    assert_eq!(
        dropping.due(Some(SECOND_CENTRAL), Micros(DISCONNECT_AGAIN_US)),
        None,
        "another central holds a link of its own"
    );
    assert_eq!(
        dropping.due(Some(FIRST_CENTRAL), Micros(3 * DISCONNECT_AGAIN_US)),
        None
    );
}

#[test]
fn no_ask_or_a_clock_that_stepped_back_asks_nothing() {
    let mut dropping = Dropping::default();
    assert_eq!(dropping, Dropping::new());
    assert_eq!(
        dropping.due(Some(FIRST_CENTRAL), Micros(u64::MAX)),
        None,
        "a central that no ask named stays"
    );
    dropping.ask(FIRST_CENTRAL, Micros(9 * DISCONNECT_AGAIN_US));
    assert_eq!(
        dropping.due(Some(FIRST_CENTRAL), Micros(DISCONNECT_AGAIN_US)),
        None,
        "an instant before the ask counts as no wait"
    );
    assert_eq!(
        dropping.due(Some(FIRST_CENTRAL), Micros(10 * DISCONNECT_AGAIN_US)),
        Some(FIRST_CENTRAL)
    );
}

fn changes(watch: &mut LinkWatch, ready: bool, downs: u32) -> Vec<bool> {
    let mut seen = Vec::new();
    for _ in 0..8 {
        match watch.change(ready, downs) {
            Some(up) => seen.push(up),
            None => return seen,
        }
    }
    seen
}

#[test]
fn a_ready_port_brings_the_link_up_once() {
    let mut watch = LinkWatch::new();
    assert!(!watch.up());
    assert_eq!(changes(&mut watch, false, 0), []);
    assert_eq!(changes(&mut watch, true, 0), [true]);
    assert!(watch.up());
    assert_eq!(changes(&mut watch, true, 0), [], "an up repeated");
    assert_eq!(changes(&mut watch, false, 1), [false]);
    assert_eq!(changes(&mut watch, false, 1), [], "a down repeated");
    assert_eq!(watch, {
        let mut down = LinkWatch::new();
        let _ = changes(&mut down, true, 0);
        let _ = changes(&mut down, false, 1);
        down
    });
    assert_eq!(LinkWatch::default(), LinkWatch::new());
}

#[test]
fn a_departure_and_a_return_between_two_reads_show_as_a_down_and_an_up() {
    let mut watch = LinkWatch::new();
    assert_eq!(changes(&mut watch, true, 0), [true]);
    assert_eq!(changes(&mut watch, true, 1), [false, true]);
    assert_eq!(watch.downs(), 1);
    assert_eq!(changes(&mut watch, true, 3), [false, true]);
    assert_eq!(watch.downs(), 3);
    assert_eq!(changes(&mut watch, true, 3), []);
    assert_eq!(
        changes(&mut watch, true, u32::MAX),
        [false, true],
        "the count may wrap"
    );
    assert_eq!(watch.downs(), u32::MAX);
    assert_eq!(changes(&mut watch, true, 0), [false, true]);
    assert_eq!(watch.downs(), 0);
}

#[test]
fn a_port_that_goes_down_without_a_count_still_shows_a_down() {
    let mut watch = LinkWatch::new();
    assert_eq!(changes(&mut watch, true, 5), [true]);
    assert_eq!(changes(&mut watch, false, 5), [false]);
    assert_eq!(changes(&mut watch, true, 5), [true]);
}

#[test]
fn a_lost_report_shows_a_down_on_a_link_that_is_up() {
    let mut watch = LinkWatch::new();
    assert_eq!(changes(&mut watch, true, 0), [true]);
    watch.lose();
    assert_eq!(changes(&mut watch, true, 0), [false, true]);
    assert_eq!(changes(&mut watch, true, 0), []);

    let mut down = LinkWatch::new();
    down.lose();
    assert_eq!(
        changes(&mut down, false, 0),
        [],
        "a lost report on a link that is down showed a change"
    );
    assert_eq!(changes(&mut down, true, 0), [true]);
    assert_eq!(
        changes(&mut down, true, 0),
        [],
        "the loss outlived its down"
    );
}

#[test]
fn a_delivery_ends_with_a_taken_report_or_a_loss() {
    let delivery = Delivery::new(10, 3, 1);
    assert_eq!(delivery.outcome(true, 10, 3, 1, 0), Outcome::Pending);
    assert_eq!(delivery.outcome(true, 11, 3, 1, 0), Outcome::Taken);
    assert_eq!(
        delivery.outcome(true, 10, 4, 1, 0),
        Outcome::Lost,
        "a link that went down before the host took the report"
    );
    assert_eq!(
        delivery.outcome(true, 10, 3, 2, 0),
        Outcome::Lost,
        "a report that the bus failed"
    );
    assert_eq!(
        delivery.outcome(true, 11, 4, 1, 0),
        Outcome::Taken,
        "a report that the host took before the link went down"
    );
    assert_eq!(
        Delivery::new(u32::MAX, 0, 0).outcome(true, 0, 0, 0, 0),
        Outcome::Taken,
        "the count may wrap"
    );
}

#[test]
fn a_delivery_to_a_port_that_stopped_being_ready_counts_as_lost() {
    let delivery = Delivery::new(10, 3, 1);
    assert_eq!(
        delivery.outcome(false, 10, 3, 1, 0),
        Outcome::Lost,
        "a bus reset that dropped the report without a count"
    );
    assert_eq!(
        delivery.outcome(false, 11, 3, 1, 0),
        Outcome::Taken,
        "a report that the host took before the port stopped being ready"
    );
}

#[test]
fn a_port_that_reports_levels_counts_each_fall_as_a_down() {
    let mut level = LinkLevel::new();
    assert_eq!((level.up(), level.downs()), (false, 0));
    level.take(false);
    assert_eq!(
        (level.up(), level.downs()),
        (false, 0),
        "a down before any up"
    );
    level.take(true);
    assert_eq!((level.up(), level.downs()), (true, 0));
    level.take(true);
    assert_eq!((level.up(), level.downs()), (true, 0), "an up repeated");
    level.take(false);
    assert_eq!((level.up(), level.downs()), (false, 1));
    level.take(false);
    assert_eq!((level.up(), level.downs()), (false, 1), "a down repeated");
    level.take(true);
    assert_eq!((level.up(), level.downs()), (true, 1));
    assert_eq!(LinkLevel::default(), LinkLevel::new());
}

#[test]
fn a_watch_over_reported_levels_shows_a_quick_return_and_a_lost_report() {
    let mut level = LinkLevel::new();
    let mut watch = LinkWatch::new();
    level.take(true);
    assert_eq!(changes(&mut watch, level.up(), level.downs()), [true]);
    level.take(false);
    level.take(true);
    assert_eq!(
        changes(&mut watch, level.up(), level.downs()),
        [false, true],
        "a departure and a return between two reads"
    );
    watch.lose();
    assert_eq!(
        changes(&mut watch, level.up(), level.downs()),
        [false, true],
        "a lost report on a port that still holds the link"
    );
    level.take(false);
    assert_eq!(changes(&mut watch, level.up(), level.downs()), [false]);
}

#[test]
fn a_chunk_passes_for_its_program_and_drops_after_that_program_left() {
    assert_eq!(Chunk::sort(4, 4, 4), Chunk::Current);
    assert_eq!(
        Chunk::sort(4, 4, 5),
        Chunk::Stale,
        "a departure invalidates unread bytes even before the reader sees the loss"
    );
    assert_eq!(
        Chunk::sort(4, 5, 5),
        Chunk::Later,
        "a chunk of the present program before the reader saw the departure"
    );
    assert_eq!(
        Chunk::sort(5, 4, 5),
        Chunk::Stale,
        "a chunk that the departure had yet to empty from the queue"
    );
    assert_eq!(
        Chunk::sort(4, 5, 6),
        Chunk::Stale,
        "a chunk of a program that came and left between two looks"
    );
    assert_eq!(
        Chunk::sort(u32::MAX, 0, 0),
        Chunk::Later,
        "the count may wrap"
    );
    assert_eq!(Chunk::sort(u32::MAX, u32::MAX, 0), Chunk::Stale);
}

#[test]
fn a_report_that_the_host_doesnt_take_within_the_limit_counts_as_lost() {
    let delivery = Delivery::new(10, 3, 1);
    assert_eq!(
        delivery.outcome(true, 10, 3, 1, DELIVERY_LIMIT_US - 1),
        Outcome::Pending
    );
    assert_eq!(
        delivery.outcome(true, 10, 3, 1, DELIVERY_LIMIT_US),
        Outcome::Lost,
        "a host that never polls the input endpoint"
    );
    assert_eq!(
        delivery.outcome(true, 11, 3, 1, DELIVERY_LIMIT_US),
        Outcome::Taken,
        "a report that the host took by the limit"
    );
}

#[test]
fn a_quiet_port_doubles_the_wait_from_the_shortest_to_the_longest() {
    let mut backoff = Backoff::new();
    let waits: Vec<u64> = (0..7).map(|_| backoff.quiet()).collect();
    assert_eq!(
        waits,
        [500, 1_000, 2_000, 4_000, 8_000, 8_000, 8_000],
        "{waits:?}"
    );
    assert_eq!((Backoff::SHORTEST_US, Backoff::LONGEST_US), (500, 8_000));
}

#[test]
fn a_change_on_the_port_starts_the_waits_from_the_shortest_again() {
    let mut backoff = Backoff::new();
    for _ in 0..5 {
        backoff.quiet();
    }
    backoff.found();
    assert_eq!(backoff.quiet(), Backoff::SHORTEST_US);
    assert_eq!(backoff.quiet(), 2 * Backoff::SHORTEST_US);
    assert_eq!(Backoff::default(), Backoff::new());
}
