use device_core::{
    time::Micros,
    tools::{
        Alarm, Countdown, Focus, MinuteOfDay, Phase, Readout, Stopwatch, TimeOfDay, Tool, Tools,
        WallClock,
    },
};

const SECOND: u64 = 1_000_000;
const MINUTE: u64 = 60 * SECOND;
const START: u64 = 100 * SECOND;

const fn at(offset: u64) -> Micros {
    Micros(START + offset)
}

#[test]
fn a_second_start_keeps_the_first_start_and_no_set_time_starts_nothing() {
    let mut countdown = Countdown::new(3 * SECOND);
    countdown.start(at(0));
    countdown.start(at(SECOND));
    assert!(!countdown.advance(at(2 * SECOND)));
    assert_eq!(
        countdown.left_us(),
        SECOND,
        "the countdown runs from its first start"
    );
    let mut empty = Countdown::new(0);
    empty.start(at(0));
    assert!(!empty.running(), "a countdown without time stays stopped");
}

#[test]
fn a_countdown_runs_down_pauses_and_alerts_once_at_zero() {
    let mut countdown = Countdown::new(3 * SECOND);
    assert!(!countdown.running());
    countdown.start(at(0));
    assert!(!countdown.advance(at(SECOND)));
    assert_eq!(countdown.left_us(), 2 * SECOND);
    countdown.pause(at(3 * SECOND / 2));
    assert_eq!(countdown.left_us(), 3 * SECOND / 2);
    assert!(
        !countdown.advance(at(5 * SECOND)),
        "a paused countdown keeps its time"
    );
    assert_eq!(countdown.left_us(), 3 * SECOND / 2);
    countdown.start(at(5 * SECOND));
    assert!(
        countdown.advance(at(7 * SECOND)),
        "the countdown reaches zero"
    );
    assert_eq!(countdown.left_us(), 0);
    assert!(!countdown.running());
    assert!(!countdown.advance(at(8 * SECOND)), "the alert comes once");
    countdown.start(at(9 * SECOND));
    assert_eq!(
        countdown.left_us(),
        3 * SECOND,
        "a finished countdown starts from its set time"
    );
    countdown.set(MINUTE);
    assert!(!countdown.running(), "a new time stops the countdown");
    assert_eq!((countdown.set_us(), countdown.left_us()), (MINUTE, MINUTE));
}

#[test]
fn a_backward_instant_adds_no_time_to_a_countdown_or_a_stopwatch() {
    let mut countdown = Countdown::new(MINUTE);
    countdown.start(at(10 * SECOND));
    assert!(!countdown.advance(at(5 * SECOND)));
    assert_eq!(countdown.left_us(), MINUTE);
    assert!(!countdown.advance(at(21 * SECOND / 2)));
    assert_eq!(countdown.left_us(), MINUTE - SECOND / 2);

    let mut stopwatch = Stopwatch::new();
    stopwatch.start(at(10 * SECOND));
    stopwatch.advance(at(5 * SECOND));
    stopwatch.advance(at(21 * SECOND / 2));
    assert_eq!(stopwatch.elapsed_us(), SECOND / 2);
}

#[test]
fn a_stopwatch_counts_up_keeps_its_time_while_paused_and_resets() {
    let mut stopwatch = Stopwatch::new();
    stopwatch.start(at(0));
    stopwatch.advance(at(2 * SECOND));
    assert_eq!(stopwatch.elapsed_us(), 2 * SECOND);
    stopwatch.pause(at(3 * SECOND));
    stopwatch.advance(at(9 * SECOND));
    assert_eq!(stopwatch.elapsed_us(), 3 * SECOND);
    assert!(!stopwatch.running());
    stopwatch.start(at(10 * SECOND));
    stopwatch.advance(at(11 * SECOND));
    assert_eq!(stopwatch.elapsed_us(), 4 * SECOND);
    stopwatch.reset();
    assert_eq!(stopwatch.elapsed_us(), 0);
    assert!(!stopwatch.running());
}

#[test]
fn a_focus_cycle_rests_after_each_work_and_long_after_every_fourth() {
    let mut focus = Focus::new();
    assert_eq!((focus.phase(), focus.left_us()), (Phase::Work, 25 * MINUTE));
    let mut now = 0;
    let mut phases = Vec::new();
    for _ in 0..8 {
        focus.start(at(now));
        now += focus.left_us();
        assert!(focus.advance(at(now)), "{:?} ends", focus.phase());
        assert!(!focus.running(), "the next phase waits for a start");
        phases.push((focus.phase(), focus.left_us() / MINUTE));
    }
    assert_eq!(
        phases,
        [
            (Phase::Rest, 5),
            (Phase::Work, 25),
            (Phase::Rest, 5),
            (Phase::Work, 25),
            (Phase::Rest, 5),
            (Phase::Work, 25),
            (Phase::LongRest, 15),
            (Phase::Work, 25),
        ]
    );
    assert_eq!(focus.works(), 4);
    focus.skip();
    assert_eq!(focus.phase(), Phase::Rest, "a skip ends the work as done");
    assert_eq!(focus.works(), 5);
}

#[test]
fn a_wall_clock_gives_the_local_time_that_the_host_set() {
    let mut clock = WallClock::new();
    assert_eq!(clock.local(at(0)), None);
    clock.set(1_794_832_496, 540, at(0));
    assert_eq!(
        clock.local(at(10 * SECOND)),
        Some(TimeOfDay {
            hour: 21,
            minute: 35,
            second: 6
        })
    );
    clock.set(1_794_787_200, -300, at(0));
    assert_eq!(
        clock.local(at(SECOND)),
        Some(TimeOfDay {
            hour: 19,
            minute: 0,
            second: 1
        }),
        "a negative offset reaches the evening before"
    );
    clock.set(1_794_787_200, 0, at(10 * SECOND));
    assert_eq!(
        clock.local(at(5 * SECOND)),
        Some(TimeOfDay {
            hour: 0,
            minute: 0,
            second: 0
        }),
        "an instant before the setting gives the set time"
    );
}

fn minute(hour: u8, minute: u8) -> MinuteOfDay {
    MinuteOfDay::at(hour, minute).unwrap_or_else(|| unreachable!("test minutes are valid"))
}

#[test]
fn a_minute_of_the_day_names_its_hour_and_minute_and_moves_past_midnight() {
    assert_eq!(MinuteOfDay::new(MinuteOfDay::DAY), None);
    assert_eq!(MinuteOfDay::at(24, 0), None);
    assert_eq!(MinuteOfDay::at(0, 60), None);
    let late = minute(23, 59);
    assert_eq!((late.value(), late.hour(), late.minute()), (1439, 23, 59));
    assert_eq!(MinuteOfDay::new(1439), Some(late));
    assert_eq!(late.moved(1), minute(0, 0));
    assert_eq!(minute(0, 0).moved(-1), late);
    assert_eq!(late.moved(1440), late, "a whole day comes back");
    assert_eq!(late.moved(-1440), late);
    assert_eq!(
        minute(7, 0).moved(i16::MAX),
        minute(1, 7),
        "32,767 minutes are 22 days and 1,087 minutes"
    );
    assert_eq!(minute(7, 0).moved(i16::MIN), minute(12, 52));
}

#[test]
fn a_disarmed_alarm_steps_by_five_minutes_or_an_hour_and_an_armed_one_refuses() {
    let seven = Alarm::DEFAULT;
    assert_eq!((seven.at, seven.armed), (minute(7, 0), false));
    let step = |alarm: Alarm, clockwise: bool, held: bool| {
        alarm
            .stepped(clockwise, held)
            .map(|stepped| (stepped.at.hour(), stepped.at.minute(), stepped.armed))
    };
    assert_eq!(step(seven, true, false), Some((7, 5, false)));
    assert_eq!(step(seven, false, false), Some((6, 55, false)));
    assert_eq!(step(seven, true, true), Some((8, 0, false)));
    assert_eq!(step(seven, false, true), Some((6, 0, false)));
    let midnight = Alarm {
        at: minute(0, 0),
        armed: false,
    };
    assert_eq!(step(midnight, false, false), Some((23, 55, false)));
    assert_eq!(step(midnight, false, true), Some((23, 0, false)));
    let late = Alarm {
        at: minute(23, 30),
        armed: false,
    };
    assert_eq!(step(late, true, true), Some((0, 30, false)));
    let armed = Alarm {
        armed: true,
        ..seven
    };
    for (clockwise, held) in [(true, false), (false, false), (true, true), (false, true)] {
        assert_eq!(
            armed.stepped(clockwise, held),
            None,
            "an armed alarm keeps its time"
        );
    }
}

const MIDNIGHT: u64 = 1_794_787_200;
const DAY: u64 = 24 * 60 * MINUTE;

fn utc(hour: u64, minute: u64, second: u64, offset_minutes: i16) -> u64 {
    let local = MIDNIGHT + hour * 3600 + minute * 60 + second;
    local.saturating_add_signed(-i64::from(offset_minutes) * 60)
}

fn armed(hour: u8, minute_of_hour: u8) -> Alarm {
    Alarm {
        at: minute(hour, minute_of_hour),
        armed: true,
    }
}

fn correct(tools: &mut Tools, alarm: Alarm, seconds: u64, instant: Micros) {
    tools.advance(instant, alarm);
    tools.set_time(seconds, 0, instant);
}

#[test]
fn an_armed_alarm_fires_once_when_the_wall_clock_reaches_its_minute_and_again_the_next_day() {
    let alarm = armed(7, 0);
    let mut tools = Tools::new();
    tools.set_time(utc(6, 59, 58, 540), 540, at(0));
    assert!(
        !tools.advance(at(0), alarm),
        "the first reading fires nothing"
    );
    assert!(!tools.advance(at(SECOND), alarm), "06:59:59");
    assert!(tools.advance(at(2 * SECOND), alarm), "07:00:00 fires");
    assert_eq!(tools.ended(), Some(Tool::Alarm));
    tools.acknowledge();
    assert!(
        !tools.advance(at(3 * SECOND), alarm),
        "the minute fires once"
    );
    assert!(!tools.advance(at(70 * SECOND), alarm));
    assert!(!tools.advance(at(DAY), alarm), "06:59:58 on the next day");
    assert!(
        tools.advance(at(DAY + 2 * SECOND), alarm),
        "07:00:00 on the next day fires"
    );
}

#[test]
fn a_disarmed_alarm_an_unset_clock_or_an_arming_inside_the_minute_fires_nothing() {
    let mut tools = Tools::new();
    for second in 0..120 {
        assert!(!tools.advance(at(second * SECOND), armed(0, 0)));
    }
    let disarmed = Alarm {
        armed: false,
        ..armed(7, 0)
    };
    tools.set_time(utc(6, 59, 58, 0), 0, at(120 * SECOND));
    assert!(!tools.advance(at(120 * SECOND), armed(7, 0)));
    assert!(!tools.advance(at(121 * SECOND), disarmed));
    assert!(
        !tools.advance(at(122 * SECOND), disarmed),
        "a disarmed alarm passes its minute"
    );
    assert!(
        !tools.advance(at(123 * SECOND), armed(7, 0)),
        "an alarm armed inside its minute waits for the next day"
    );
    assert_eq!(tools.ended(), None);
}

#[test]
fn a_correction_into_the_minute_fires_and_a_correction_back_after_the_firing_fires_nothing_more() {
    let alarm = armed(7, 0);
    let mut tools = Tools::new();
    tools.set_time(utc(6, 59, 59, 0), 0, at(0));
    assert!(!tools.advance(at(0), alarm));
    assert!(!tools.advance(at(SECOND / 2), alarm));
    correct(&mut tools, alarm, utc(7, 0, 0, 0), at(SECOND * 6 / 10));
    assert!(
        tools.advance(at(SECOND * 7 / 10), alarm),
        "a host time one second ahead reaches the minute"
    );
    tools.acknowledge();
    correct(&mut tools, alarm, utc(6, 59, 59, 0), at(SECOND * 8 / 10));
    assert!(!tools.advance(at(SECOND * 9 / 10), alarm), "06:59:59 again");
    assert!(
        !tools.advance(at(SECOND * 19 / 10), alarm),
        "the minute comes again without a second firing"
    );
    assert_eq!(tools.ended(), None);
}

#[test]
fn a_first_reading_inside_the_minute_or_a_correction_past_the_minute_fires_nothing() {
    let alarm = armed(7, 0);
    let mut started = Tools::new();
    started.set_time(utc(7, 0, 30, 0), 0, at(0));
    assert!(!started.advance(at(0), alarm));
    assert!(
        !started.advance(at(SECOND), alarm),
        "a start inside the minute skips the day"
    );
    let mut corrected = Tools::new();
    corrected.set_time(utc(6, 59, 0, 0), 0, at(0));
    assert!(!corrected.advance(at(0), alarm));
    correct(&mut corrected, alarm, utc(7, 1, 30, 0), at(SECOND));
    assert!(
        !corrected.advance(at(2 * SECOND), alarm),
        "a correction past the whole minute skips the day"
    );
}

#[test]
fn a_midnight_alarm_fires_across_the_change_of_day_under_a_negative_offset() {
    let alarm = armed(0, 0);
    let mut tools = Tools::new();
    tools.set_time(utc(23, 59, 59, -300), -300, at(0));
    assert!(!tools.advance(at(0), alarm));
    assert!(
        tools.advance(at(SECOND), alarm),
        "00:00:00 of local time fires"
    );
}

#[test]
fn the_alarm_readout_names_the_set_time_the_flag_the_wall_time_and_the_firing() {
    let alarm = armed(7, 0);
    let readout = |clock_set, done| Readout::Alarm {
        at: minute(7, 0),
        armed: true,
        clock_set,
        done,
    };
    let mut tools = Tools::new();
    assert_eq!(tools.readout(Tool::Alarm, alarm), readout(false, false));
    tools.set_time(utc(6, 59, 59, 0), 0, at(0));
    tools.advance(at(0), alarm);
    assert_eq!(tools.readout(Tool::Alarm, alarm), readout(true, false));
    tools.advance(at(SECOND), alarm);
    assert_eq!(tools.readout(Tool::Alarm, alarm), readout(true, true));
    tools.acknowledge();
    assert_eq!(tools.readout(Tool::Alarm, alarm), readout(true, false));
    let disarmed = Alarm {
        armed: false,
        ..alarm
    };
    assert_eq!(
        tools.readout(Tool::Alarm, disarmed),
        Readout::Alarm {
            at: minute(7, 0),
            armed: false,
            clock_set: true,
            done: false,
        }
    );
}

#[test]
fn a_second_set_time_on_the_same_day_fires_at_its_own_minute() {
    let seven = armed(7, 0);
    let five_past = armed(7, 5);
    let mut tools = Tools::new();
    tools.set_time(utc(6, 59, 59, 0), 0, at(0));
    assert!(!tools.advance(at(0), seven));
    assert!(tools.advance(at(SECOND), seven), "07:00:00 fires");
    tools.acknowledge();
    assert!(
        !tools.advance(at(MINUTE), five_past),
        "07:00:59 arms the later set time"
    );
    assert!(!tools.advance(at(5 * MINUTE), five_past), "07:04:59 waits");
    assert!(
        tools.advance(at(5 * MINUTE + SECOND), five_past),
        "07:05:00 fires on the same day"
    );
}
