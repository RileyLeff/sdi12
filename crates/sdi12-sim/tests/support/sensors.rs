use core::convert::Infallible;

use heapless::String as HString;
use heapless::Vec as HVec;
use sdi12_bus::Duration;
use sdi12_core::{Address, AsciiValue, BinaryDataType, MeasurementKind, Version};
use sdi12_sensor::{
    AsyncSensorHandler, BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts,
    MeasurementPlan,
};

#[derive(Debug, Clone)]
pub struct RefusingAddressSensor {
    address: Address,
}

impl RefusingAddressSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for RefusingAddressSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn set_address(&mut self, _new_address: Address) -> Result<Address, Self::Error> {
        Ok(self.address)
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "ADDRREFU",
            model: "REF001",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        _request: BinaryDataRequest,
        _out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::InvalidRequest,
        })
    }
}

#[derive(Debug, Clone)]
pub struct QuietAddressSensor {
    address: Address,
}

impl QuietAddressSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for QuietAddressSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn set_address(&mut self, new_address: Address) -> Result<Address, Self::Error> {
        self.address = new_address;
        Ok(self.address)
    }

    fn address_change_quiet_period(&self, _address: Address) -> Option<Duration> {
        Some(sdi12_sensor::ADDRESS_CHANGE_QUIET_PERIOD)
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "ADDRQUIE",
            model: "QUIET1",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        _request: BinaryDataRequest,
        _out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::InvalidRequest,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ContinuousMetadataSensor {
    address: Address,
}

impl ContinuousMetadataSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

#[derive(Debug, Clone)]
pub struct FragmentingMeasurementSensor {
    address: Address,
}

impl FragmentingMeasurementSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for FragmentingMeasurementSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "FRAGMENT",
            model: "FRAG01",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::Measurement { index: 0, .. } => MeasurementPlan::immediate(3),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        if !matches!(
            request.kind,
            Some(MeasurementKind::Measurement { index: 0, .. })
        ) {
            return Ok(());
        }
        let value = match request.index {
            0 => Some("+1.11"),
            1 => Some("+2.22"),
            2 => Some("+3.33"),
            _ => None,
        };
        if let Some(value) = value {
            out.push(AsciiValue::new(value).expect("fixture value is valid"))
                .ok();
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct EmptyDataAfterStatusSensor {
    address: Address,
}

impl EmptyDataAfterStatusSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for EmptyDataAfterStatusSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "EMPTYDAT",
            model: "ABORT1",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::Measurement { index: 0, .. }
            | MeasurementKind::Concurrent { index: 0, .. } => MeasurementPlan::immediate(1),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct UnderDeliveringMeasurementSensor {
    address: Address,
}

impl UnderDeliveringMeasurementSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for UnderDeliveringMeasurementSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "SHORTDAT",
            model: "MISS10",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::Measurement { index: 0, .. } => MeasurementPlan::immediate(2),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        if matches!(
            request.kind,
            Some(MeasurementKind::Measurement { index: 0, .. })
        ) && request.index == 0
        {
            out.push(AsciiValue::new("+0").expect("fixture value is valid"))
                .ok();
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct IndexedContinuousSensor {
    address: Address,
}

impl IndexedContinuousSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for IndexedContinuousSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "CONTINUE",
            model: "IDX001",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        let Some(MeasurementKind::Continuous { index, .. }) = request.kind else {
            return Ok(());
        };
        let value = match index {
            0 => Some("+0.0"),
            5 => Some("+5.5"),
            9 => Some("+9.9"),
            _ => None,
        };
        if let Some(value) = value {
            out.push(AsciiValue::new(value).expect("fixture value is valid"))
                .ok();
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ExtendedTextSensor {
    address: Address,
}

impl ExtendedTextSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for ExtendedTextSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "TEXTDEV ",
            model: "TXT001",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn extended_text_lines<'a, const N: usize>(
        &'a mut self,
        body: &str,
        out: &mut HVec<&'a str, N>,
    ) -> Result<bool, Self::Error> {
        if body != "XHELP" {
            return Ok(false);
        }
        out.clear();
        out.push("first line").ok();
        out.push("second line").ok();
        out.push("third and final line").ok();
        Ok(true)
    }
}

#[derive(Debug, Clone)]
pub struct ReservedExtendedSensor {
    address: Address,
}

impl ReservedExtendedSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for ReservedExtendedSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "RESERVED",
            model: "EXT001",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    fn allow_reserved_extended_command(&self, body: &str) -> bool {
        body == "MEASURE"
    }

    async fn extended_command<const N: usize>(
        &mut self,
        body: &str,
        out: &mut HString<N>,
    ) -> Result<bool, Self::Error> {
        if body != "MEASURE" {
            return Ok(false);
        }
        out.push_str("0OK\r\n").ok();
        Ok(true)
    }
}

#[derive(Debug, Clone)]
pub struct NeverReadySensor {
    address: Address,
}

impl NeverReadySensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for NeverReadySensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "NOTREADY",
            model: "WAIT01",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan {
            seconds: 1,
            count: 1,
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn measurement_ready(&mut self, _kind: MeasurementKind) -> Result<bool, Self::Error> {
        Ok(false)
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        out.push(AsciiValue::new("+1").expect("fixture value is valid"))
            .ok();
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct HighVolumeAsciiFragmentSensor {
    address: Address,
    seconds: u16,
    ready_calls: u8,
    ready_after: u8,
}

impl HighVolumeAsciiFragmentSensor {
    pub const fn new(address: Address) -> Self {
        Self {
            address,
            seconds: 0,
            ready_calls: 0,
            ready_after: 0,
        }
    }

    pub const fn delayed(address: Address, ready_after: u8) -> Self {
        Self {
            address,
            seconds: 1,
            ready_calls: 0,
            ready_after,
        }
    }
}

impl AsyncSensorHandler for HighVolumeAsciiFragmentSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "HVASCII ",
            model: "FRAG01",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::HighVolumeAscii => MeasurementPlan {
                seconds: self.seconds,
                count: 4,
            },
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn measurement_ready(&mut self, _kind: MeasurementKind) -> Result<bool, Self::Error> {
        if self.ready_after == 0 {
            return Ok(true);
        }
        self.ready_calls = self.ready_calls.saturating_add(1);
        Ok(self.ready_calls >= self.ready_after)
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        if !matches!(request.kind, Some(MeasurementKind::HighVolumeAscii)) {
            return Ok(());
        }
        let value = match request.index {
            0 => Some("+1.0"),
            1 => Some("+2.0"),
            2 => Some("+3.0"),
            3 => Some("+4.0"),
            _ => None,
        };
        if let Some(value) = value {
            out.push(AsciiValue::new(value).expect("fixture value is valid"))
                .ok();
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct HighVolumeAsciiBoundarySensor {
    address: Address,
}

impl HighVolumeAsciiBoundarySensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for HighVolumeAsciiBoundarySensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "HVASCII ",
            model: "BOUND1",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::HighVolumeAscii => MeasurementPlan::immediate(999),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        if matches!(request.kind, Some(MeasurementKind::HighVolumeAscii)) && request.index == 998 {
            out.push(AsciiValue::new("+998").expect("fixture value is valid"))
                .ok();
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct MixedBinaryTypeSensor {
    address: Address,
}

impl MixedBinaryTypeSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for MixedBinaryTypeSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "HVBINARY",
            model: "MIX001",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::HighVolumeBinary => MeasurementPlan::immediate(10),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        request: BinaryDataRequest,
        out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        out.clear();
        if !matches!(request.kind, Some(MeasurementKind::HighVolumeBinary)) {
            return Ok(BinaryDataInfo {
                data_type: BinaryDataType::InvalidRequest,
            });
        }
        let data_type = match request.index {
            0 => {
                out.push((-2i8) as u8).ok();
                BinaryDataType::I8
            }
            1 => {
                out.push(250u8).ok();
                BinaryDataType::U8
            }
            2 => {
                out.extend_from_slice(&(-300i16).to_le_bytes()).ok();
                BinaryDataType::I16
            }
            3 => {
                out.extend_from_slice(&65000u16.to_le_bytes()).ok();
                BinaryDataType::U16
            }
            4 => {
                out.extend_from_slice(&(-70_000i32).to_le_bytes()).ok();
                BinaryDataType::I32
            }
            5 => {
                out.extend_from_slice(&70_000u32.to_le_bytes()).ok();
                BinaryDataType::U32
            }
            6 => {
                out.extend_from_slice(&(-5_000_000_000i64).to_le_bytes())
                    .ok();
                BinaryDataType::I64
            }
            7 => {
                out.extend_from_slice(&5_000_000_000u64.to_le_bytes()).ok();
                BinaryDataType::U64
            }
            8 => {
                out.extend_from_slice(&1.25f32.to_le_bytes()).ok();
                BinaryDataType::F32
            }
            9 => {
                out.extend_from_slice(&(-2.5f64).to_le_bytes()).ok();
                BinaryDataType::F64
            }
            _ => BinaryDataType::InvalidRequest,
        };
        Ok(BinaryDataInfo { data_type })
    }
}

#[derive(Debug, Clone)]
pub struct MaxBinaryPayloadSensor {
    address: Address,
}

impl MaxBinaryPayloadSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for MaxBinaryPayloadSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "HVBINARY",
            model: "MAX001",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::HighVolumeBinary => MeasurementPlan::immediate(500),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        request: BinaryDataRequest,
        out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        out.clear();
        if !matches!(request.kind, Some(MeasurementKind::HighVolumeBinary)) || request.index != 0 {
            return Ok(BinaryDataInfo {
                data_type: BinaryDataType::InvalidRequest,
            });
        }
        for value in 0i16..500 {
            out.extend_from_slice(&value.to_le_bytes()).ok();
        }
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::I16,
        })
    }
}

impl AsyncSensorHandler for ContinuousMetadataSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "METADATA",
            model: "CONT01",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::Continuous { index: 0, .. } => MeasurementPlan::immediate(2),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        if matches!(
            request.kind,
            Some(MeasurementKind::Continuous { index: 0, .. })
        ) {
            out.push(AsciiValue::new("+1.0").expect("fixture value is valid"))
                .ok();
            out.push(AsciiValue::new("+2.0").expect("fixture value is valid"))
                .ok();
        }
        Ok(())
    }

    async fn metadata_fields<'a, const N: usize>(
        &'a mut self,
        kind: MeasurementKind,
        parameter: u16,
        out: &mut HVec<&'a str, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        if !matches!(kind, MeasurementKind::Continuous { index: 0, .. }) {
            return Ok(());
        }
        match parameter {
            1 => {
                out.push("TA").ok();
                out.push("C").ok();
                out.push("air temperature").ok();
            }
            2 => {
                out.push("RH").ok();
                out.push("%").ok();
                out.push("relative humidity").ok();
            }
            _ => {}
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct FamilyMetadataSensor {
    address: Address,
}

impl FamilyMetadataSensor {
    pub const fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for FamilyMetadataSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "METAFAM ",
            model: "ALL001",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::Measurement { index, .. }
            | MeasurementKind::Concurrent { index, .. }
            | MeasurementKind::Continuous { index, .. }
                if index <= 9 =>
            {
                MeasurementPlan::immediate(1)
            }
            MeasurementKind::Verification
            | MeasurementKind::HighVolumeAscii
            | MeasurementKind::HighVolumeBinary => MeasurementPlan::immediate(1),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        if !matches!(request.kind, Some(MeasurementKind::HighVolumeBinary)) {
            out.push(AsciiValue::new("+1.0").expect("fixture value is valid"))
                .ok();
        }
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        request: BinaryDataRequest,
        out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        out.clear();
        if matches!(request.kind, Some(MeasurementKind::HighVolumeBinary)) {
            out.extend_from_slice(&1i16.to_le_bytes()).ok();
            Ok(BinaryDataInfo {
                data_type: BinaryDataType::I16,
            })
        } else {
            Ok(BinaryDataInfo {
                data_type: BinaryDataType::InvalidRequest,
            })
        }
    }

    async fn metadata_fields<'a, const N: usize>(
        &'a mut self,
        kind: MeasurementKind,
        parameter: u16,
        out: &mut HVec<&'a str, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        if parameter != 1 {
            return Ok(());
        }
        let label = match kind {
            MeasurementKind::Measurement { .. } => "M",
            MeasurementKind::Verification => "V",
            MeasurementKind::Concurrent { .. } => "C",
            MeasurementKind::Continuous { .. } => "R",
            MeasurementKind::HighVolumeAscii => "HA",
            MeasurementKind::HighVolumeBinary => "HB",
        };
        out.push(label).ok();
        out.push("u").ok();
        out.push("family metadata").ok();
        Ok(())
    }
}
