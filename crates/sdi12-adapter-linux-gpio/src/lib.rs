//! Linux GPIO SDI-12 adapter.
//!
//! This crate provides Linux-specific line backends for the generic
//! `sdi12-bitbang` semantic bus. The generic bus handles SDI-12 frame
//! timing, 7E1 packing/unpacking, break generation, break detection, idle
//! detection, and fake-time testability. This crate owns only Linux GPIO
//! integration.
//!
//! Linux userspace GPIO timing is not a substitute for hardware validation.
//! Recorder mode is the primary target. Responder mode is exposed through the
//! same bus traits for experimentation, but strict SDI-12 responder compliance
//! depends on the target kernel, GPIO backend, interface circuit, and measured
//! scheduling jitter.

#![deny(unsafe_code)]

pub use sdi12_bitbang::{Error, GpioBus, StdGpioBus, StdTimer};
pub use sdi12_bus::line::{GpioLevel, LevelMapping, SemanticLine, Timer};

pub type LinuxGpioBus<L, T = StdTimer> = GpioBus<L, T>;

#[cfg(target_os = "linux")]
pub mod gpiocdev_backend {
    use super::{GpioLevel, LevelMapping, SemanticLine};
    use gpiocdev::line::{Offset, Value};
    use gpiocdev::request::Config;
    use sdi12_bus::{LineState, ReleaseProvenance};
    use std::path::PathBuf;

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    pub enum ReleaseMode {
        Input,
        DriveMarking,
    }

    impl Default for ReleaseMode {
        fn default() -> Self {
            Self::Input
        }
    }

    #[derive(Debug)]
    pub struct GpiocdevLine {
        request: gpiocdev::Request,
        offset: Offset,
        mapping: LevelMapping,
        release_mode: ReleaseMode,
        output_enabled: bool,
    }

    impl GpiocdevLine {
        pub fn open<P>(
            chip: P,
            offset: Offset,
            mapping: LevelMapping,
            release_mode: ReleaseMode,
        ) -> Result<Self, gpiocdev::Error>
        where
            P: Into<PathBuf>,
        {
            let request = gpiocdev::Request::builder()
                .on_chip(chip)
                .with_consumer("sdi12-adapter-linux-gpio")
                .with_line(offset)
                .as_input()
                .request()?;
            Ok(Self {
                request,
                offset,
                mapping,
                release_mode,
                output_enabled: false,
            })
        }

        pub fn into_request(self) -> gpiocdev::Request {
            self.request
        }

        fn set_output(&mut self, value: Value) -> Result<(), gpiocdev::Error> {
            let mut config = Config::default();
            config.with_line(self.offset).as_output(value);
            self.request.reconfigure(&config)?;
            self.request.set_value(self.offset, value)?;
            self.output_enabled = true;
            Ok(())
        }

        fn set_input(&mut self) -> Result<(), gpiocdev::Error> {
            if !self.output_enabled {
                return Ok(());
            }
            let mut config = Config::default();
            config.with_line(self.offset).as_input();
            self.request.reconfigure(&config)?;
            self.output_enabled = false;
            Ok(())
        }

        fn value_for_state(&self, state: LineState) -> Value {
            value_for_level(self.mapping.level_for_state(state))
        }
    }

    impl SemanticLine for GpiocdevLine {
        type Error = gpiocdev::Error;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.set_output(self.value_for_state(state))
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            match self.release_mode {
                ReleaseMode::Input => self.set_input(),
                ReleaseMode::DriveMarking => {
                    self.set_output(self.value_for_state(LineState::Marking))
                }
            }
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            let level = level_for_value(self.request.value(self.offset)?);
            Ok(self.mapping.state_for_level(level))
        }

        fn release_behavior(&self) -> ReleaseProvenance {
            match self.release_mode {
                ReleaseMode::Input => ReleaseProvenance::HighImpedance,
                ReleaseMode::DriveMarking => ReleaseProvenance::DriveMarking,
            }
        }
    }

    fn value_for_level(level: GpioLevel) -> Value {
        match level {
            GpioLevel::Active => Value::Active,
            GpioLevel::Inactive => Value::Inactive,
        }
    }

    fn level_for_value(value: Value) -> GpioLevel {
        match value {
            Value::Active => GpioLevel::Active,
            Value::Inactive => GpioLevel::Inactive,
        }
    }
}
