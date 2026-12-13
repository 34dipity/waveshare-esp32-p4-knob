//! The tasks that the device runs, behind the ports of its peripherals.
//!
//! The firmware and the host tests call the same [`run`], so the tests execute the production composition.
#![no_std]

mod audio;
pub mod board;
pub mod broker;
mod bus;
mod capture;
mod console;
mod display;
mod motor;
mod network;
mod pace;
pub mod ports;
mod serial;
pub mod slots;
mod state;
mod store;
mod tasks;
pub mod usb;

pub use state::System;
pub use tasks::run;
