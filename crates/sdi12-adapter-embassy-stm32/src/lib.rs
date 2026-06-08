//! STM32 SDI-12 adapter bring-up crate for Embassy STM32.
//!
//! STM32 families expose several possible SDI-12 implementation strategies:
//! USART-assisted 7E1/8N1 plus GPIO release, packed-UART over raw 8N1, or
//! timer/GPIO sampling. This crate is the opt-in family boundary for those
//! designs. It keeps target profiles and validation steps compile checked while
//! avoiding a false claim that every STM32 UART/GPIO combination is equivalent.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_adapter_gpio::{GpioBus, LevelMapping, SemanticLine, Timer};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Stm32Board {
    NucleoH7s3l8,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Stm32Backend {
    UsartGpioTimer,
    PackedUartGpioTimer,
    TimerGpioBitbang,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Role {
    Recorder,
    Sensor,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct Stm32Profile {
    pub board: Stm32Board,
    pub backend: Stm32Backend,
    pub uart: &'static str,
    pub data_pin: &'static str,
    pub timer: &'static str,
    pub role: Role,
}

pub type Stm32SemanticBus<L, T> = GpioBus<L, T>;

impl Stm32Profile {
    pub const fn new(
        board: Stm32Board,
        backend: Stm32Backend,
        uart: &'static str,
        data_pin: &'static str,
        timer: &'static str,
        role: Role,
    ) -> Self {
        Self {
            board,
            backend,
            uart,
            data_pin,
            timer,
            role,
        }
    }

    pub const fn nucleo_h7s3l8_recorder(
        uart: &'static str,
        data_pin: &'static str,
        timer: &'static str,
    ) -> Self {
        Self::new(
            Stm32Board::NucleoH7s3l8,
            Stm32Backend::UsartGpioTimer,
            uart,
            data_pin,
            timer,
            Role::Recorder,
        )
    }

    pub const fn nucleo_h7s3l8_sensor(
        uart: &'static str,
        data_pin: &'static str,
        timer: &'static str,
    ) -> Self {
        Self::new(
            Stm32Board::NucleoH7s3l8,
            Stm32Backend::UsartGpioTimer,
            uart,
            data_pin,
            timer,
            Role::Sensor,
        )
    }
}

pub const VALIDATION_STEPS: &[&str] = &[
    "confirm selected USART supports 1200-baud 7E1 and 8N1 or choose packed 8N1",
    "capture recorder break generation and release timing",
    "capture ASCII and binary frame-mode switching",
    "measure GPIO or USART receive parity/framing event reporting",
    "validate responder break/idle detection and first-byte latency",
    "verify electrical release through the selected SDI-12 interface circuit",
];
