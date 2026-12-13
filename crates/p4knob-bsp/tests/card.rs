use p4knob_bsp::{
    card::REGULATOR_CHANNEL,
    pins::{CARD_CLOCK, CARD_COMMAND, CARD_DATA},
};

const HELPER: &str = include_str!(
    "../../../.agents/skills/waveshare-esp32-p4-knob/references/upstream/knob/examples/esp-idf/common/knob_board/knob_board.c"
);
const DEVICES: &str = include_str!(
    "../../../.agents/skills/waveshare-esp32-p4-knob/references/upstream/boards/boards/esp32_p4_knob_touch_amoled_1_75/board_devices.yaml"
);

fn number_after(text: &str, key: &str) -> Option<u8> {
    text.lines().find_map(|line| {
        line.trim()
            .strip_prefix(key)?
            .trim()
            .trim_end_matches(';')
            .parse()
            .ok()
    })
}

#[test]
fn the_card_regulator_channel_is_the_one_that_the_publisher_claims_for_the_card() {
    assert_eq!(
        number_after(HELPER, "s_sdcard_override.sub_cfg.sdmmc.ldo_chan_id ="),
        Some(REGULATOR_CHANNEL)
    );
}

#[test]
fn the_card_wires_are_the_pins_of_the_card_device_of_the_publisher() {
    let card = DEVICES
        .split("- name: fs_sdcard")
        .nth(1)
        .and_then(|rest| rest.split("- name:").next())
        .unwrap_or_default();
    assert!(
        !card.is_empty(),
        "the device definition names the card device"
    );
    assert_eq!(number_after(card, "clk:"), Some(CARD_CLOCK.pin.number()));
    assert_eq!(number_after(card, "cmd:"), Some(CARD_COMMAND.pin.number()));
    for (index, wire) in CARD_DATA.iter().enumerate() {
        assert_eq!(
            number_after(card, &format!("d{index}:")),
            Some(wire.pin.number()),
            "{}",
            wire.name
        );
    }
}

use p4knob_bsp::card::{Claim, Controller, Driver, Slot, Slot::*};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Start,
    Open(Slot),
    Close(Slot),
    Stop(bool),
}

#[derive(Default)]
struct DriverLog {
    log: Vec<Action>,
    fail: Option<Action>,
}
impl DriverLog {
    fn apply(&mut self, action: Action) -> Result<(), Action> {
        self.log.push(action);
        if self.fail == Some(action) {
            self.fail = None;
            Err(action)
        } else {
            Ok(())
        }
    }
}
impl Driver for DriverLog {
    type Error = Action;
    fn start(&mut self) -> Result<(), Action> {
        self.apply(Action::Start)
    }
    fn open(&mut self, slot: Slot) -> Result<(), Action> {
        self.apply(Action::Open(slot))
    }
    fn close(&mut self, slot: Slot) -> Result<(), Action> {
        self.apply(Action::Close(slot))
    }
    fn stop(&mut self, empty_host: bool) -> Result<(), Action> {
        self.apply(Action::Stop(empty_host))
    }
}

#[test]
fn the_first_slot_takes_the_supply_and_the_last_slot_returns_it() -> Result<(), Claim<Action>> {
    use Action::*;
    for (a, b) in [(Card, Radio), (Radio, Card)] {
        for (c, d) in [(a, b), (b, a)] {
            let mut host = Controller::new(DriverLog::default());
            host.claim(a)?;
            assert_eq!(host.claim(a), Err(Claim::Busy));
            host.claim(b)?;
            host.release(c)?;
            assert_eq!(host.release(c), Err(Claim::Busy));
            host.release(d)?;
            assert_eq!(
                host.driver().log,
                [Start, Open(a), Open(b), Close(c), Close(d), Stop(false)]
            );
        }
    }
    Ok(())
}

#[test]
fn a_failed_radio_retry_keeps_the_card_and_host_alive() -> Result<(), Claim<Action>> {
    use Action::*;
    let mut host = Controller::new(DriverLog {
        fail: Some(Open(Radio)),
        ..Default::default()
    });
    host.claim(Card)?;
    assert_eq!(host.claim(Radio), Err(Claim::Failed(Open(Radio))));
    host.claim(Radio)?;
    host.release(Radio)?;
    host.claim(Radio)?;
    host.release(Card)?;
    host.release(Radio)?;
    assert_eq!(
        host.driver().log,
        [
            Start,
            Open(Card),
            Open(Radio),
            Open(Radio),
            Close(Radio),
            Open(Radio),
            Close(Card),
            Close(Radio),
            Stop(false)
        ]
    );
    Ok(())
}

#[test]
fn the_first_failed_claim_leaves_no_host_or_supply() -> Result<(), Claim<Action>> {
    use Action::*;
    for slot in [Radio, Card] {
        for failed in [Start, Open(slot)] {
            let mut host = Controller::new(DriverLog {
                fail: Some(failed),
                ..Default::default()
            });
            assert_eq!(host.claim(slot), Err(Claim::Failed(failed)));
            if failed == Start {
                assert_eq!(host.driver().log, [Start]);
            } else {
                assert_eq!(host.driver().log, [Start, Open(slot), Stop(true)]);
            }
            host.claim(slot)?;
            host.release(slot)?;
            assert!(
                host.driver()
                    .log
                    .ends_with(&[Start, Open(slot), Close(slot), Stop(false)])
            );
        }
    }
    Ok(())
}

#[test]
fn an_unconfirmed_slot_release_blocks_another_start() -> Result<(), Claim<Action>> {
    use Action::*;
    let mut host = Controller::new(DriverLog {
        fail: Some(Close(Radio)),
        ..Default::default()
    });
    host.claim(Radio)?;
    assert_eq!(host.release(Radio), Err(Claim::Failed(Close(Radio))));
    assert_eq!(host.claim(Radio), Err(Claim::Busy));
    host.claim(Card)?;
    host.release(Radio)?;
    host.release(Card)?;
    assert_eq!(
        host.driver().log,
        [
            Start,
            Open(Radio),
            Close(Radio),
            Open(Card),
            Close(Radio),
            Close(Card),
            Stop(false)
        ]
    );
    Ok(())
}

#[test]
fn a_new_claim_retries_the_last_failed_shutdown_before_starting() -> Result<(), Claim<Action>> {
    use Action::*;
    for (a, b) in [(Card, Radio), (Radio, Card)] {
        let mut host = Controller::new(DriverLog {
            fail: Some(Stop(false)),
            ..DriverLog::default()
        });
        host.claim(a)?;
        assert_eq!(host.release(a), Err(Claim::Failed(Stop(false))));
        host.claim(b)?;
        assert_eq!(
            host.driver().log,
            [
                Start,
                Open(a),
                Close(a),
                Stop(false),
                Stop(false),
                Start,
                Open(b)
            ]
        );
        host.release(b)?;
    }
    Ok(())
}
