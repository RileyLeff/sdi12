//! ESP32-family SDI-12 adapter bring-up crate.
//!
//! ESP targets may use UART plus GPIO/timer support, packed 8N1 UART framing,
//! RMT-assisted waveforms, or a combination of those pieces. This crate is the
//! opt-in family boundary for ESP SDI-12 support. It records compile-checked
//! target profiles and validation steps without claiming that a generic ESP UART
//! or RMT channel is already a compliant SDI-12 bus.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_adapter_gpio::{GpioBus, LevelMapping, SemanticLine, Timer};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EspBoard {
    Esp32S3Wroom1,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EspBackend {
    UartGpioTimer,
    PackedUartGpioTimer,
    RmtGpio,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Role {
    Recorder,
    Sensor,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct EspProfile {
    pub board: EspBoard,
    pub backend: EspBackend,
    pub uart: &'static str,
    pub data_pin: &'static str,
    pub rmt_channel: Option<&'static str>,
    pub role: Role,
}

pub type EspSemanticBus<L, T> = GpioBus<L, T>;

impl EspProfile {
    pub const fn new(
        board: EspBoard,
        backend: EspBackend,
        uart: &'static str,
        data_pin: &'static str,
        rmt_channel: Option<&'static str>,
        role: Role,
    ) -> Self {
        Self {
            board,
            backend,
            uart,
            data_pin,
            rmt_channel,
            role,
        }
    }

    pub const fn esp32_s3_wroom1_recorder(
        uart: &'static str,
        data_pin: &'static str,
        rmt_channel: Option<&'static str>,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::RmtGpio,
            uart,
            data_pin,
            rmt_channel,
            Role::Recorder,
        )
    }

    pub const fn esp32_s3_wroom1_sensor(
        uart: &'static str,
        data_pin: &'static str,
        rmt_channel: Option<&'static str>,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::RmtGpio,
            uart,
            data_pin,
            rmt_channel,
            Role::Sensor,
        )
    }
}

pub const VALIDATION_STEPS: &[&str] = &[
    "validate UART 1200-baud 7E1 support or choose packed 8N1",
    "capture RMT or GPIO break generation and release timing",
    "capture ASCII and high-volume binary frame timing",
    "verify parity/framing event handling or documented retry fallback",
    "validate responder break/idle detection under interrupt load",
    "verify electrical release through the selected SDI-12 interface circuit",
];
