use core::convert::Infallible;

use heapless::Vec as HVec;
use sdi12_core::{Address, AsciiValue, BinaryDataType, MeasurementKind, Version};
use sdi12_sensor::{
    AsyncSensorHandler, BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts,
    MeasurementPlan,
};
use sdi12_sim::{SimError, Simulation, Trace};

struct SoilProbe {
    address: Address,
}

impl SoilProbe {
    fn new(address: Address) -> Self {
        Self { address }
    }
}

impl AsyncSensorHandler for SoilProbe {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "RUSTSIM ",
            model: "SOIL01",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::immediate(1))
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
        out.push(AsciiValue::new("+12.34").unwrap()).ok();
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

fn main() -> Result<(), SimError> {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(SoilProbe::new(address))
        .trace(Trace::in_memory())
        .build();

    let values: Vec<String> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    })?;

    assert_eq!(values, vec!["+12.34".to_owned()]);
    Ok(())
}
