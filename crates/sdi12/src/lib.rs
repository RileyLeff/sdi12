//! Facade crate for SDI-12 protocol, bus, recorder, and sensor APIs.
//!
//! This crate is `no_std` by default. It always re-exports:
//!
//! - [`protocol`] for command/response parsing, encoding, CRC, metadata, and
//!   high-volume packet helpers.
//! - [`bus`] for hardware-agnostic bus traits, timing constants, frame modes,
//!   and fake transports.
//!
//! Enable `recorder` to re-export logger/controller workflows, and `sensor` to
//! re-export responder-device workflows. Optional ecosystem features such as
//! `std`, `serde`, `defmt`, and `async` are forwarded to the lower-level crates
//! without becoming defaults.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_bus as bus;
pub use sdi12_core as protocol;

#[cfg(feature = "recorder")]
pub use sdi12_recorder as recorder;

#[cfg(feature = "sensor")]
pub use sdi12_sensor as sensor;

#[cfg(feature = "recorder")]
pub use recorder::Recorder;

#[cfg(feature = "sensor")]
pub use sensor::Responder;
