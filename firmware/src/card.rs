//! Card checks run on a worker while the device tasks poll for an answer.

use crate::ffi::card::{self, CardWiring};
use device_core::diagnostics::CardAnswer;
use device_runtime::ports::CardIo;
use esp_idf_svc::hal::gpio::{AnyIOPin, Pin};
use p4knob_bsp::card::REGULATOR_CHANNEL;
use std::{
    sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    thread,
};

pub struct SdCard {
    checks: SyncSender<()>,
    answers: Receiver<CardAnswer>,
    pending: bool,
    refresh: bool,
    failed: bool,
}

impl SdCard {
    #[must_use]
    pub fn new(
        clock: AnyIOPin<'static>,
        command: AnyIOPin<'static>,
        data: [AnyIOPin<'static>; 4],
    ) -> Self {
        let (checks, requests) = sync_channel(1);
        let (results, answers) = sync_channel(1);
        if let Err(error) = thread::Builder::new().stack_size(12288).spawn(move || {
            let wiring = CardWiring::new(
                clock.pin(),
                command.pin(),
                data.each_ref().map(Pin::pin),
                REGULATOR_CHANNEL,
            );
            let _pins = (clock, command, data);
            while requests.recv().is_ok() {
                if results.send(card::check(&wiring)).is_err() {
                    break;
                }
            }
        }) {
            log::warn!("card worker: {error}");
        }
        Self {
            checks,
            answers,
            pending: false,
            refresh: false,
            failed: false,
        }
    }
}

impl CardIo for SdCard {
    fn request(&mut self) {
        if self.pending {
            self.refresh = true;
        } else {
            self.failed = self.checks.try_send(()).is_err();
            self.pending = !self.failed;
        }
    }

    fn answer(&mut self) -> Option<CardAnswer> {
        if core::mem::take(&mut self.failed) {
            return Some(CardAnswer::Silent);
        }
        if !self.pending {
            return None;
        }
        let answer = match self.answers.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => CardAnswer::Silent,
        };
        self.pending = false;
        if core::mem::take(&mut self.refresh) {
            self.request();
            None
        } else {
            Some(answer)
        }
    }
}
