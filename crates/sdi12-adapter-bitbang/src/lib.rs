//! Generic bit-banged SDI-12 transmit adapter.
//!
//! This crate targets small embedded systems where an SDI-12 interface circuit
//! is driven by a GPIO-like output and a delay provider. It can generate
//! recorder breaks and write 1200-baud 7E1 ASCII or 8N1 binary frames. It does
//! not implement byte reads, break detection, idle detection, or bus-contention
//! detection; those require target-specific edge timing and sampling support.
//!
//! The default line mapping follows SDI-12 negative logic: marking/logical `1`
//! drives the output low, spacing/logical `0` drives it high. `release_line`
//! also drives marking low, which is appropriate only when the external
//! interface circuit treats that state as released/idle. Validate the physical
//! circuit before claiming electrical compliance.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

#[cfg(test)]
extern crate std;

use embedded_hal::delay::DelayNs;
use embedded_hal::digital::OutputPin;
use sdi12_bus::{
    BIT_TIME_US, BusProvenance, Delay, DetectionProvenance, DriveLine, Duration, EchoProvenance,
    ErrorType, Flush, FrameMode, LineState, ReleaseProvenance, RxTimingProvenance, SetFrameMode,
    TxTimingProvenance, WriteByte,
};

pub const BITBANG_TX_PROVENANCE: BusProvenance = BusProvenance::new(
    TxTimingProvenance::SoftwareTimed,
    RxTimingProvenance::NotSupported,
    DetectionProvenance::NotSupported,
    DetectionProvenance::NotSupported,
    ReleaseProvenance::DriveMarking,
    EchoProvenance::NotApplicable,
);

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error<E> {
    Pin(E),
    Protocol(sdi12_core::Error),
}

impl<E> From<sdi12_core::Error> for Error<E> {
    fn from(value: sdi12_core::Error) -> Self {
        Self::Protocol(value)
    }
}

#[derive(Debug, Clone)]
pub struct BitBangTxBus<P, D> {
    pin: P,
    delay: D,
    mode: FrameMode,
}

#[cfg(feature = "std")]
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub struct StdDelay;

#[cfg(feature = "std")]
pub type StdBitBangTxBus<P> = BitBangTxBus<P, StdDelay>;

#[cfg(feature = "std")]
impl DelayNs for StdDelay {
    fn delay_ns(&mut self, ns: u32) {
        std::thread::sleep(std::time::Duration::from_nanos(u64::from(ns)));
    }
}

impl<P, D> BitBangTxBus<P, D> {
    pub const fn new(pin: P, delay: D) -> Self {
        Self {
            pin,
            delay,
            mode: FrameMode::Ascii7E1,
        }
    }

    pub fn into_parts(self) -> (P, D) {
        (self.pin, self.delay)
    }

    pub fn pin_mut(&mut self) -> &mut P {
        &mut self.pin
    }

    pub fn delay_mut(&mut self) -> &mut D {
        &mut self.delay
    }

    pub const fn frame_mode(&self) -> FrameMode {
        self.mode
    }
}

impl<P, D> ErrorType for BitBangTxBus<P, D>
where
    P: embedded_hal::digital::ErrorType,
{
    type Error = Error<P::Error>;
}

impl<P, D> SetFrameMode for BitBangTxBus<P, D>
where
    P: embedded_hal::digital::ErrorType,
{
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        self.mode = mode;
        Ok(())
    }
}

impl<P, D> DriveLine for BitBangTxBus<P, D>
where
    P: OutputPin,
{
    fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
        match state {
            LineState::Marking => self.pin.set_low().map_err(Error::Pin),
            LineState::Spacing => self.pin.set_high().map_err(Error::Pin),
        }
    }
}

impl<P, D> sdi12_bus::ReleaseLine for BitBangTxBus<P, D>
where
    P: OutputPin,
{
    fn release_line(&mut self) -> Result<(), Self::Error> {
        self.pin.set_low().map_err(Error::Pin)
    }
}

impl<P, D> Delay for BitBangTxBus<P, D>
where
    P: embedded_hal::digital::ErrorType,
    D: DelayNs,
{
    fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
        delay_micros(&mut self.delay, duration.as_micros());
        Ok(())
    }
}

impl<P, D> WriteByte for BitBangTxBus<P, D>
where
    P: OutputPin,
    D: DelayNs,
{
    fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        let raw = match self.mode {
            FrameMode::Ascii7E1 => sdi12_core::pack_7e1_as_8n1(byte)?,
            FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => byte,
        };
        self.write_8n1(raw)
    }
}

impl<P, D> Flush for BitBangTxBus<P, D>
where
    P: embedded_hal::digital::ErrorType,
{
    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<P, D> BitBangTxBus<P, D>
where
    P: OutputPin,
    D: DelayNs,
{
    fn write_8n1(&mut self, raw: u8) -> Result<(), Error<P::Error>> {
        self.drive_bit(false)?;
        for bit in 0..8 {
            self.drive_bit(raw & (1 << bit) != 0)?;
        }
        self.drive_bit(true)
    }

    fn drive_bit(&mut self, bit: bool) -> Result<(), Error<P::Error>> {
        if bit {
            self.pin.set_low().map_err(Error::Pin)?;
        } else {
            self.pin.set_high().map_err(Error::Pin)?;
        }
        self.delay.delay_us(BIT_TIME_US as u32);
        Ok(())
    }
}

fn delay_micros<D>(delay: &mut D, mut micros: u64)
where
    D: DelayNs,
{
    while micros > u64::from(u32::MAX) {
        delay.delay_us(u32::MAX);
        micros -= u64::from(u32::MAX);
    }
    delay.delay_us(micros as u32);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::convert::Infallible;
    use embedded_hal::digital::ErrorType as HalErrorType;
    use sdi12_bus::{RECORDER_FLOWCHART_BREAK, SendBreak};
    use std::vec::Vec;

    #[derive(Debug, Default)]
    struct MockPin {
        states: Vec<bool>,
    }

    impl HalErrorType for MockPin {
        type Error = Infallible;
    }

    impl OutputPin for MockPin {
        fn set_low(&mut self) -> Result<(), Self::Error> {
            self.states.push(false);
            Ok(())
        }

        fn set_high(&mut self) -> Result<(), Self::Error> {
            self.states.push(true);
            Ok(())
        }
    }

    #[derive(Debug, Default)]
    struct MockDelay {
        micros: Vec<u32>,
    }

    impl DelayNs for MockDelay {
        fn delay_ns(&mut self, ns: u32) {
            self.micros.push(ns / 1_000);
        }
    }

    #[test]
    fn break_drives_spacing_then_marks() {
        let mut bus = BitBangTxBus::new(MockPin::default(), MockDelay::default());
        bus.send_break().unwrap();
        let (pin, delay) = bus.into_parts();

        assert_eq!(pin.states, [true, false]);
        assert_eq!(delay.micros, [RECORDER_FLOWCHART_BREAK.as_micros() as u32]);
    }

    #[test]
    fn writes_ascii_as_7e1_negative_logic_waveform() {
        let mut bus = BitBangTxBus::new(MockPin::default(), MockDelay::default());
        bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
        bus.write_byte(b'A').unwrap();
        let (pin, delay) = bus.into_parts();

        assert_eq!(
            pin.states,
            [
                true,  // start bit, logical 0
                false, // bit 0
                true,  // bit 1
                true,  // bit 2
                true,  // bit 3
                true,  // bit 4
                true,  // bit 5
                false, // bit 6
                true,  // even parity bit for two data ones
                false, // stop bit, logical 1
            ]
        );
        assert_eq!(delay.micros, [BIT_TIME_US as u32; 10]);
    }

    #[test]
    fn binary_mode_writes_raw_8n1_bits() {
        let mut bus = BitBangTxBus::new(MockPin::default(), MockDelay::default());
        bus.set_frame_mode(FrameMode::Binary8N1).unwrap();
        bus.write_byte(0x80).unwrap();
        let (pin, _) = bus.into_parts();

        assert_eq!(
            pin.states,
            [true, true, true, true, true, true, true, true, false, false,]
        );
    }

    #[test]
    fn provenance_reports_tx_only_bitbang_capabilities() {
        assert_eq!(
            BITBANG_TX_PROVENANCE.tx_timing,
            TxTimingProvenance::SoftwareTimed
        );
        assert_eq!(
            BITBANG_TX_PROVENANCE.rx_timing,
            RxTimingProvenance::NotSupported
        );
        assert_eq!(
            BITBANG_TX_PROVENANCE.release_behavior,
            ReleaseProvenance::DriveMarking
        );
    }

    #[cfg(feature = "std")]
    #[test]
    fn std_delay_supports_host_side_bitbang_construction() {
        let mut bus: StdBitBangTxBus<MockPin> = BitBangTxBus::new(MockPin::default(), StdDelay);
        bus.delay(Duration::zero()).unwrap();
        assert_eq!(bus.frame_mode(), FrameMode::Ascii7E1);
    }
}
