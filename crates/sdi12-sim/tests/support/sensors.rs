use core::convert::Infallible;

use heapless::Vec as HVec;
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
