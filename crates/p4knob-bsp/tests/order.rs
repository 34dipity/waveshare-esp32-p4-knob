use p4knob_bsp::order::{Held, Offer, Placed};

struct Queue {
    items: Vec<u32>,
    room: usize,
    ended: bool,
}

impl Queue {
    fn full() -> Self {
        Self {
            items: Vec::from([1]),
            room: 1,
            ended: false,
        }
    }

    fn offer(&mut self, order: u32) -> Offer<u32> {
        if self.ended {
            Offer::Gone
        } else if self.items.len() < self.room {
            self.items.push(order);
            Offer::Taken
        } else {
            Offer::Full(order)
        }
    }
}

#[test]
fn a_control_order_that_a_full_queue_refused_waits_for_the_next_offer() {
    let mut queue = Queue::full();
    let mut held = Held::new();
    assert_eq!(held.order(2, |order| queue.offer(order)), Placed::Held);
    assert!(held.holds());
    assert_eq!(
        held.retry(|order| queue.offer(order)),
        Some(Placed::Held),
        "a queue that stays full"
    );
    queue.items.clear();
    assert_eq!(held.retry(|order| queue.offer(order)), Some(Placed::Queued));
    assert_eq!(queue.items, [2]);
    assert!(!held.holds());
    assert_eq!(held.retry(|order| queue.offer(order)), None);
}

#[test]
fn a_queue_with_room_takes_a_control_order_at_once() {
    let mut queue = Queue::full();
    queue.items.clear();
    let mut held = Held::new();
    assert_eq!(held.order(2, |order| queue.offer(order)), Placed::Queued);
    assert!(!held.holds());
    assert_eq!(queue.items, [2]);
}

#[test]
fn a_later_control_order_replaces_the_held_one() {
    let mut queue = Queue::full();
    let mut held = Held::new();
    assert_eq!(held.order(2, |order| queue.offer(order)), Placed::Held);
    assert_eq!(held.order(3, |order| queue.offer(order)), Placed::Held);
    queue.items.clear();
    assert_eq!(held.retry(|order| queue.offer(order)), Some(Placed::Queued));
    assert_eq!(
        queue.items,
        [3],
        "an earlier control order went after a later one"
    );
    queue.items.clear();
    assert_eq!(held.order(4, |order| queue.offer(order)), Placed::Queued);
    assert_eq!(held.retry(|order| queue.offer(order)), None);
    assert_eq!(queue.items, [4]);
}

#[test]
fn an_order_for_a_thread_that_ended_drops() {
    let mut queue = Queue::full();
    queue.ended = true;
    let mut held = Held::new();
    assert_eq!(held.order(2, |order| queue.offer(order)), Placed::Dropped);
    assert!(!held.holds());

    let mut queue = Queue::full();
    assert_eq!(held.order(3, |order| queue.offer(order)), Placed::Held);
    queue.ended = true;
    assert_eq!(
        held.retry(|order| queue.offer(order)),
        Some(Placed::Dropped)
    );
    assert!(!held.holds());
}

#[test]
fn an_order_of_another_kind_clears_the_held_one() {
    let mut queue = Queue::full();
    let mut held = Held::new();
    assert_eq!(held.order(2, |order| queue.offer(order)), Placed::Held);
    held.clear();
    assert!(!held.holds());
    queue.items.clear();
    assert_eq!(held.retry(|order| queue.offer(order)), None);
    assert!(queue.items.is_empty());
    assert_eq!(Held::<u32>::default(), Held::new());
}
