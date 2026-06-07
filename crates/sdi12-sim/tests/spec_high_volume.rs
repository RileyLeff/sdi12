mod support;

use sdi12_core::{Address, MeasurementKind, ValuesFieldLimit};
use sdi12_sim::scaffold::HighVolumeSensor;
use sdi12_sim::{SimError, Simulation, Trace};

use support::assertions::assert_sensor_command_response_crc;

#[test]
fn spec_5_1_high_volume_ascii_data_response_always_includes_crc() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let crc: Result<Option<u16>, SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut buf)
            .await?;
        let fragment = recorder
            .read_data_fragment::<8, 128>(address, 0, true, ValuesFieldLimit::Large, &mut buf)
            .await?;
        Ok::<_, SimError>(fragment.crc)
    });

    assert!(crc.unwrap().is_some());
    assert_sensor_command_response_crc(&sim.trace(), 1, b"0+1.0+2.0+3.0+4.0");
}
