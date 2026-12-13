#![expect(
    unsafe_code,
    reason = "the card component reads the card slot through C alone"
)]

use device_core::diagnostics::CardAnswer;
use esp_idf_svc::sys;

pub struct CardWiring(sys::knob_card_wiring_t);

impl CardWiring {
    #[must_use]
    pub fn new(clock: u8, command: u8, data: [u8; 4], regulator_channel: u8) -> Self {
        Self(sys::knob_card_wiring_t {
            clock: i32::from(clock),
            command: i32::from(command),
            data: data.map(i32::from),
            regulator_channel: i32::from(regulator_channel),
        })
    }
}

#[must_use]
pub fn check(wiring: &CardWiring) -> CardAnswer {
    // SAFETY: `wiring` is a valid structure for the duration of the call, and the component keeps no pointer to it.
    let answer = unsafe { sys::knob_card_check(&wiring.0) };
    match answer.state {
        sys::knob_card_state_t_KNOB_CARD_READY => CardAnswer::Ready {
            size: answer.size_bytes,
            free: answer.free_bytes,
        },
        sys::knob_card_state_t_KNOB_CARD_UNFORMATTED => CardAnswer::Unformatted,
        _ => CardAnswer::Silent,
    }
}
