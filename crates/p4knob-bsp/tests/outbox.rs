use p4knob_bsp::sip::{Outbox, Queue, Traffic};

#[test]
fn pending_data_waits_for_credit_but_never_crosses_a_departure() {
    let mut out = Outbox::<u8, 3>::new();
    let mut removed = Vec::new();
    let data = Traffic::Data {
        kind: 1,
        callbacks: 0,
    };
    assert_eq!(out.free(), 3);
    assert_eq!(out.push(1, data, Queue::Tail, |v| removed.push(v)), Ok(()));
    let Some(held) = out.take() else {
        unreachable!()
    };
    assert_eq!(held.packet(), &1);
    assert_eq!(out.free(), 2);
    assert!(out.take().is_none());
    assert_eq!(
        out.push(2, Traffic::Command(11), Queue::Tail, |v| removed.push(v)),
        Ok(())
    );
    assert_eq!(
        out.push(3, Traffic::Command(10), Queue::Tail, |v| removed.push(v)),
        Ok(())
    );
    assert_eq!(out.push(4, data, Queue::Tail, |v| removed.push(v)), Err(4));
    assert_eq!(
        out.push(5, Traffic::Command(23), Queue::Disconnect, |v| removed
            .push(v)),
        Ok(())
    );
    assert_eq!(removed, [3]);
    assert_eq!(out.resolve(held, false), Some(1));
    assert_eq!(out.free(), 1);
    assert_eq!(
        out.push(6, Traffic::Command(29), Queue::Head, |v| removed.push(v)),
        Ok(())
    );
    for id in [6, 2, 5] {
        let Some(held) = out.take() else {
            unreachable!()
        };
        assert_eq!(*held.packet(), id);
        assert_eq!(out.resolve(held, false), None);
        let Some(held) = out.take() else {
            unreachable!()
        };
        assert_eq!(out.resolve(held, true), Some(id));
    }
    assert!(out.take().is_none());
    assert_eq!(out.free(), 3);
}

#[test]
fn full_queues_never_overwrite_persistent_commands() {
    let mut out = Outbox::<u8, 2>::new();
    let data = Traffic::Command(11);
    for id in 0..2 {
        assert!(out.push(id, data, Queue::Tail, |_| unreachable!()).is_ok());
    }
    assert_eq!(
        out.push(4, data, Queue::Disconnect, |_| unreachable!()),
        Err(4)
    );
    let Some(held) = out.take() else {
        unreachable!()
    };
    assert_eq!(out.resolve(held, true), Some(0));
    assert!(
        out.push(4, data, Queue::Disconnect, |_| unreachable!())
            .is_ok()
    );
    let Some(held) = out.take() else {
        unreachable!()
    };
    assert_eq!(out.resolve(held, true), Some(1));
}

#[test]
fn a_retry_expires_when_both_the_link_and_its_frame_have_expired() {
    for disconnected in [false, true] {
        for (traffic, expires) in [(Traffic::Command(10), true), (Traffic::Command(11), false)] {
            let mut out = Outbox::<u8, 2>::new();
            assert_eq!(
                out.push(1, traffic, Queue::Tail, |_| unreachable!()),
                Ok(())
            );
            let Some(held) = out.take() else {
                unreachable!()
            };
            if disconnected {
                assert_eq!(
                    out.push(
                        2,
                        Traffic::Command(23),
                        Queue::Disconnect,
                        |_| unreachable!()
                    ),
                    Ok(())
                );
            }
            let expired = disconnected && expires;
            assert_eq!(out.resolve(held, false), expired.then_some(1));
            let Some(next) = out.take() else {
                unreachable!()
            };
            assert_eq!(next.packet(), if expired { &2 } else { &1 });
        }
    }
}
