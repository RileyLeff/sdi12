use heapless::String;
use proptest::prelude::*;
use sdi12_core::{Address, Command, MeasurementKind};

fn valid_address() -> impl Strategy<Value = Address> {
    prop_oneof![b'0'..=b'9', b'A'..=b'Z', b'a'..=b'z'].prop_map(|byte| Address::new(byte).unwrap())
}

fn measurement_kind() -> impl Strategy<Value = MeasurementKind> {
    prop_oneof![
        (0u8..=9, any::<bool>())
            .prop_map(|(index, crc)| MeasurementKind::Measurement { index, crc }),
        (0u8..=9, any::<bool>())
            .prop_map(|(index, crc)| MeasurementKind::Concurrent { index, crc }),
        (0u8..=9, any::<bool>())
            .prop_map(|(index, crc)| MeasurementKind::Continuous { index, crc }),
        Just(MeasurementKind::Verification),
        Just(MeasurementKind::HighVolumeAscii),
        Just(MeasurementKind::HighVolumeBinary),
    ]
}

fn identify_status_kind() -> impl Strategy<Value = MeasurementKind> {
    prop_oneof![
        (0u8..=9, any::<bool>())
            .prop_map(|(index, crc)| MeasurementKind::Measurement { index, crc }),
        (0u8..=9, any::<bool>())
            .prop_map(|(index, crc)| MeasurementKind::Concurrent { index, crc }),
        Just(MeasurementKind::HighVolumeAscii),
        Just(MeasurementKind::HighVolumeBinary),
    ]
}

fn metadata_kind() -> impl Strategy<Value = MeasurementKind> {
    prop_oneof![
        (0u8..=9, any::<bool>())
            .prop_map(|(index, crc)| MeasurementKind::Measurement { index, crc }),
        (0u8..=9, any::<bool>())
            .prop_map(|(index, crc)| MeasurementKind::Concurrent { index, crc }),
        (0u8..=9, any::<bool>())
            .prop_map(|(index, crc)| MeasurementKind::Continuous { index, crc }),
        Just(MeasurementKind::HighVolumeAscii),
        Just(MeasurementKind::HighVolumeBinary),
    ]
}

fn valid_start_measurement() -> impl Strategy<Value = (MeasurementKind, bool, Option<u16>)> {
    prop_oneof![
        measurement_kind().prop_map(|kind| (kind, false, None)),
        identify_status_kind().prop_map(|kind| (kind, true, None)),
        (metadata_kind(), 1u16..=999).prop_map(|(kind, parameter)| (kind, true, Some(parameter))),
    ]
}

proptest! {
    #[test]
    fn crc_ascii_round_trips(crc in any::<u16>()) {
        let encoded = sdi12_core::encode_crc_ascii(crc);
        prop_assert_eq!(sdi12_core::decode_crc_ascii(&encoded).unwrap(), crc);
    }

    #[test]
    fn packed_7e1_round_trips_printable_ascii(byte in 0x20u8..=0x7e) {
        let packed = sdi12_core::pack_7e1_as_8n1(byte).unwrap();
        prop_assert_eq!(sdi12_core::unpack_7e1_from_8n1(packed).unwrap(), byte);
    }

    #[test]
    fn send_data_commands_round_trip(address in valid_address(), index in 0u16..=999, binary in any::<bool>()) {
        let command = Command::SendData {
            address,
            index,
            binary,
        };
        let mut encoded: String<16> = String::new();
        command.write_to(&mut encoded).unwrap();
        prop_assert_eq!(sdi12_core::parse_command(encoded.as_bytes()).unwrap(), command);
    }

    #[test]
    fn measurement_commands_round_trip(
        address in valid_address(),
        (kind, identify, parameter) in valid_start_measurement(),
    ) {
        let command = Command::StartMeasurement {
            address,
            kind,
            identify,
            parameter,
        };
        let mut encoded: String<32> = String::new();
        command.write_to(&mut encoded).unwrap();
        prop_assert_eq!(sdi12_core::parse_command(encoded.as_bytes()).unwrap(), command);
    }

    #[test]
    fn command_parsers_do_not_panic_on_arbitrary_short_inputs(input in prop::collection::vec(any::<u8>(), 0..64)) {
        let _ = sdi12_core::parse_command(&input);
        let _ = sdi12_core::parse_basic_command(&input);
        let _ = sdi12_core::parse_extended_command(&input);
    }
}
