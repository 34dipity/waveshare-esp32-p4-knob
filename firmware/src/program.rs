use crate::{
    ffi::{chip, guard},
    sampler::Sampler,
};
use device_core::diagnostics::{ProgramCounters, ProgramStart};
use device_runtime::ports::ProgramIo;

pub struct Program {
    start: ProgramStart,
}

impl Program {
    #[must_use]
    pub const fn new(start: ProgramStart) -> Self {
        Self { start }
    }
}

impl ProgramIo for Program {
    fn start(&self) -> ProgramStart {
        self.start
    }

    fn counters(&mut self) -> ProgramCounters {
        ProgramCounters {
            reads: Sampler::reads(),
            lost: Sampler::lost(),
            repairs: guard::repairs(),
            stack_free: Some(chip::own_stack_free()),
        }
    }
}
