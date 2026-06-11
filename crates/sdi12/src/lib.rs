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
//! re-export responder-device workflows. Enable `async` together with
//! `recorder` for [`AsyncRecorder`], and together with `sensor` for async
//! responder runtime methods on [`Responder`] plus [`AsyncResponder`] for
//! handlers that need to await peripheral work. Enable `bringup` for shared
//! hardware smoke flows and a demo sensor profile. Optional ecosystem features
//! such as `std`, `serde`, `defmt`, `async`, `waveform`, and adapter features such as
//! `packed-uart`, `bitbang`, `gpio`, `linux-gpio`, `rppal`, `serialport`, and
//! family bring-up features such as `embassy-rp-pio`, `embassy-rp2040`,
//! `embassy-rp235x`, `embassy-stm32`, `embassy-stm32-h7s3l8`, `esp-gpio`,
//! `esp-uart`, and `esp-rmt` are forwarded to the lower-level crates without
//! becoming defaults.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_bus as bus;
pub use sdi12_core as protocol;

#[cfg(feature = "recorder")]
pub use sdi12_recorder as recorder;

#[cfg(feature = "sensor")]
pub use sdi12_sensor as sensor;

#[cfg(feature = "bringup")]
pub use sdi12_bringup as bringup;

#[cfg(feature = "waveform")]
pub use sdi12_waveform as waveform;

#[cfg(feature = "packed-uart")]
pub use sdi12_adapter_packed_uart as packed_uart;

#[cfg(feature = "bitbang")]
pub use sdi12_adapter_bitbang as bitbang;

#[cfg(feature = "embedded-io")]
pub use sdi12_adapter_embedded_io as embedded_io;

#[cfg(feature = "embassy-rp-pio")]
pub use sdi12_adapter_embassy_rp as embassy_rp;

#[cfg(feature = "embassy-stm32")]
pub use sdi12_adapter_embassy_stm32 as embassy_stm32;

#[cfg(any(feature = "esp-gpio", feature = "esp-uart", feature = "esp-rmt"))]
pub use sdi12_adapter_esp as esp;

#[cfg(feature = "gpio")]
pub use sdi12_adapter_gpio as gpio;

#[cfg(feature = "linux-gpio")]
pub use sdi12_adapter_linux_gpio as linux_gpio;

#[cfg(feature = "rppal")]
pub use sdi12_adapter_rppal as rppal;

#[cfg(feature = "serialport")]
pub use sdi12_adapter_serialport as serialport;

#[cfg(feature = "recorder")]
pub use recorder::Recorder;

#[cfg(all(feature = "recorder", feature = "async"))]
pub use recorder::AsyncRecorder;

#[cfg(feature = "sensor")]
pub use sensor::Responder;

#[cfg(all(feature = "sensor", feature = "async"))]
pub use sensor::{AsyncResponder, AsyncSensorHandler};
