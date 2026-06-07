mod support;

use sdi12_core::Address;
use sdi12_sim::{SimError, Simulation, Trace};

use support::assertions::{assert_recorder_command_bytes, bytes_from_endpoint};
use support::sensors::ExtendedTextSensor;

#[test]
fn spec_4_4_13_1_transparent_extended_text_reads_until_etx() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 160>::new();
    let mut sim = Simulation::builder()
        .sensor(ExtendedTextSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let lines: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let response = recorder
            .transparent_extended_text::<4, 160>(b"0XHELP!", &mut buf)
            .await?;
        Ok::<_, SimError>(
            response
                .lines
                .iter()
                .map(|line| (*line).to_owned())
                .collect(),
        )
    });

    assert_eq!(
        lines.unwrap(),
        vec![
            "first line".to_owned(),
            "second line".to_owned(),
            "third and final line".to_owned()
        ]
    );
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0XHELP!");
    let sensor_bytes = bytes_from_endpoint(&trace, 1);
    assert!(sensor_bytes.contains(&sdi12_core::STX));
    assert!(sensor_bytes.contains(&sdi12_core::ETX));
}
