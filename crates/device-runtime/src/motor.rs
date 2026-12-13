use crate::{
    pace::pause_ms,
    ports::{Drive, MotorIo, Timebase},
    state::System,
};
use core::convert::Infallible;
use embassy_futures::select::{Either, select};
use p4knob_bsp::haptics::{Pulse, SIGNAL_PULSE, SIGNAL_PULSES, SIGNAL_REST_MS, pulse};

pub async fn motor_task(
    system: &System,
    time: &impl Timebase,
    mut motor: impl MotorIo,
) -> Infallible {
    motor.drive(Drive::Coast);
    loop {
        match select(system.haptic.wait(), system.signal.wait()).await {
            Either::First(strength) => {
                if let Some(pulse) = pulse(strength) {
                    spin(time, &mut motor, pulse).await;
                }
            }
            Either::Second(()) => {
                for _ in 0..SIGNAL_PULSES {
                    spin(time, &mut motor, SIGNAL_PULSE).await;
                    pause_ms(time, SIGNAL_REST_MS).await;
                }
            }
        }
    }
}

async fn spin(time: &impl Timebase, motor: &mut impl MotorIo, pulse: Pulse) {
    motor.drive(Drive::Spin);
    pause_ms(time, pulse.spin_ms).await;
    motor.drive(Drive::Brake);
    pause_ms(time, pulse.brake_ms).await;
    motor.drive(Drive::Coast);
}
