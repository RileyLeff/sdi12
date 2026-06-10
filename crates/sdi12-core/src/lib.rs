//! Core SDI-12 protocol types, parsers, encoders, CRC helpers, and wire limits.
//!
//! This crate is allocation-free and `no_std` by default. It intentionally has
//! no dependency on bus traits, HALs, async runtimes, or platform adapters. Use
//! it when you need to parse or construct SDI-12 commands and responses, enforce
//! protocol length limits, validate CRCs, or work with high-volume binary
//! packets independently of any particular transport.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

#[cfg(test)]
extern crate alloc;

use core::{fmt, str};

use heapless::{String, Vec};

pub const CR: u8 = b'\r';
pub const LF: u8 = b'\n';
pub const STX: u8 = 0x02;
pub const ETX: u8 = 0x03;
pub const MAX_ASCII_VALUE_CHARS: usize = 9;
pub const MAX_ASCII_VALUE_DIGITS: usize = 7;
pub const MAX_STANDARD_VALUES_CHARS: usize = 35;
pub const MAX_CONCURRENT_VALUES_CHARS: usize = 75;
pub const MAX_METADATA_RESPONSE_CHARS: usize = 75;
pub const MIN_METADATA_PARAMETER: u16 = 1;
pub const MAX_METADATA_PARAMETER: u16 = 999;
pub const MAX_HIGH_VOLUME_ASCII_VALUES: u16 = 999;
pub const MAX_HIGH_VOLUME_BINARY_PAYLOAD: usize = 1000;
pub const MAX_EXTENDED_TEXT_LINE_CHARS: usize = 75;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Error {
    Empty,
    MissingTerminator,
    MissingCrlf,
    MissingStx,
    MissingEtx,
    NonAscii,
    NonPrintable,
    InvalidAddress,
    InvalidCommand,
    UnsupportedCommand,
    InvalidDigit,
    InvalidLength,
    InvalidNumber,
    InvalidValue,
    InvalidCrc,
    CrcMismatch { expected: u16, actual: u16 },
    ParityError,
    FramingError,
    BusContention,
    Timeout,
    TooLong,
    TooManyValues,
    TooManyFields,
    MissingSemicolon,
    PayloadTooLarge,
    PacketSizeMismatch,
    UnsupportedDataType,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("empty input"),
            Self::MissingTerminator => f.write_str("missing command terminator"),
            Self::MissingCrlf => f.write_str("missing CRLF terminator"),
            Self::MissingStx => f.write_str("missing STX marker"),
            Self::MissingEtx => f.write_str("missing ETX marker"),
            Self::NonAscii => f.write_str("non-ASCII byte"),
            Self::NonPrintable => f.write_str("non-printable byte"),
            Self::InvalidAddress => f.write_str("invalid address"),
            Self::InvalidCommand => f.write_str("invalid command"),
            Self::UnsupportedCommand => f.write_str("unsupported command"),
            Self::InvalidDigit => f.write_str("invalid digit"),
            Self::InvalidLength => f.write_str("invalid length"),
            Self::InvalidNumber => f.write_str("invalid number"),
            Self::InvalidValue => f.write_str("invalid value"),
            Self::InvalidCrc => f.write_str("invalid CRC characters"),
            Self::CrcMismatch { expected, actual } => {
                write!(
                    f,
                    "CRC mismatch: expected {expected:#06x}, actual {actual:#06x}"
                )
            }
            Self::ParityError => f.write_str("parity error"),
            Self::FramingError => f.write_str("framing error"),
            Self::BusContention => f.write_str("bus contention"),
            Self::Timeout => f.write_str("timeout"),
            Self::TooLong => f.write_str("buffer too long"),
            Self::TooManyValues => f.write_str("too many values"),
            Self::TooManyFields => f.write_str("too many fields"),
            Self::MissingSemicolon => f.write_str("missing semicolon"),
            Self::PayloadTooLarge => f.write_str("payload too large"),
            Self::PacketSizeMismatch => f.write_str("packet size mismatch"),
            Self::UnsupportedDataType => f.write_str("unsupported binary data type"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Address(u8);

impl Address {
    pub const fn new(byte: u8) -> Result<Self> {
        if is_address_byte(byte) {
            Ok(Self(byte))
        } else {
            Err(Error::InvalidAddress)
        }
    }

    pub const fn zero() -> Self {
        Self(b'0')
    }

    pub const fn as_byte(self) -> u8 {
        self.0
    }

    pub const fn as_char(self) -> char {
        self.0 as char
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Address({:?})", self.as_char())
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(core::str::from_utf8(&[self.0]).unwrap_or("?"))
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Address {
    fn serialize<S>(&self, serializer: S) -> core::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let bytes = [self.0];
        let value = core::str::from_utf8(&bytes).map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(value)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Address {
    fn deserialize<D>(deserializer: D) -> core::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = <&str as serde::Deserialize>::deserialize(deserializer)?;
        let bytes = value.as_bytes();
        if bytes.len() != 1 {
            return Err(serde::de::Error::custom(Error::InvalidAddress));
        }
        Self::new(bytes[0]).map_err(serde::de::Error::custom)
    }
}

impl TryFrom<u8> for Address {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self> {
        Self::new(value)
    }
}

pub const fn is_address_byte(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z')
}

pub const fn is_printable(byte: u8) -> bool {
    matches!(byte, 0x20..=0x7e)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Target {
    Address(Address),
    Query,
}

impl Target {
    pub const fn address(self) -> Option<Address> {
        match self {
            Self::Address(address) => Some(address),
            Self::Query => None,
        }
    }

    pub const fn as_byte(self) -> u8 {
        match self {
            Self::Address(address) => address.as_byte(),
            Self::Query => b'?',
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MeasurementKind {
    Measurement { index: u8, crc: bool },
    Verification,
    Concurrent { index: u8, crc: bool },
    Continuous { index: u8, crc: bool },
    HighVolumeAscii,
    HighVolumeBinary,
}

impl MeasurementKind {
    pub const fn count_width(self) -> MeasurementCountWidth {
        match self {
            Self::Measurement { .. } | Self::Verification | Self::Continuous { .. } => {
                MeasurementCountWidth::One
            }
            Self::Concurrent { .. } => MeasurementCountWidth::Two,
            Self::HighVolumeAscii | Self::HighVolumeBinary => MeasurementCountWidth::Three,
        }
    }

    pub const fn expects_data_crc(self) -> bool {
        match self {
            Self::Measurement { crc, .. }
            | Self::Concurrent { crc, .. }
            | Self::Continuous { crc, .. } => crc,
            Self::HighVolumeAscii | Self::HighVolumeBinary => true,
            Self::Verification => false,
        }
    }

    pub const fn is_concurrent(self) -> bool {
        matches!(
            self,
            Self::Concurrent { .. } | Self::HighVolumeAscii | Self::HighVolumeBinary
        )
    }

    pub const fn values_field_limit(self) -> ValuesFieldLimit {
        match self {
            Self::Measurement { .. } | Self::Verification => ValuesFieldLimit::Standard,
            Self::Concurrent { .. }
            | Self::Continuous { .. }
            | Self::HighVolumeAscii
            | Self::HighVolumeBinary => ValuesFieldLimit::Large,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MeasurementCountWidth {
    One,
    Two,
    Three,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ValuesFieldLimit {
    Standard,
    Large,
}

impl ValuesFieldLimit {
    pub const fn max_chars(self) -> usize {
        match self {
            Self::Standard => MAX_STANDARD_VALUES_CHARS,
            Self::Large => MAX_CONCURRENT_VALUES_CHARS,
        }
    }
}

impl MeasurementCountWidth {
    pub const fn digits(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
        }
    }

    pub const fn max_count(self) -> u16 {
        match self {
            Self::One => 9,
            Self::Two => 99,
            Self::Three => 999,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum Command<'a> {
    Acknowledge {
        target: Target,
    },
    AddressQuery,
    SendIdentification {
        target: Target,
    },
    ChangeAddress {
        address: Address,
        new_address: Address,
    },
    StartMeasurement {
        address: Address,
        kind: MeasurementKind,
        identify: bool,
        parameter: Option<u16>,
    },
    SendData {
        address: Address,
        index: u16,
        binary: bool,
    },
    Extended {
        target: Target,
        body: &'a str,
    },
}

impl<'a> Command<'a> {
    pub const fn acknowledge(address: Address) -> Self {
        Self::Acknowledge {
            target: Target::Address(address),
        }
    }

    pub const fn address_query() -> Self {
        Self::AddressQuery
    }

    pub const fn send_identification(address: Address) -> Self {
        Self::SendIdentification {
            target: Target::Address(address),
        }
    }

    pub const fn change_address(address: Address, new_address: Address) -> Self {
        Self::ChangeAddress {
            address,
            new_address,
        }
    }

    pub const fn start_measurement(address: Address, kind: MeasurementKind) -> Self {
        Self::StartMeasurement {
            address,
            kind,
            identify: false,
            parameter: None,
        }
    }

    pub const fn identify_measurement(address: Address, kind: MeasurementKind) -> Self {
        Self::StartMeasurement {
            address,
            kind,
            identify: true,
            parameter: None,
        }
    }

    pub const fn metadata_parameter(
        address: Address,
        kind: MeasurementKind,
        parameter: u16,
    ) -> Self {
        Self::StartMeasurement {
            address,
            kind,
            identify: true,
            parameter: Some(parameter),
        }
    }

    pub const fn send_data(address: Address, index: u16) -> Self {
        Self::SendData {
            address,
            index,
            binary: false,
        }
    }

    pub const fn send_binary_data(address: Address, index: u16) -> Self {
        Self::SendData {
            address,
            index,
            binary: true,
        }
    }

    pub const fn extended(address: Address, body: &'a str) -> Self {
        Self::Extended {
            target: Target::Address(address),
            body,
        }
    }

    pub fn parse(input: &'a [u8]) -> Result<Self> {
        parse_command(input)
    }

    pub fn parse_basic(input: &'a [u8]) -> Result<Self> {
        parse_basic_command(input)
    }

    pub fn parse_extended(input: &'a [u8]) -> Result<Self> {
        parse_extended_command(input)
    }

    pub fn target(self) -> Target {
        match self {
            Self::Acknowledge { target }
            | Self::SendIdentification { target }
            | Self::Extended { target, .. } => target,
            Self::AddressQuery => Target::Query,
            Self::ChangeAddress { address, .. }
            | Self::StartMeasurement { address, .. }
            | Self::SendData { address, .. } => Target::Address(address),
        }
    }

    pub fn validate(self) -> Result<()> {
        match self {
            Self::AddressQuery => Ok(()),
            Self::Acknowledge { target } => {
                if target.address().is_some() {
                    Ok(())
                } else {
                    Err(Error::InvalidCommand)
                }
            }
            Self::SendIdentification { target } | Self::Extended { target, .. } => {
                if target.address().is_some() {
                    Ok(())
                } else {
                    Err(Error::InvalidCommand)
                }
            }
            Self::ChangeAddress { .. } => Ok(()),
            Self::StartMeasurement {
                kind,
                identify,
                parameter,
                ..
            } => {
                validate_measurement_kind(kind)?;
                if parameter.is_some() && !identify {
                    return Err(Error::InvalidCommand);
                }
                if let Some(parameter) = parameter {
                    if !(MIN_METADATA_PARAMETER..=MAX_METADATA_PARAMETER).contains(&parameter) {
                        return Err(Error::InvalidNumber);
                    }
                } else if identify && matches!(kind, MeasurementKind::Continuous { .. }) {
                    return Err(Error::InvalidCommand);
                }
                Ok(())
            }
            Self::SendData { index, .. } => {
                if index > MAX_HIGH_VOLUME_ASCII_VALUES {
                    Err(Error::InvalidNumber)
                } else {
                    Ok(())
                }
            }
        }?;

        if let Self::Extended { body, .. } = self {
            ensure_printable(body.as_bytes())?;
            if body.is_empty() || body.as_bytes().contains(&b'!') {
                return Err(Error::InvalidCommand);
            }
        }

        Ok(())
    }

    pub fn write_to<const N: usize>(self, out: &mut String<N>) -> Result<()> {
        self.validate()?;
        match self {
            Self::AddressQuery => {
                push_byte(out, b'?')?;
                push_byte(out, b'!')?;
            }
            Self::Acknowledge { target } => {
                push_byte(out, target.as_byte())?;
                push_byte(out, b'!')?;
            }
            Self::SendIdentification { target } => {
                push_byte(out, target.as_byte())?;
                push_byte(out, b'I')?;
                push_byte(out, b'!')?;
            }
            Self::ChangeAddress {
                address,
                new_address,
            } => {
                push_byte(out, address.as_byte())?;
                push_str(out, "A")?;
                push_byte(out, new_address.as_byte())?;
                push_byte(out, b'!')?;
            }
            Self::StartMeasurement {
                address,
                kind,
                identify,
                parameter,
            } => {
                push_byte(out, address.as_byte())?;
                if identify {
                    push_byte(out, b'I')?;
                }
                write_measurement_kind(kind, out)?;
                if let Some(parameter) = parameter {
                    push_byte(out, b'_')?;
                    push_fixed_digits(out, parameter, 3)?;
                }
                push_byte(out, b'!')?;
            }
            Self::SendData {
                address,
                index,
                binary,
            } => {
                push_byte(out, address.as_byte())?;
                if binary {
                    push_str(out, "DB")?;
                } else {
                    push_byte(out, b'D')?;
                }
                push_u16(out, index)?;
                push_byte(out, b'!')?;
            }
            Self::Extended { target, body } => {
                push_byte(out, target.as_byte())?;
                push_str(out, body)?;
                push_byte(out, b'!')?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
struct CommandParts<'a> {
    target: Target,
    body: &'a str,
}

pub fn parse_command(input: &[u8]) -> Result<Command<'_>> {
    let parts = split_command(input)?;
    match parse_basic_command_parts(parts) {
        Ok(command) => Ok(command),
        Err(Error::UnsupportedCommand) => parse_extended_command_parts(parts, false),
        Err(error) => Err(error),
    }
}

pub fn parse_basic_command(input: &[u8]) -> Result<Command<'_>> {
    let parts = split_command(input)?;
    parse_basic_command_parts(parts)
}

pub fn parse_extended_command(input: &[u8]) -> Result<Command<'_>> {
    let parts = split_command(input)?;
    parse_extended_command_parts(parts, false)
}

pub fn parse_extended_command_allowing_reserved_prefix(input: &[u8]) -> Result<Command<'_>> {
    let parts = split_command(input)?;
    parse_extended_command_parts(parts, true)
}

fn split_command(input: &[u8]) -> Result<CommandParts<'_>> {
    if input.is_empty() {
        return Err(Error::Empty);
    }
    if input[input.len() - 1] != b'!' {
        return Err(Error::MissingTerminator);
    }

    let command = &input[..input.len() - 1];
    if command.is_empty() {
        return Err(Error::InvalidCommand);
    }
    for &byte in command {
        if !byte.is_ascii() {
            return Err(Error::NonAscii);
        }
        if !is_printable(byte) {
            return Err(Error::NonPrintable);
        }
    }

    let target = match command[0] {
        b'?' => Target::Query,
        byte => Target::Address(Address::new(byte)?),
    };
    let body = str::from_utf8(&command[1..]).map_err(|_| Error::NonAscii)?;

    Ok(CommandParts { target, body })
}

fn parse_basic_command_parts<'a>(parts: CommandParts<'a>) -> Result<Command<'a>> {
    let target = parts.target;
    let body = parts.body;

    if body.is_empty() {
        return if matches!(target, Target::Query) {
            Ok(Command::AddressQuery)
        } else {
            Ok(Command::Acknowledge { target })
        };
    }

    let Some(address) = target.address() else {
        return Err(Error::InvalidCommand);
    };

    if body == "I" {
        return Ok(Command::SendIdentification { target });
    }

    let bytes = body.as_bytes();
    if body.starts_with('A') {
        if bytes.len() != 2 {
            return Err(Error::InvalidCommand);
        }
        return Ok(Command::ChangeAddress {
            address,
            new_address: Address::new(bytes[1])?,
        });
    }

    if let Some(rest) = body.strip_prefix("DB") {
        let index = parse_data_index(rest)?;
        return Ok(Command::SendData {
            address,
            index,
            binary: true,
        });
    }

    if let Some(rest) = body.strip_prefix('D') {
        let index = parse_data_index(rest)?;
        return Ok(Command::SendData {
            address,
            index,
            binary: false,
        });
    }

    if let Some(rest) = body.strip_prefix('I') {
        let (base, parameter) = match rest.split_once('_') {
            Some((base, parameter)) => (base, Some(parse_fixed_u16(parameter, 3)?)),
            None => (rest, None),
        };
        if let Some(parameter) = parameter {
            if !(MIN_METADATA_PARAMETER..=MAX_METADATA_PARAMETER).contains(&parameter) {
                return Err(Error::InvalidNumber);
            }
        }
        let kind = match parse_measurement_kind(base, true) {
            Ok(kind) => kind,
            Err(_) if is_reserved_command_body(base) || base.is_empty() => {
                return Err(Error::InvalidCommand);
            }
            Err(_) => return Err(Error::UnsupportedCommand),
        };
        if parameter.is_none() && matches!(kind, MeasurementKind::Continuous { .. }) {
            return Err(Error::InvalidCommand);
        }
        return Ok(Command::StartMeasurement {
            address,
            kind,
            identify: true,
            parameter,
        });
    }

    match parse_measurement_kind(body, false) {
        Ok(kind) => Ok(Command::StartMeasurement {
            address,
            kind,
            identify: false,
            parameter: None,
        }),
        Err(_) if is_reserved_command_body(body) => Err(Error::InvalidCommand),
        Err(_) => Err(Error::UnsupportedCommand),
    }
}

fn parse_extended_command_parts(
    parts: CommandParts<'_>,
    allow_reserved: bool,
) -> Result<Command<'_>> {
    if parts.target.address().is_none() {
        return Err(Error::InvalidCommand);
    }
    if parts.body.is_empty() {
        return Err(Error::InvalidCommand);
    }
    if !allow_reserved && is_reserved_command_body(parts.body) {
        return Err(Error::InvalidCommand);
    }
    if parts.body.as_bytes().contains(&b'!') {
        return Err(Error::InvalidCommand);
    }
    Ok(Command::Extended {
        target: parts.target,
        body: parts.body,
    })
}

fn is_reserved_command_body(body: &str) -> bool {
    matches!(
        body.as_bytes().first(),
        Some(b'A' | b'C' | b'D' | b'H' | b'I' | b'M' | b'R' | b'V')
    )
}

fn validate_measurement_kind(kind: MeasurementKind) -> Result<()> {
    match kind {
        MeasurementKind::Measurement { index, .. }
        | MeasurementKind::Concurrent { index, .. }
        | MeasurementKind::Continuous { index, .. } => {
            if index <= 9 {
                Ok(())
            } else {
                Err(Error::InvalidDigit)
            }
        }
        MeasurementKind::Verification
        | MeasurementKind::HighVolumeAscii
        | MeasurementKind::HighVolumeBinary => Ok(()),
    }
}

fn parse_measurement_kind(body: &str, allow_parameter_only: bool) -> Result<MeasurementKind> {
    match body {
        "M" => {
            return Ok(MeasurementKind::Measurement {
                index: 0,
                crc: false,
            });
        }
        "MC" => {
            return Ok(MeasurementKind::Measurement {
                index: 0,
                crc: true,
            });
        }
        "V" => return Ok(MeasurementKind::Verification),
        "C" => {
            return Ok(MeasurementKind::Concurrent {
                index: 0,
                crc: false,
            });
        }
        "CC" => {
            return Ok(MeasurementKind::Concurrent {
                index: 0,
                crc: true,
            });
        }
        "HA" => return Ok(MeasurementKind::HighVolumeAscii),
        "HB" => return Ok(MeasurementKind::HighVolumeBinary),
        _ => {}
    }

    let bytes = body.as_bytes();
    match bytes {
        [b'M', digit @ b'1'..=b'9'] => Ok(MeasurementKind::Measurement {
            index: digit - b'0',
            crc: false,
        }),
        [b'M', b'C', digit @ b'1'..=b'9'] => Ok(MeasurementKind::Measurement {
            index: digit - b'0',
            crc: true,
        }),
        [b'C', digit @ b'1'..=b'9'] => Ok(MeasurementKind::Concurrent {
            index: digit - b'0',
            crc: false,
        }),
        [b'C', b'C', digit @ b'1'..=b'9'] => Ok(MeasurementKind::Concurrent {
            index: digit - b'0',
            crc: true,
        }),
        [b'R', digit @ b'0'..=b'9'] if allow_parameter_only => Ok(MeasurementKind::Continuous {
            index: digit - b'0',
            crc: false,
        }),
        [b'R', b'C', digit @ b'0'..=b'9'] if allow_parameter_only => {
            Ok(MeasurementKind::Continuous {
                index: digit - b'0',
                crc: true,
            })
        }
        [b'R', digit @ b'0'..=b'9'] => Ok(MeasurementKind::Continuous {
            index: digit - b'0',
            crc: false,
        }),
        [b'R', b'C', digit @ b'0'..=b'9'] => Ok(MeasurementKind::Continuous {
            index: digit - b'0',
            crc: true,
        }),
        _ => Err(Error::InvalidCommand),
    }
}

fn write_measurement_kind<const N: usize>(
    kind: MeasurementKind,
    out: &mut String<N>,
) -> Result<()> {
    match kind {
        MeasurementKind::Measurement { index, crc } => {
            push_byte(out, b'M')?;
            if crc {
                push_byte(out, b'C')?;
            }
            if index != 0 {
                push_digit(out, index)?;
            }
        }
        MeasurementKind::Verification => push_byte(out, b'V')?,
        MeasurementKind::Concurrent { index, crc } => {
            push_byte(out, b'C')?;
            if crc {
                push_byte(out, b'C')?;
            }
            if index != 0 {
                push_digit(out, index)?;
            }
        }
        MeasurementKind::Continuous { index, crc } => {
            push_byte(out, b'R')?;
            if crc {
                push_byte(out, b'C')?;
            }
            push_digit(out, index)?;
        }
        MeasurementKind::HighVolumeAscii => push_str(out, "HA")?,
        MeasurementKind::HighVolumeBinary => push_str(out, "HB")?,
    }
    Ok(())
}

#[derive(Clone, Eq, PartialEq, Hash)]
pub struct AsciiValue {
    inner: String<MAX_ASCII_VALUE_CHARS>,
}

impl AsciiValue {
    pub fn new(value: &str) -> Result<Self> {
        validate_ascii_value(value)?;
        let mut inner = String::new();
        push_str(&mut inner, value)?;
        Ok(Self { inner })
    }

    pub fn as_str(&self) -> &str {
        self.inner.as_str()
    }
}

impl fmt::Debug for AsciiValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("AsciiValue").field(&self.as_str()).finish()
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for AsciiValue {
    fn format(&self, fmt: defmt::Formatter) {
        defmt::write!(fmt, "{}", self.as_str())
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for AsciiValue {
    fn serialize<S>(&self, serializer: S) -> core::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for AsciiValue {
    fn deserialize<D>(deserializer: D) -> core::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = <&str as serde::Deserialize>::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

impl TryFrom<&str> for AsciiValue {
    type Error = Error;

    fn try_from(value: &str) -> Result<Self> {
        Self::new(value)
    }
}

fn validate_ascii_value(value: &str) -> Result<()> {
    let bytes = value.as_bytes();
    if bytes.len() < 2 || bytes.len() > MAX_ASCII_VALUE_CHARS {
        return Err(Error::InvalidValue);
    }
    if !matches!(bytes[0], b'+' | b'-') {
        return Err(Error::InvalidValue);
    }

    let mut digits = 0usize;
    let mut decimal_points = 0usize;
    for &byte in &bytes[1..] {
        match byte {
            b'0'..=b'9' => digits += 1,
            b'.' => decimal_points += 1,
            _ => return Err(Error::InvalidValue),
        }
    }

    if digits == 0 || digits > MAX_ASCII_VALUE_DIGITS || decimal_points > 1 {
        return Err(Error::InvalidValue);
    }
    Ok(())
}

pub fn parse_ascii_values<const N: usize>(
    values: &str,
    out: &mut Vec<AsciiValue, N>,
) -> Result<()> {
    if values.is_empty() {
        return Ok(());
    }

    let bytes = values.as_bytes();
    let mut start = 0usize;
    while start < bytes.len() {
        if !matches!(bytes[start], b'+' | b'-') {
            return Err(Error::InvalidValue);
        }

        let mut end = start + 1;
        while end < bytes.len() && !matches!(bytes[end], b'+' | b'-') {
            end += 1;
        }

        let value = AsciiValue::new(&values[start..end])?;
        out.push(value).map_err(|_| Error::TooManyValues)?;
        start = end;
    }

    Ok(())
}

pub fn ascii_values_len(values: &[AsciiValue]) -> usize {
    values.iter().map(|value| value.as_str().len()).sum()
}

pub fn validate_values_field_len(values_len: usize, limit: ValuesFieldLimit) -> Result<()> {
    if values_len > limit.max_chars() {
        Err(Error::InvalidLength)
    } else {
        Ok(())
    }
}

pub fn fragment_ascii_values<'a, const N: usize>(
    values: &'a [AsciiValue],
    limit: ValuesFieldLimit,
    out: &mut Vec<&'a [AsciiValue], N>,
) -> Result<()> {
    out.clear();
    if values.is_empty() {
        return Ok(());
    }

    let max_chars = limit.max_chars();
    let mut start = 0usize;
    let mut current_len = 0usize;

    for (index, value) in values.iter().enumerate() {
        let value_len = value.as_str().len();
        if value_len > max_chars {
            return Err(Error::InvalidValue);
        }

        if current_len != 0 && current_len + value_len > max_chars {
            out.push(&values[start..index])
                .map_err(|_| Error::TooManyValues)?;
            start = index;
            current_len = 0;
        }

        current_len += value_len;
    }

    out.push(&values[start..])
        .map_err(|_| Error::TooManyValues)?;
    Ok(())
}

pub fn ascii_values_fragment(
    values: &[AsciiValue],
    limit: ValuesFieldLimit,
    fragment_index: u16,
) -> Result<&[AsciiValue]> {
    if values.is_empty() {
        return Ok(values);
    }

    let max_chars = limit.max_chars();
    let mut start = 0usize;
    let mut current_len = 0usize;
    let mut current_fragment = 0u16;

    for (index, value) in values.iter().enumerate() {
        let value_len = value.as_str().len();
        if value_len > max_chars {
            return Err(Error::InvalidValue);
        }

        if current_len != 0 && current_len + value_len > max_chars {
            if current_fragment == fragment_index {
                return Ok(&values[start..index]);
            }
            current_fragment = current_fragment.saturating_add(1);
            start = index;
            current_len = 0;
        }

        current_len += value_len;
    }

    if current_fragment == fragment_index {
        Ok(&values[start..])
    } else {
        Ok(&values[values.len()..])
    }
}

pub fn metadata_response_data_len(fields: &[&str]) -> Result<usize> {
    if fields.len() < 2 {
        return Err(Error::InvalidValue);
    }

    let mut len = 2usize; // Address plus terminating semicolon.
    for field in fields {
        ensure_metadata_field(field.as_bytes())?;
        len = len
            .checked_add(1)
            .and_then(|value| value.checked_add(field.len()))
            .ok_or(Error::InvalidLength)?;
    }
    Ok(len)
}

pub fn validate_metadata_response_len(data_len: usize) -> Result<()> {
    if data_len > MAX_METADATA_RESPONSE_CHARS {
        Err(Error::InvalidLength)
    } else {
        Ok(())
    }
}

pub fn validate_extended_text_line(line: &str) -> Result<()> {
    validate_extended_text_line_bytes(line.as_bytes())
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Version {
    pub major: u8,
    pub minor: u8,
}

impl Version {
    pub const fn new(major: u8, minor: u8) -> Self {
        Self { major, minor }
    }

    pub const fn is_at_least(self, major: u8, minor: u8) -> bool {
        self.major > major || (self.major == major && self.minor >= minor)
    }

    pub const fn requires_crc_support(self) -> bool {
        self.is_at_least(1, 3)
    }

    pub const fn requires_metadata_support(self) -> bool {
        self.is_at_least(1, 4)
    }

    pub fn parse_digits(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 2 || !bytes[0].is_ascii_digit() || !bytes[1].is_ascii_digit() {
            return Err(Error::InvalidNumber);
        }
        Ok(Self {
            major: bytes[0] - b'0',
            minor: bytes[1] - b'0',
        })
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Identification<'a> {
    pub address: Address,
    pub compatibility: Version,
    pub vendor: &'a str,
    pub model: &'a str,
    pub sensor_version: &'a str,
    pub extra: &'a str,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MeasurementStatus {
    pub address: Address,
    pub seconds: u16,
    pub count: u16,
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct DataResponse<const N: usize = 40> {
    pub address: Address,
    pub values: Vec<AsciiValue, N>,
    pub crc: Option<u16>,
    pub raw_values_len: usize,
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MetadataResponse<'a, const N: usize = 16> {
    pub address: Address,
    pub fields: Vec<&'a str, N>,
    pub crc: Option<u16>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ExtendedTextResponse<'a, const N: usize = 8> {
    pub address: Address,
    pub lines: Vec<&'a str, N>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BinaryDataType {
    InvalidRequest,
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
}

impl BinaryDataType {
    pub const fn code(self) -> u8 {
        match self {
            Self::InvalidRequest => 0,
            Self::I8 => 1,
            Self::U8 => 2,
            Self::I16 => 3,
            Self::U16 => 4,
            Self::I32 => 5,
            Self::U32 => 6,
            Self::I64 => 7,
            Self::U64 => 8,
            Self::F32 => 9,
            Self::F64 => 10,
        }
    }

    pub const fn value_size(self) -> usize {
        match self {
            Self::InvalidRequest => 0,
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::I64 | Self::U64 | Self::F64 => 8,
        }
    }
}

impl TryFrom<u8> for BinaryDataType {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::InvalidRequest),
            1 => Ok(Self::I8),
            2 => Ok(Self::U8),
            3 => Ok(Self::I16),
            4 => Ok(Self::U16),
            5 => Ok(Self::I32),
            6 => Ok(Self::U32),
            7 => Ok(Self::I64),
            8 => Ok(Self::U64),
            9 => Ok(Self::F32),
            10 => Ok(Self::F64),
            _ => Err(Error::UnsupportedDataType),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BinaryValue {
    I8(i8),
    U8(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F32(f32),
    F64(f64),
}

impl BinaryValue {
    pub const fn data_type(&self) -> BinaryDataType {
        match self {
            Self::I8(_) => BinaryDataType::I8,
            Self::U8(_) => BinaryDataType::U8,
            Self::I16(_) => BinaryDataType::I16,
            Self::U16(_) => BinaryDataType::U16,
            Self::I32(_) => BinaryDataType::I32,
            Self::U32(_) => BinaryDataType::U32,
            Self::I64(_) => BinaryDataType::I64,
            Self::U64(_) => BinaryDataType::U64,
            Self::F32(_) => BinaryDataType::F32,
            Self::F64(_) => BinaryDataType::F64,
        }
    }

    pub const fn encoded_len(&self) -> usize {
        self.data_type().value_size()
    }

    pub fn write_payload<const N: usize>(&self, out: &mut Vec<u8, N>) -> Result<()> {
        match self {
            Self::I8(value) => out.push(*value as u8).map_err(|_| Error::TooLong),
            Self::U8(value) => out.push(*value).map_err(|_| Error::TooLong),
            Self::I16(value) => out
                .extend_from_slice(&value.to_le_bytes())
                .map_err(|_| Error::TooLong),
            Self::U16(value) => out
                .extend_from_slice(&value.to_le_bytes())
                .map_err(|_| Error::TooLong),
            Self::I32(value) => out
                .extend_from_slice(&value.to_le_bytes())
                .map_err(|_| Error::TooLong),
            Self::U32(value) => out
                .extend_from_slice(&value.to_le_bytes())
                .map_err(|_| Error::TooLong),
            Self::I64(value) => out
                .extend_from_slice(&value.to_le_bytes())
                .map_err(|_| Error::TooLong),
            Self::U64(value) => out
                .extend_from_slice(&value.to_le_bytes())
                .map_err(|_| Error::TooLong),
            Self::F32(value) => out
                .extend_from_slice(&value.to_le_bytes())
                .map_err(|_| Error::TooLong),
            Self::F64(value) => out
                .extend_from_slice(&value.to_le_bytes())
                .map_err(|_| Error::TooLong),
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct BinaryPacket<'a> {
    pub address: Address,
    pub packet_size: u16,
    pub data_type: BinaryDataType,
    pub payload: &'a [u8],
    pub crc: u16,
}

impl<'a> BinaryPacket<'a> {
    pub fn parse(input: &'a [u8]) -> Result<Self> {
        parse_binary_packet(input)
    }

    pub fn decode_values<const N: usize>(&self) -> Result<Vec<BinaryValue, N>> {
        let size = self.data_type.value_size();
        if size == 0 {
            if self.payload.is_empty() {
                return Ok(Vec::new());
            }
            return Err(Error::PacketSizeMismatch);
        }
        if self.payload.len() % size != 0 {
            return Err(Error::PacketSizeMismatch);
        }

        let mut values = Vec::new();
        let mut offset = 0usize;
        while offset < self.payload.len() {
            let value =
                match self.data_type {
                    BinaryDataType::InvalidRequest => return Err(Error::PacketSizeMismatch),
                    BinaryDataType::I8 => BinaryValue::I8(self.payload[offset] as i8),
                    BinaryDataType::U8 => BinaryValue::U8(self.payload[offset]),
                    BinaryDataType::I16 => BinaryValue::I16(i16::from_le_bytes(
                        fixed_payload_bytes(self.payload, offset)?,
                    )),
                    BinaryDataType::U16 => BinaryValue::U16(u16::from_le_bytes(
                        fixed_payload_bytes(self.payload, offset)?,
                    )),
                    BinaryDataType::I32 => BinaryValue::I32(i32::from_le_bytes(
                        fixed_payload_bytes(self.payload, offset)?,
                    )),
                    BinaryDataType::U32 => BinaryValue::U32(u32::from_le_bytes(
                        fixed_payload_bytes(self.payload, offset)?,
                    )),
                    BinaryDataType::I64 => BinaryValue::I64(i64::from_le_bytes(
                        fixed_payload_bytes(self.payload, offset)?,
                    )),
                    BinaryDataType::U64 => BinaryValue::U64(u64::from_le_bytes(
                        fixed_payload_bytes(self.payload, offset)?,
                    )),
                    BinaryDataType::F32 => BinaryValue::F32(f32::from_le_bytes(
                        fixed_payload_bytes(self.payload, offset)?,
                    )),
                    BinaryDataType::F64 => BinaryValue::F64(f64::from_le_bytes(
                        fixed_payload_bytes(self.payload, offset)?,
                    )),
                };
            values.push(value).map_err(|_| Error::TooManyValues)?;
            offset += size;
        }
        Ok(values)
    }
}

fn fixed_payload_bytes<const N: usize>(payload: &[u8], offset: usize) -> Result<[u8; N]> {
    let range_end = offset.saturating_add(N);
    let Some(bytes) = payload.get(offset..range_end) else {
        return Err(Error::PacketSizeMismatch);
    };
    let mut out = [0; N];
    out.copy_from_slice(bytes);
    Ok(out)
}

pub fn parse_ack_response(input: &[u8]) -> Result<Address> {
    let line = strip_crlf(input)?;
    if line.len() != 1 {
        return Err(Error::InvalidLength);
    }
    Address::new(line[0])
}

pub fn parse_identification_response(input: &[u8]) -> Result<Identification<'_>> {
    let line = strip_crlf(input)?;
    if line.len() < 20 || line.len() > 33 {
        return Err(Error::InvalidLength);
    }
    ensure_printable(line)?;
    let address = Address::new(line[0])?;
    let compatibility = Version::parse_digits(&line[1..3])?;
    let vendor = str::from_utf8(&line[3..11]).map_err(|_| Error::NonAscii)?;
    let model = str::from_utf8(&line[11..17]).map_err(|_| Error::NonAscii)?;
    let sensor_version = str::from_utf8(&line[17..20]).map_err(|_| Error::NonAscii)?;
    let extra = str::from_utf8(&line[20..]).map_err(|_| Error::NonAscii)?;
    Ok(Identification {
        address,
        compatibility,
        vendor,
        model,
        sensor_version,
        extra,
    })
}

pub fn parse_measurement_status_response(
    input: &[u8],
    width: MeasurementCountWidth,
) -> Result<MeasurementStatus> {
    let line = strip_crlf(input)?;
    let expected_len = 1 + 3 + width.digits();
    if line.len() != expected_len {
        return Err(Error::InvalidLength);
    }
    ensure_printable(line)?;
    let address = Address::new(line[0])?;
    let seconds = parse_fixed_u16_bytes(&line[1..4])?;
    let count = parse_fixed_u16_bytes(&line[4..])?;
    if count > width.max_count() {
        return Err(Error::InvalidNumber);
    }
    Ok(MeasurementStatus {
        address,
        seconds,
        count,
    })
}

pub fn parse_data_response<const N: usize>(
    input: &[u8],
    crc_expected: bool,
) -> Result<DataResponse<N>> {
    parse_data_response_limited(input, crc_expected, ValuesFieldLimit::Large)
}

pub fn parse_data_response_limited<const N: usize>(
    input: &[u8],
    crc_expected: bool,
    limit: ValuesFieldLimit,
) -> Result<DataResponse<N>> {
    let line = strip_crlf(input)?;
    if line.is_empty() {
        return Err(Error::InvalidLength);
    }

    let (data_part, crc) = split_and_check_crc(line, crc_expected)?;
    ensure_printable(data_part)?;
    let address = Address::new(data_part[0])?;
    let values_text = str::from_utf8(&data_part[1..]).map_err(|_| Error::NonAscii)?;
    validate_values_field_len(values_text.len(), limit)?;
    let mut values = Vec::new();
    parse_ascii_values(values_text, &mut values)?;
    Ok(DataResponse {
        address,
        values,
        crc,
        raw_values_len: values_text.len(),
    })
}

pub fn parse_metadata_response<'a, const N: usize>(
    input: &'a [u8],
    crc_expected: bool,
) -> Result<MetadataResponse<'a, N>> {
    let line = strip_crlf(input)?;
    if line.is_empty() {
        return Err(Error::InvalidLength);
    }

    let (data_part, crc) = split_and_check_crc(line, crc_expected)?;
    ensure_printable(data_part)?;
    validate_metadata_response_len(data_part.len())?;
    let address = Address::new(data_part[0])?;
    let fields_part = &data_part[1..];
    if fields_part.is_empty() {
        return Ok(MetadataResponse {
            address,
            fields: Vec::new(),
            crc,
        });
    }
    if fields_part[0] != b',' {
        return Err(Error::InvalidValue);
    }
    if fields_part[fields_part.len() - 1] != b';' {
        return Err(Error::MissingSemicolon);
    }

    let fields_str =
        str::from_utf8(&fields_part[1..fields_part.len() - 1]).map_err(|_| Error::NonAscii)?;
    let mut fields = Vec::new();
    for field in fields_str.split(',') {
        ensure_metadata_field(field.as_bytes())?;
        fields.push(field).map_err(|_| Error::TooManyFields)?;
    }
    if fields.len() < 2 {
        return Err(Error::InvalidValue);
    }

    Ok(MetadataResponse {
        address,
        fields,
        crc,
    })
}

pub fn parse_extended_text_response<'a, const N: usize>(
    input: &'a [u8],
) -> Result<ExtendedTextResponse<'a, N>> {
    if input.len() < 6 {
        return Err(Error::InvalidLength);
    }
    if input[input.len() - 1] != ETX {
        return Err(Error::MissingEtx);
    }

    let address = Address::new(input[0])?;
    if input[1] != STX {
        return Err(Error::MissingStx);
    }

    let text_end = input.len() - 1;
    let mut line_start = 2usize;
    let mut lines = Vec::new();
    while line_start < text_end {
        let Some(crlf_offset) = find_crlf(&input[line_start..text_end]) else {
            return Err(Error::MissingCrlf);
        };
        let line_end = line_start + crlf_offset;
        let line = &input[line_start..line_end];
        validate_extended_text_line_bytes(line)?;
        let text = str::from_utf8(line).map_err(|_| Error::NonAscii)?;
        lines.push(text).map_err(|_| Error::TooManyFields)?;
        line_start = line_end + 2;
    }

    if line_start != text_end {
        return Err(Error::MissingCrlf);
    }
    if lines.len() < 2 {
        return Err(Error::InvalidLength);
    }

    Ok(ExtendedTextResponse { address, lines })
}

pub fn parse_binary_packet(input: &[u8]) -> Result<BinaryPacket<'_>> {
    if input.len() < 6 {
        return Err(Error::InvalidLength);
    }

    let expected_crc = u16::from_le_bytes([input[input.len() - 2], input[input.len() - 1]]);
    let actual_crc = crc16(&input[..input.len() - 2]);
    if expected_crc != actual_crc {
        return Err(Error::CrcMismatch {
            expected: expected_crc,
            actual: actual_crc,
        });
    }

    let address = Address::new(input[0])?;
    let packet_size = u16::from_le_bytes([input[1], input[2]]);
    let data_type = BinaryDataType::try_from(input[3])?;
    if usize::from(packet_size) > MAX_HIGH_VOLUME_BINARY_PAYLOAD {
        return Err(Error::PayloadTooLarge);
    }
    let expected_len = 1 + 2 + 1 + usize::from(packet_size) + 2;
    if input.len() != expected_len {
        return Err(Error::PacketSizeMismatch);
    }
    validate_binary_packet_shape(data_type, usize::from(packet_size))?;

    Ok(BinaryPacket {
        address,
        packet_size,
        data_type,
        payload: &input[4..4 + usize::from(packet_size)],
        crc: expected_crc,
    })
}

pub fn write_ack_response<const N: usize>(address: Address, out: &mut String<N>) -> Result<()> {
    push_byte(out, address.as_byte())?;
    push_crlf(out)
}

pub fn write_identification_response<const N: usize>(
    address: Address,
    compatibility: Version,
    vendor: &str,
    model: &str,
    sensor_version: &str,
    extra: &str,
    out: &mut String<N>,
) -> Result<()> {
    if compatibility.major > 9
        || compatibility.minor > 9
        || vendor.len() != 8
        || model.len() != 6
        || sensor_version.len() != 3
        || extra.len() > 13
    {
        return Err(Error::InvalidLength);
    }
    ensure_printable(vendor.as_bytes())?;
    ensure_printable(model.as_bytes())?;
    ensure_printable(sensor_version.as_bytes())?;
    ensure_printable(extra.as_bytes())?;

    push_byte(out, address.as_byte())?;
    push_digit(out, compatibility.major)?;
    push_digit(out, compatibility.minor)?;
    push_str(out, vendor)?;
    push_str(out, model)?;
    push_str(out, sensor_version)?;
    push_str(out, extra)?;
    push_crlf(out)
}

pub fn write_measurement_status_response<const N: usize>(
    address: Address,
    seconds: u16,
    count: u16,
    width: MeasurementCountWidth,
    out: &mut String<N>,
) -> Result<()> {
    if seconds > 999 || count > width.max_count() {
        return Err(Error::InvalidNumber);
    }
    push_byte(out, address.as_byte())?;
    push_fixed_digits(out, seconds, 3)?;
    push_fixed_digits(out, count, width.digits())?;
    push_crlf(out)
}

pub fn write_data_response<const N: usize>(
    address: Address,
    values: &[AsciiValue],
    crc: bool,
    out: &mut String<N>,
) -> Result<()> {
    write_data_response_limited(address, values, crc, ValuesFieldLimit::Large, out)
}

pub fn write_data_response_limited<const N: usize>(
    address: Address,
    values: &[AsciiValue],
    crc: bool,
    limit: ValuesFieldLimit,
    out: &mut String<N>,
) -> Result<()> {
    validate_values_field_len(ascii_values_len(values), limit)?;
    push_byte(out, address.as_byte())?;
    for value in values {
        push_str(out, value.as_str())?;
    }
    if crc {
        let crc = crc16(out.as_bytes());
        push_crc(out, crc)?;
    }
    push_crlf(out)
}

pub fn write_metadata_response<const N: usize>(
    address: Address,
    fields: &[&str],
    crc: bool,
    out: &mut String<N>,
) -> Result<()> {
    validate_metadata_response_len(metadata_response_data_len(fields)?)?;
    push_byte(out, address.as_byte())?;
    for field in fields {
        push_byte(out, b',')?;
        push_str(out, field)?;
    }
    push_byte(out, b';')?;
    if crc {
        let crc = crc16(out.as_bytes());
        push_crc(out, crc)?;
    }
    push_crlf(out)
}

pub fn write_metadata_invalid_parameter_response<const N: usize>(
    address: Address,
    crc: bool,
    out: &mut String<N>,
) -> Result<()> {
    push_byte(out, address.as_byte())?;
    if crc {
        let crc = crc16(out.as_bytes());
        push_crc(out, crc)?;
    }
    push_crlf(out)
}

pub fn write_extended_text_response<const N: usize>(
    address: Address,
    lines: &[&str],
    out: &mut String<N>,
) -> Result<()> {
    if lines.len() < 2 {
        return Err(Error::InvalidLength);
    }
    for line in lines {
        validate_extended_text_line(line)?;
    }

    push_byte(out, address.as_byte())?;
    push_byte(out, STX)?;
    for line in lines {
        push_str(out, line)?;
        push_crlf(out)?;
    }
    push_byte(out, ETX)
}

pub fn write_binary_packet<const N: usize>(
    address: Address,
    data_type: BinaryDataType,
    payload: &[u8],
    out: &mut Vec<u8, N>,
) -> Result<()> {
    if payload.len() > MAX_HIGH_VOLUME_BINARY_PAYLOAD {
        return Err(Error::PayloadTooLarge);
    }
    validate_binary_packet_shape(data_type, payload.len())?;
    out.push(address.as_byte()).map_err(|_| Error::TooLong)?;
    let packet_size = (payload.len() as u16).to_le_bytes();
    out.extend_from_slice(&packet_size)
        .map_err(|_| Error::TooLong)?;
    out.push(data_type.code()).map_err(|_| Error::TooLong)?;
    out.extend_from_slice(payload).map_err(|_| Error::TooLong)?;
    let crc = crc16(out.as_slice()).to_le_bytes();
    out.extend_from_slice(&crc).map_err(|_| Error::TooLong)?;
    Ok(())
}

pub fn write_binary_values_packet<const N: usize>(
    address: Address,
    values: &[BinaryValue],
    out: &mut Vec<u8, N>,
) -> Result<()> {
    if values.is_empty() {
        return write_binary_packet(address, BinaryDataType::InvalidRequest, &[], out);
    }

    let data_type = values[0].data_type();
    let value_size = data_type.value_size();
    let payload_len = values
        .len()
        .checked_mul(value_size)
        .ok_or(Error::PayloadTooLarge)?;
    if payload_len > MAX_HIGH_VOLUME_BINARY_PAYLOAD {
        return Err(Error::PayloadTooLarge);
    }
    for value in values {
        if value.data_type() != data_type {
            return Err(Error::InvalidValue);
        }
    }

    out.push(address.as_byte()).map_err(|_| Error::TooLong)?;
    out.extend_from_slice(&(payload_len as u16).to_le_bytes())
        .map_err(|_| Error::TooLong)?;
    out.push(data_type.code()).map_err(|_| Error::TooLong)?;

    for value in values {
        value.write_payload(out)?;
    }

    let crc = crc16(out.as_slice()).to_le_bytes();
    out.extend_from_slice(&crc).map_err(|_| Error::TooLong)?;
    Ok(())
}

fn validate_binary_packet_shape(data_type: BinaryDataType, payload_len: usize) -> Result<()> {
    let value_size = data_type.value_size();
    if value_size == 0 {
        return if payload_len == 0 {
            Ok(())
        } else {
            Err(Error::InvalidValue)
        };
    }
    if payload_len == 0 {
        return Err(Error::InvalidValue);
    }
    if payload_len % value_size != 0 {
        return Err(Error::PacketSizeMismatch);
    }
    Ok(())
}

pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in bytes {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn encode_crc_ascii(crc: u16) -> [u8; 3] {
    [
        0x40 | ((crc >> 12) as u8),
        0x40 | (((crc >> 6) & 0x3f) as u8),
        0x40 | ((crc & 0x3f) as u8),
    ]
}

pub fn decode_crc_ascii(bytes: &[u8]) -> Result<u16> {
    if bytes.len() != 3 {
        return Err(Error::InvalidLength);
    }
    if bytes[0] < 0x40
        || bytes[0] > 0x4f
        || bytes[1] < 0x40
        || bytes[1] > 0x7f
        || bytes[2] < 0x40
        || bytes[2] > 0x7f
    {
        return Err(Error::InvalidCrc);
    }
    Ok((u16::from(bytes[0] & 0x0f) << 12)
        | (u16::from(bytes[1] & 0x3f) << 6)
        | u16::from(bytes[2] & 0x3f))
}

pub fn even_parity_bit_7e1(byte: u8) -> Result<bool> {
    if byte > 0x7f {
        return Err(Error::NonAscii);
    }
    Ok(byte.count_ones() % 2 == 1)
}

pub fn pack_7e1_as_8n1(byte: u8) -> Result<u8> {
    let parity = even_parity_bit_7e1(byte)?;
    Ok((byte & 0x7f) | if parity { 0x80 } else { 0 })
}

pub fn unpack_7e1_from_8n1(byte: u8) -> Result<u8> {
    let data = byte & 0x7f;
    let parity = byte & 0x80 != 0;
    if even_parity_bit_7e1(data)? != parity {
        return Err(Error::InvalidValue);
    }
    Ok(data)
}

fn strip_crlf(input: &[u8]) -> Result<&[u8]> {
    if input.len() < 2 {
        return Err(Error::MissingCrlf);
    }
    if input[input.len() - 2] != CR || input[input.len() - 1] != LF {
        return Err(Error::MissingCrlf);
    }
    Ok(&input[..input.len() - 2])
}

fn split_and_check_crc(line: &[u8], crc_expected: bool) -> Result<(&[u8], Option<u16>)> {
    if !crc_expected {
        return Ok((line, None));
    }
    if line.len() < 4 {
        return Err(Error::InvalidLength);
    }
    let crc_start = line.len() - 3;
    let data_part = &line[..crc_start];
    let expected = decode_crc_ascii(&line[crc_start..])?;
    let actual = crc16(data_part);
    if expected != actual {
        return Err(Error::CrcMismatch { expected, actual });
    }
    Ok((data_part, Some(expected)))
}

fn ensure_printable(bytes: &[u8]) -> Result<()> {
    for &byte in bytes {
        if !byte.is_ascii() {
            return Err(Error::NonAscii);
        }
        if !is_printable(byte) {
            return Err(Error::NonPrintable);
        }
    }
    Ok(())
}

fn ensure_metadata_field(bytes: &[u8]) -> Result<()> {
    ensure_printable(bytes)?;
    for &byte in bytes {
        if matches!(byte, b',' | b';') {
            return Err(Error::InvalidValue);
        }
    }
    Ok(())
}

fn validate_extended_text_line_bytes(bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_EXTENDED_TEXT_LINE_CHARS {
        return Err(Error::InvalidLength);
    }
    ensure_printable(bytes)
}

fn find_crlf(bytes: &[u8]) -> Option<usize> {
    bytes
        .windows(2)
        .position(|window| window[0] == CR && window[1] == LF)
}

fn parse_fixed_u16(input: &str, digits: usize) -> Result<u16> {
    if input.len() != digits {
        return Err(Error::InvalidLength);
    }
    parse_fixed_u16_bytes(input.as_bytes())
}

fn parse_fixed_u16_bytes(input: &[u8]) -> Result<u16> {
    if input.is_empty() {
        return Err(Error::InvalidLength);
    }
    let mut value = 0u16;
    for &byte in input {
        if !byte.is_ascii_digit() {
            return Err(Error::InvalidDigit);
        }
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(u16::from(byte - b'0')))
            .ok_or(Error::InvalidNumber)?;
    }
    Ok(value)
}

fn parse_u16_decimal(input: &str) -> Result<u16> {
    if input.is_empty() {
        return Err(Error::InvalidLength);
    }
    parse_fixed_u16_bytes(input.as_bytes())
}

fn parse_data_index(input: &str) -> Result<u16> {
    if input.is_empty() {
        return Err(Error::InvalidLength);
    }
    if input.len() > 1 && input.as_bytes()[0] == b'0' {
        return Err(Error::InvalidNumber);
    }
    let index = parse_u16_decimal(input)?;
    if index > MAX_HIGH_VOLUME_ASCII_VALUES {
        return Err(Error::InvalidNumber);
    }
    Ok(index)
}

fn push_str<const N: usize>(out: &mut String<N>, value: &str) -> Result<()> {
    out.push_str(value).map_err(|_| Error::TooLong)
}

fn push_byte<const N: usize>(out: &mut String<N>, byte: u8) -> Result<()> {
    out.push(byte as char).map_err(|_| Error::TooLong)
}

fn push_digit<const N: usize>(out: &mut String<N>, digit: u8) -> Result<()> {
    if digit > 9 {
        return Err(Error::InvalidDigit);
    }
    push_byte(out, b'0' + digit)
}

fn push_fixed_digits<const N: usize>(out: &mut String<N>, value: u16, digits: usize) -> Result<()> {
    if digits == 0 || digits > 5 {
        return Err(Error::InvalidLength);
    }
    let mut divisor = 1u32;
    for _ in 1..digits {
        divisor *= 10;
    }
    if u32::from(value) >= divisor * 10 {
        return Err(Error::InvalidNumber);
    }
    let mut remaining = u32::from(value);
    while divisor > 0 {
        let digit = remaining / divisor;
        push_digit(out, digit as u8)?;
        remaining %= divisor;
        divisor /= 10;
    }
    Ok(())
}

fn push_u16<const N: usize>(out: &mut String<N>, value: u16) -> Result<()> {
    if value >= 1000 {
        push_digit(out, (value / 1000) as u8)?;
        push_digit(out, ((value / 100) % 10) as u8)?;
        push_digit(out, ((value / 10) % 10) as u8)?;
        push_digit(out, (value % 10) as u8)?;
    } else if value >= 100 {
        push_digit(out, (value / 100) as u8)?;
        push_digit(out, ((value / 10) % 10) as u8)?;
        push_digit(out, (value % 10) as u8)?;
    } else if value >= 10 {
        push_digit(out, (value / 10) as u8)?;
        push_digit(out, (value % 10) as u8)?;
    } else {
        push_digit(out, value as u8)?;
    }
    Ok(())
}

fn push_crc<const N: usize>(out: &mut String<N>, crc: u16) -> Result<()> {
    let encoded = encode_crc_ascii(crc);
    push_byte(out, encoded[0])?;
    push_byte(out, encoded[1])?;
    push_byte(out, encoded[2])
}

fn push_crlf<const N: usize>(out: &mut String<N>) -> Result<()> {
    push_byte(out, CR)?;
    push_byte(out, LF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn parses_basic_commands() {
        assert_eq!(
            Command::parse(b"0!").unwrap(),
            Command::Acknowledge {
                target: Target::Address(Address::zero())
            }
        );
        assert_eq!(Command::parse(b"?!").unwrap(), Command::AddressQuery);
        assert_eq!(
            Command::parse(b"0A1!").unwrap(),
            Command::ChangeAddress {
                address: Address::zero(),
                new_address: Address::new(b'1').unwrap()
            }
        );
        assert_eq!(
            Command::parse(b"0D999!").unwrap(),
            Command::SendData {
                address: Address::zero(),
                index: 999,
                binary: false
            }
        );
        assert_eq!(
            Command::parse(b"1DB2!").unwrap(),
            Command::SendData {
                address: Address::new(b'1').unwrap(),
                index: 2,
                binary: true
            }
        );
        assert_eq!(Command::parse(b"0D01!"), Err(Error::InvalidNumber));
        assert_eq!(Command::parse(b"0DB001!"), Err(Error::InvalidNumber));
    }

    #[test]
    fn separates_basic_and_extended_command_parsing() {
        assert_eq!(
            parse_command(b"0XHELP!").unwrap(),
            Command::Extended {
                target: Target::Address(Address::zero()),
                body: "XHELP"
            }
        );
        assert_eq!(
            parse_command(b"0BESPOKE!").unwrap(),
            Command::Extended {
                target: Target::Address(Address::zero()),
                body: "BESPOKE"
            }
        );
        assert_eq!(
            parse_basic_command(b"0BESPOKE!").unwrap_err(),
            Error::UnsupportedCommand
        );
        assert_eq!(
            parse_extended_command(b"0XHELP!").unwrap(),
            Command::Extended {
                target: Target::Address(Address::zero()),
                body: "XHELP"
            }
        );
        assert_eq!(
            parse_extended_command_allowing_reserved_prefix(b"0MRESERVED!").unwrap(),
            Command::Extended {
                target: Target::Address(Address::zero()),
                body: "MRESERVED"
            }
        );
    }

    #[test]
    fn malformed_reserved_commands_do_not_fall_back_to_extended() {
        let invalid = [
            b"0M0!".as_slice(),
            b"0MC0!".as_slice(),
            b"0C0!".as_slice(),
            b"0CC0!".as_slice(),
            b"0R!".as_slice(),
            b"0RC!".as_slice(),
            b"0V1!".as_slice(),
            b"0HA1!".as_slice(),
            b"0HB1!".as_slice(),
            b"0A!".as_slice(),
            b"0ABC!".as_slice(),
            b"0IM0!".as_slice(),
            b"0IR0!".as_slice(),
            b"0IZ!".as_slice(),
            b"0IABC!".as_slice(),
        ];

        for command in invalid {
            assert_eq!(parse_command(command).unwrap_err(), Error::InvalidCommand);
        }
    }

    #[test]
    fn parses_measurement_commands() {
        assert_eq!(
            Command::parse(b"0MC9!").unwrap(),
            Command::StartMeasurement {
                address: Address::zero(),
                kind: MeasurementKind::Measurement {
                    index: 9,
                    crc: true
                },
                identify: false,
                parameter: None
            }
        );
        assert_eq!(
            Command::parse(b"8IC5!").unwrap(),
            Command::StartMeasurement {
                address: Address::new(b'8').unwrap(),
                kind: MeasurementKind::Concurrent {
                    index: 5,
                    crc: false
                },
                identify: true,
                parameter: None
            }
        );
        assert_eq!(
            Command::parse(b"0ICC_001!").unwrap(),
            Command::StartMeasurement {
                address: Address::zero(),
                kind: MeasurementKind::Concurrent {
                    index: 0,
                    crc: true
                },
                identify: true,
                parameter: Some(1)
            }
        );
        assert_eq!(
            Command::parse(b"0IRC9_099!").unwrap(),
            Command::StartMeasurement {
                address: Address::zero(),
                kind: MeasurementKind::Continuous {
                    index: 9,
                    crc: true
                },
                identify: true,
                parameter: Some(99)
            }
        );
    }

    #[test]
    fn encodes_commands() {
        let mut out: String<16> = String::new();
        Command::StartMeasurement {
            address: Address::new(b'8').unwrap(),
            kind: MeasurementKind::Concurrent {
                index: 5,
                crc: false,
            },
            identify: true,
            parameter: None,
        }
        .write_to(&mut out)
        .unwrap();
        assert_eq!(out.as_str(), "8IC5!");
    }

    #[test]
    fn command_builders_encode_all_command_families() {
        let zero = Address::zero();
        let one = Address::new(b'1').unwrap();
        let commands = [
            (Command::acknowledge(zero), "0!"),
            (Command::address_query(), "?!"),
            (Command::send_identification(zero), "0I!"),
            (Command::change_address(zero, one), "0A1!"),
            (
                Command::start_measurement(
                    zero,
                    MeasurementKind::Measurement {
                        index: 0,
                        crc: false,
                    },
                ),
                "0M!",
            ),
            (
                Command::identify_measurement(
                    zero,
                    MeasurementKind::Concurrent {
                        index: 5,
                        crc: true,
                    },
                ),
                "0ICC5!",
            ),
            (
                Command::metadata_parameter(
                    zero,
                    MeasurementKind::Continuous {
                        index: 0,
                        crc: true,
                    },
                    99,
                ),
                "0IRC0_099!",
            ),
            (
                Command::start_measurement(zero, MeasurementKind::HighVolumeAscii),
                "0HA!",
            ),
            (
                Command::identify_measurement(zero, MeasurementKind::HighVolumeBinary),
                "0IHB!",
            ),
            (Command::send_data(zero, 9), "0D9!"),
            (Command::send_binary_data(zero, 999), "0DB999!"),
            (Command::extended(zero, "XHELP"), "0XHELP!"),
        ];

        for (command, expected) in commands {
            let mut out: String<16> = String::new();
            command.write_to(&mut out).unwrap();
            assert_eq!(out.as_str(), expected);
        }
    }

    #[test]
    fn rejects_invalid_commands_before_writing() {
        let zero = Address::zero();
        let invalid = [
            Command::SendIdentification {
                target: Target::Query,
            },
            Command::Acknowledge {
                target: Target::Query,
            },
            Command::StartMeasurement {
                address: zero,
                kind: MeasurementKind::Continuous {
                    index: 0,
                    crc: false,
                },
                identify: true,
                parameter: None,
            },
            Command::StartMeasurement {
                address: zero,
                kind: MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                identify: false,
                parameter: Some(1),
            },
            Command::metadata_parameter(
                zero,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                0,
            ),
            Command::send_data(zero, 1000),
            Command::extended(zero, ""),
            Command::extended(zero, "X!BAD"),
        ];

        for command in invalid {
            let mut out: String<16> = String::new();
            assert!(command.write_to(&mut out).is_err());
            assert!(out.is_empty());
        }
    }

    #[test]
    fn rejects_query_target_with_command_body() {
        for command in [b"?I!".as_slice(), b"?M!".as_slice(), b"?XHELP!".as_slice()] {
            assert_eq!(parse_command(command).unwrap_err(), Error::InvalidCommand);
        }
    }

    #[test]
    fn rejects_invalid_metadata_and_extended_command_forms() {
        assert_eq!(parse_command(b"0IM_000!"), Err(Error::InvalidNumber));
        assert!(parse_command(b"0IM_1000!").is_err());
        assert_eq!(parse_command(b"0X!Y!"), Err(Error::InvalidCommand));
        assert_eq!(parse_extended_command(b"0X!Y!"), Err(Error::InvalidCommand));
        assert_eq!(parse_extended_command(b"0IZ!"), Err(Error::InvalidCommand));
    }

    #[test]
    fn error_display_names_transport_error_taxonomy() {
        assert_eq!(Error::ParityError.to_string().as_str(), "parity error");
        assert_eq!(Error::FramingError.to_string().as_str(), "framing error");
        assert_eq!(Error::BusContention.to_string().as_str(), "bus contention");
        assert_eq!(Error::Timeout.to_string().as_str(), "timeout");
        assert_eq!(
            Error::CrcMismatch {
                expected: 0x1234,
                actual: 0xabcd,
            }
            .to_string()
            .as_str(),
            "CRC mismatch: expected 0x1234, actual 0xabcd"
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_feature_covers_public_value_types() {
        fn round_trip<T>()
        where
            T: serde::Serialize + for<'de> serde::Deserialize<'de>,
        {
        }
        fn serialize<T: serde::Serialize>() {}

        round_trip::<Error>();
        round_trip::<Address>();
        round_trip::<Target>();
        round_trip::<MeasurementKind>();
        round_trip::<MeasurementCountWidth>();
        round_trip::<ValuesFieldLimit>();
        round_trip::<AsciiValue>();
        round_trip::<Version>();
        round_trip::<MeasurementStatus>();
        round_trip::<BinaryDataType>();
        round_trip::<BinaryValue>();

        serialize::<Command<'static>>();
        serialize::<Identification<'static>>();
        serialize::<DataResponse<4>>();
        serialize::<MetadataResponse<'static, 4>>();
        serialize::<ExtendedTextResponse<'static, 4>>();
        serialize::<BinaryPacket<'static>>();
    }

    #[cfg(feature = "defmt")]
    #[test]
    fn defmt_feature_covers_public_value_types() {
        fn format<T: defmt::Format>() {}

        format::<Error>();
        format::<Address>();
        format::<Target>();
        format::<MeasurementKind>();
        format::<MeasurementCountWidth>();
        format::<ValuesFieldLimit>();
        format::<Command<'static>>();
        format::<AsciiValue>();
        format::<Version>();
        format::<MeasurementStatus>();
        format::<BinaryDataType>();
        format::<BinaryValue>();
    }

    #[test]
    fn validates_ascii_values() {
        assert!(AsciiValue::new("+3.14").is_ok());
        assert!(AsciiValue::new("-0.00045").is_ok());
        assert!(AsciiValue::new("3.14").is_err());
        assert!(AsciiValue::new("+12345678").is_err());

        let mut values: Vec<AsciiValue, 8> = Vec::new();
        parse_ascii_values("+3.14-2+123", &mut values).unwrap();
        assert_eq!(values.len(), 3);
        assert_eq!(values[1].as_str(), "-2");
    }

    #[test]
    fn enforces_values_field_limits() {
        let values = [
            AsciiValue::new("+1234567").unwrap(),
            AsciiValue::new("+1234567").unwrap(),
            AsciiValue::new("+1234567").unwrap(),
            AsciiValue::new("+1234567").unwrap(),
            AsciiValue::new("+1234567").unwrap(),
        ];
        assert_eq!(ascii_values_len(&values), 40);
        assert!(validate_values_field_len(35, ValuesFieldLimit::Standard).is_ok());
        assert_eq!(
            validate_values_field_len(36, ValuesFieldLimit::Standard),
            Err(Error::InvalidLength)
        );
        assert!(validate_values_field_len(75, ValuesFieldLimit::Large).is_ok());
        assert_eq!(
            validate_values_field_len(76, ValuesFieldLimit::Large),
            Err(Error::InvalidLength)
        );

        let mut out: String<96> = String::new();
        assert_eq!(
            write_data_response_limited(
                Address::zero(),
                &values,
                false,
                ValuesFieldLimit::Standard,
                &mut out
            ),
            Err(Error::InvalidLength)
        );
        write_data_response_limited(
            Address::zero(),
            &values,
            false,
            ValuesFieldLimit::Large,
            &mut out,
        )
        .unwrap();
    }

    #[test]
    fn fragments_ascii_values_without_splitting_values() {
        let values = [
            AsciiValue::new("+1234567").unwrap(),
            AsciiValue::new("+1234567").unwrap(),
            AsciiValue::new("+1234567").unwrap(),
            AsciiValue::new("+1234567").unwrap(),
            AsciiValue::new("+1234567").unwrap(),
        ];
        let mut fragments: Vec<&[AsciiValue], 4> = Vec::new();
        fragment_ascii_values(&values, ValuesFieldLimit::Standard, &mut fragments).unwrap();
        assert_eq!(fragments.len(), 2);
        assert_eq!(ascii_values_len(fragments[0]), 32);
        assert_eq!(ascii_values_len(fragments[1]), 8);

        let first = ascii_values_fragment(&values, ValuesFieldLimit::Standard, 0).unwrap();
        let second = ascii_values_fragment(&values, ValuesFieldLimit::Standard, 1).unwrap();
        let empty = ascii_values_fragment(&values, ValuesFieldLimit::Standard, 2).unwrap();
        assert_eq!(first, fragments[0]);
        assert_eq!(second, fragments[1]);
        assert!(empty.is_empty());
    }

    #[test]
    fn crc_matches_spec_examples() {
        let crc = crc16(b"0+3.14");
        assert_eq!(encode_crc_ascii(crc), *b"OqZ");

        let crc = crc16(b"0+3.14+2.718+1.414");
        assert_eq!(encode_crc_ascii(crc), *b"Ipz");

        let crc = crc16(b"1+1.23+2.34+345+4.4678");
        assert_eq!(encode_crc_ascii(crc), *b"KoO");
    }

    #[test]
    fn rejects_high_bit_ascii_crc_characters() {
        assert_eq!(
            decode_crc_ascii(&[b'@', 0x80, b'@']),
            Err(Error::InvalidCrc)
        );
        assert_eq!(
            decode_crc_ascii(&[b'@', b'@', 0x80]),
            Err(Error::InvalidCrc)
        );
    }

    #[test]
    fn parses_data_response_with_crc() {
        let response = parse_data_response::<8>(b"0+3.14+2.718IWO\r\n", true).unwrap();
        assert_eq!(response.address, Address::zero());
        assert_eq!(response.values.len(), 2);
        assert_eq!(response.values[0].as_str(), "+3.14");
        assert!(parse_data_response::<8>(b"0+3.14+2.718BAD\r\n", true).is_err());
    }

    #[test]
    fn parses_data_response_with_contextual_length_limit() {
        let long_standard = b"0+1234567+1234567+1234567+1234567+1234567\r\n";
        assert_eq!(
            parse_data_response_limited::<8>(long_standard, false, ValuesFieldLimit::Standard)
                .unwrap_err(),
            Error::InvalidLength
        );
        assert!(
            parse_data_response_limited::<8>(long_standard, false, ValuesFieldLimit::Large).is_ok()
        );
    }

    #[test]
    fn parses_identification_response() {
        let id = parse_identification_response(b"013NRSYSINC1000001.2101\r\n").unwrap();
        assert_eq!(id.address, Address::zero());
        assert_eq!(id.compatibility, Version::new(1, 3));
        assert_eq!(id.vendor, "NRSYSINC");
        assert_eq!(id.model, "100000");
        assert_eq!(id.sensor_version, "1.2");
        assert_eq!(id.extra, "101");
    }

    #[test]
    fn version_reports_crc_and_metadata_requirements() {
        let v12 = Version::new(1, 2);
        let v13 = Version::new(1, 3);
        let v14 = Version::new(1, 4);
        let v20 = Version::new(2, 0);

        assert!(!v12.requires_crc_support());
        assert!(!v12.requires_metadata_support());
        assert!(v13.requires_crc_support());
        assert!(!v13.requires_metadata_support());
        assert!(v14.requires_crc_support());
        assert!(v14.requires_metadata_support());
        assert!(v20.is_at_least(1, 4));
        assert!(v20.requires_crc_support());
        assert!(v20.requires_metadata_support());
    }

    #[test]
    fn parses_measurement_status_responses() {
        let status =
            parse_measurement_status_response(b"00053\r\n", MeasurementCountWidth::One).unwrap();
        assert_eq!(status.seconds, 5);
        assert_eq!(status.count, 3);

        let status =
            parse_measurement_status_response(b"004512\r\n", MeasurementCountWidth::Two).unwrap();
        assert_eq!(status.seconds, 45);
        assert_eq!(status.count, 12);

        let status =
            parse_measurement_status_response(b"0045012\r\n", MeasurementCountWidth::Three)
                .unwrap();
        assert_eq!(status.seconds, 45);
        assert_eq!(status.count, 12);
    }

    #[test]
    fn parses_metadata_response_with_crc() {
        let response = parse_metadata_response::<8>(
            b"0,CU,degrees C,average air temperature,calibration data,40,1235;@|e\r\n",
            true,
        )
        .unwrap();
        assert_eq!(response.fields[0], "CU");
        assert_eq!(response.fields[1], "degrees C");
        assert_eq!(response.fields[5], "1235");
    }

    #[test]
    fn enforces_metadata_response_length_and_field_rules() {
        let mut max_field: String<80> = String::new();
        for _ in 0..69 {
            max_field.push('x').unwrap();
        }
        let fields = ["ID", max_field.as_str()];
        assert_eq!(
            metadata_response_data_len(&fields).unwrap(),
            MAX_METADATA_RESPONSE_CHARS
        );

        let mut out: String<96> = String::new();
        write_metadata_response(Address::zero(), &fields, false, &mut out).unwrap();
        let parsed = parse_metadata_response::<4>(out.as_bytes(), false).unwrap();
        assert_eq!(parsed.fields[0], "ID");
        assert_eq!(parsed.fields[1].len(), 69);

        max_field.push('x').unwrap();
        let too_long_fields = ["ID", max_field.as_str()];
        assert_eq!(
            metadata_response_data_len(&too_long_fields).unwrap(),
            MAX_METADATA_RESPONSE_CHARS + 1
        );
        let mut too_long_out: String<96> = String::new();
        assert_eq!(
            write_metadata_response(Address::zero(), &too_long_fields, false, &mut too_long_out),
            Err(Error::InvalidLength)
        );
        assert_eq!(
            parse_metadata_response::<4>(b"0,ID,ok;bad;\r\n", false),
            Err(Error::InvalidValue)
        );

        let mut invalid_field_out: String<32> = String::new();
        assert_eq!(
            write_metadata_response(
                Address::zero(),
                &["ID", "bad;field"],
                false,
                &mut invalid_field_out,
            ),
            Err(Error::InvalidValue)
        );
    }

    #[test]
    fn writes_metadata_invalid_parameter_response_with_optional_crc() {
        let mut plain: String<8> = String::new();
        write_metadata_invalid_parameter_response(Address::zero(), false, &mut plain).unwrap();
        assert_eq!(plain.as_str(), "0\r\n");
        let parsed = parse_metadata_response::<4>(plain.as_bytes(), false).unwrap();
        assert!(parsed.fields.is_empty());
        assert_eq!(parsed.crc, None);

        let mut with_crc: String<8> = String::new();
        write_metadata_invalid_parameter_response(Address::zero(), true, &mut with_crc).unwrap();
        let parsed = parse_metadata_response::<4>(with_crc.as_bytes(), true).unwrap();
        assert!(parsed.fields.is_empty());
        assert_eq!(parsed.crc, Some(crc16(b"0")));
    }

    #[test]
    fn parses_and_writes_extended_text_response() {
        let input =
            b"0\x02This is the first line of text.\r\nThis is the second line of text.\r\nthird\r\n\x03";
        let parsed = parse_extended_text_response::<4>(input).unwrap();
        assert_eq!(parsed.address, Address::zero());
        assert_eq!(parsed.lines[0], "This is the first line of text.");
        assert_eq!(parsed.lines[1], "This is the second line of text.");
        assert_eq!(parsed.lines[2], "third");

        let mut written: String<128> = String::new();
        write_extended_text_response(Address::zero(), parsed.lines.as_slice(), &mut written)
            .unwrap();
        assert_eq!(written.as_bytes(), input);
    }

    #[test]
    fn rejects_malformed_extended_text_responses() {
        assert_eq!(
            parse_extended_text_response::<4>(b"0first\r\nsecond\r\n\x03"),
            Err(Error::MissingStx)
        );
        assert_eq!(
            parse_extended_text_response::<4>(b"0\x02first\r\nsecond\r\n"),
            Err(Error::MissingEtx)
        );
        assert_eq!(
            parse_extended_text_response::<4>(b"0\x02only one line\r\n\x03"),
            Err(Error::InvalidLength)
        );

        let mut long_line: String<80> = String::new();
        for _ in 0..76 {
            long_line.push('x').unwrap();
        }
        let mut out: String<96> = String::new();
        assert_eq!(
            write_extended_text_response(
                Address::zero(),
                &[long_line.as_str(), "second"],
                &mut out,
            ),
            Err(Error::InvalidLength)
        );
    }

    #[test]
    fn parses_binary_packet_examples() {
        let packet =
            parse_binary_packet(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac])
                .unwrap();
        assert_eq!(packet.address, Address::new(b'1').unwrap());
        assert_eq!(packet.data_type, BinaryDataType::I16);
        let values = packet.decode_values::<4>().unwrap();
        assert_eq!(values[0], BinaryValue::I16(-1));
        assert_eq!(values[1], BinaryValue::I16(1));

        let packet = parse_binary_packet(&[
            0x31, 0x08, 0x00, 0x09, 0xc3, 0xf5, 0x48, 0x40, 0x00, 0x00, 0x80, 0x3f, 0x3b, 0x6e,
        ])
        .unwrap();
        assert_eq!(packet.data_type, BinaryDataType::F32);
        let values = packet.decode_values::<4>().unwrap();
        let expected = f32::from_bits(0x4048_f5c3);
        assert!(matches!(values[0], BinaryValue::F32(v) if (v - expected).abs() < 0.0001));
        assert!(matches!(values[1], BinaryValue::F32(v) if (v - 1.0).abs() < 0.0001));

        let empty = parse_binary_packet(&[0x31, 0x00, 0x00, 0x00, 0x0e, 0xfc]).unwrap();
        assert_eq!(empty.data_type, BinaryDataType::InvalidRequest);
        assert!(empty.payload.is_empty());
    }

    #[test]
    fn writes_and_decodes_all_binary_value_types() {
        fn assert_round_trip(values: &[BinaryValue], data_type: BinaryDataType) {
            let mut bytes: Vec<u8, 128> = Vec::new();
            write_binary_values_packet(Address::zero(), values, &mut bytes).unwrap();
            let packet = parse_binary_packet(bytes.as_slice()).unwrap();
            assert_eq!(packet.address, Address::zero());
            assert_eq!(packet.data_type, data_type);
            assert_eq!(
                usize::from(packet.packet_size),
                values.len() * data_type.value_size()
            );
            let decoded = packet.decode_values::<4>().unwrap();
            assert_eq!(decoded.as_slice(), values);
        }

        assert_round_trip(
            &[BinaryValue::I8(-2), BinaryValue::I8(3)],
            BinaryDataType::I8,
        );
        assert_round_trip(
            &[BinaryValue::U8(2), BinaryValue::U8(255)],
            BinaryDataType::U8,
        );
        assert_round_trip(
            &[BinaryValue::I16(-300), BinaryValue::I16(300)],
            BinaryDataType::I16,
        );
        assert_round_trip(
            &[BinaryValue::U16(300), BinaryValue::U16(65_535)],
            BinaryDataType::U16,
        );
        assert_round_trip(
            &[BinaryValue::I32(-70_000), BinaryValue::I32(70_000)],
            BinaryDataType::I32,
        );
        assert_round_trip(
            &[BinaryValue::U32(70_000), BinaryValue::U32(u32::MAX)],
            BinaryDataType::U32,
        );
        assert_round_trip(
            &[
                BinaryValue::I64(-5_000_000_000),
                BinaryValue::I64(5_000_000_000),
            ],
            BinaryDataType::I64,
        );
        assert_round_trip(
            &[BinaryValue::U64(5_000_000_000), BinaryValue::U64(u64::MAX)],
            BinaryDataType::U64,
        );
        assert_round_trip(
            &[BinaryValue::F32(-1.25), BinaryValue::F32(3.5)],
            BinaryDataType::F32,
        );
        assert_round_trip(
            &[BinaryValue::F64(-1.25), BinaryValue::F64(3.5)],
            BinaryDataType::F64,
        );
    }

    #[test]
    fn writes_empty_and_rejects_mixed_binary_values() {
        let mut bytes: Vec<u8, 16> = Vec::new();
        write_binary_values_packet(Address::zero(), &[], &mut bytes).unwrap();
        let packet = parse_binary_packet(bytes.as_slice()).unwrap();
        assert_eq!(packet.packet_size, 0);
        assert_eq!(packet.data_type, BinaryDataType::InvalidRequest);

        let mut invalid_request_with_payload: Vec<u8, 16> = Vec::new();
        assert_eq!(
            write_binary_packet(
                Address::zero(),
                BinaryDataType::InvalidRequest,
                &[0xff],
                &mut invalid_request_with_payload,
            ),
            Err(Error::InvalidValue)
        );
        assert!(invalid_request_with_payload.is_empty());

        let mut typed_empty_packet: Vec<u8, 16> = Vec::new();
        assert_eq!(
            write_binary_packet(
                Address::zero(),
                BinaryDataType::I16,
                &[],
                &mut typed_empty_packet
            ),
            Err(Error::InvalidValue)
        );
        assert!(typed_empty_packet.is_empty());

        let mut misaligned_typed_packet: Vec<u8, 16> = Vec::new();
        assert_eq!(
            write_binary_packet(
                Address::zero(),
                BinaryDataType::I16,
                &[0x01, 0x02, 0x03],
                &mut misaligned_typed_packet,
            ),
            Err(Error::PacketSizeMismatch)
        );
        assert!(misaligned_typed_packet.is_empty());

        let mut mixed: Vec<u8, 32> = Vec::new();
        assert_eq!(
            write_binary_values_packet(
                Address::zero(),
                &[BinaryValue::I16(1), BinaryValue::U16(1)],
                &mut mixed,
            ),
            Err(Error::InvalidValue)
        );
        assert!(mixed.is_empty());
    }

    #[test]
    fn rejects_invalid_binary_empty_packet_shapes() {
        fn packet_with_crc<const N: usize>(bytes: &[u8], out: &mut Vec<u8, N>) {
            out.extend_from_slice(bytes).unwrap();
            let crc = crc16(out.as_slice()).to_le_bytes();
            out.extend_from_slice(&crc).unwrap();
        }

        let mut invalid_request_with_payload: Vec<u8, 8> = Vec::new();
        packet_with_crc(
            &[
                Address::zero().as_byte(),
                1,
                0,
                BinaryDataType::InvalidRequest.code(),
                0xff,
            ],
            &mut invalid_request_with_payload,
        );
        assert_eq!(
            parse_binary_packet(invalid_request_with_payload.as_slice()),
            Err(Error::InvalidValue)
        );

        let mut typed_empty_packet: Vec<u8, 8> = Vec::new();
        packet_with_crc(
            &[Address::zero().as_byte(), 0, 0, BinaryDataType::I16.code()],
            &mut typed_empty_packet,
        );
        assert_eq!(
            parse_binary_packet(typed_empty_packet.as_slice()),
            Err(Error::InvalidValue)
        );

        let mut misaligned_typed_packet: Vec<u8, 16> = Vec::new();
        packet_with_crc(
            &[
                Address::zero().as_byte(),
                3,
                0,
                BinaryDataType::I16.code(),
                0xff,
                0xff,
                0x01,
            ],
            &mut misaligned_typed_packet,
        );
        assert_eq!(
            parse_binary_packet(misaligned_typed_packet.as_slice()),
            Err(Error::PacketSizeMismatch)
        );
    }

    #[test]
    fn packs_and_checks_7e1_parity() {
        let packed = pack_7e1_as_8n1(b'A').unwrap();
        assert_eq!(unpack_7e1_from_8n1(packed).unwrap(), b'A');
        assert!(unpack_7e1_from_8n1(packed ^ 0x80).is_err());
    }
}
