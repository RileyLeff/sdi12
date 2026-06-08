//! Raspberry Pi RP2040/RP2350 SDI-12 adapter bring-up crate.
//!
//! RP PIO is the intended strict-timing engine for Pico-family recorder and
//! responder support. This crate is the opt-in family boundary for that work:
//! it re-exports the generic semantic GPIO bus for early firmware structure,
//! records compile-checked target profiles, and keeps the hardware validation
//! checklist next to the API.
//!
//! It intentionally does not claim a validated PIO program yet. Add the real PIO
//! implementation here once waveforms have been captured on RP2040/RP2350
//! hardware.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_adapter_gpio::{GpioBus, LevelMapping, SemanticLine, Timer};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RpBoard {
    Pico,
    PicoW,
    Pico2,
    Pico2W,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PioInstance {
    Pio0,
    Pio1,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Role {
    Recorder,
    Sensor,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RpPioProfile {
    pub board: RpBoard,
    pub pio: PioInstance,
    pub data_pin: u8,
    pub role: Role,
}

pub type RpBringupBus<L, T> = GpioBus<L, T>;

impl RpPioProfile {
    pub const fn new(board: RpBoard, pio: PioInstance, data_pin: u8, role: Role) -> Self {
        Self {
            board,
            pio,
            data_pin,
            role,
        }
    }

    pub const fn recorder(board: RpBoard, data_pin: u8) -> Self {
        Self::new(board, PioInstance::Pio0, data_pin, Role::Recorder)
    }

    pub const fn sensor(board: RpBoard, data_pin: u8) -> Self {
        Self::new(board, PioInstance::Pio0, data_pin, Role::Sensor)
    }
}

pub const VALIDATION_STEPS: &[&str] = &[
    "capture recorder break duration and release timing",
    "capture 1200-baud ASCII 7E1 bit timing",
    "capture high-volume binary 8N1 frame timing",
    "verify break detection thresholds for responder mode",
    "verify idle detection and first response byte latency",
    "verify line release through the external SDI-12 interface circuit",
];
