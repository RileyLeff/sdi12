use heapless::Vec;
use sdi12_core::{
    Address, BinaryDataType, BinaryValue, Command, MeasurementCountWidth, MeasurementKind, Target,
    Version,
};

#[test]
fn basic_command_table_vectors_parse() {
    let zero = Address::zero();
    assert_eq!(
        Command::parse(b"0!").unwrap(),
        Command::Acknowledge {
            target: Target::Address(zero)
        }
    );
    assert_eq!(
        Command::parse(b"0I!").unwrap(),
        Command::SendIdentification {
            target: Target::Address(zero)
        }
    );
    assert_eq!(Command::parse(b"?!").unwrap(), Command::AddressQuery);
    assert_eq!(
        Command::parse(b"0A1!").unwrap(),
        Command::ChangeAddress {
            address: zero,
            new_address: Address::new(b'1').unwrap()
        }
    );
    assert_eq!(
        Command::parse(b"0V!").unwrap(),
        Command::StartMeasurement {
            address: zero,
            kind: MeasurementKind::Verification,
            identify: false,
            parameter: None
        }
    );
}

#[test]
fn measurement_command_variants_parse() {
    let zero = Address::zero();
    let vectors = [
        (
            b"0M!".as_slice(),
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
        ),
        (
            b"0MC!".as_slice(),
            MeasurementKind::Measurement {
                index: 0,
                crc: true,
            },
        ),
        (
            b"0M9!".as_slice(),
            MeasurementKind::Measurement {
                index: 9,
                crc: false,
            },
        ),
        (
            b"0MC9!".as_slice(),
            MeasurementKind::Measurement {
                index: 9,
                crc: true,
            },
        ),
        (
            b"0C!".as_slice(),
            MeasurementKind::Concurrent {
                index: 0,
                crc: false,
            },
        ),
        (
            b"0CC!".as_slice(),
            MeasurementKind::Concurrent {
                index: 0,
                crc: true,
            },
        ),
        (
            b"0C9!".as_slice(),
            MeasurementKind::Concurrent {
                index: 9,
                crc: false,
            },
        ),
        (
            b"0CC9!".as_slice(),
            MeasurementKind::Concurrent {
                index: 9,
                crc: true,
            },
        ),
        (
            b"0R0!".as_slice(),
            MeasurementKind::Continuous {
                index: 0,
                crc: false,
            },
        ),
        (
            b"0RC9!".as_slice(),
            MeasurementKind::Continuous {
                index: 9,
                crc: true,
            },
        ),
        (b"0HA!".as_slice(), MeasurementKind::HighVolumeAscii),
        (b"0HB!".as_slice(), MeasurementKind::HighVolumeBinary),
    ];

    for (command, kind) in vectors {
        assert_eq!(
            Command::parse(command).unwrap(),
            Command::StartMeasurement {
                address: zero,
                kind,
                identify: false,
                parameter: None
            }
        );
    }
}

#[test]
fn metadata_command_vectors_parse() {
    let zero = Address::zero();
    assert_eq!(
        Command::parse(b"0IM!").unwrap(),
        Command::StartMeasurement {
            address: zero,
            kind: MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            identify: true,
            parameter: None
        }
    );
    assert_eq!(
        Command::parse(b"0ICC_001!").unwrap(),
        Command::StartMeasurement {
            address: zero,
            kind: MeasurementKind::Concurrent {
                index: 0,
                crc: true,
            },
            identify: true,
            parameter: Some(1)
        }
    );
    assert_eq!(
        Command::parse(b"0IHA_999!").unwrap(),
        Command::StartMeasurement {
            address: zero,
            kind: MeasurementKind::HighVolumeAscii,
            identify: true,
            parameter: Some(999)
        }
    );
}

#[test]
fn malformed_basic_command_vectors_are_rejected() {
    let malformed = [
        b"0M0!".as_slice(),
        b"0MC0!".as_slice(),
        b"0C0!".as_slice(),
        b"0CC0!".as_slice(),
        b"0D!".as_slice(),
        b"0DB!".as_slice(),
        b"0D01!".as_slice(),
        b"0DB001!".as_slice(),
        b"0D1000!".as_slice(),
        b"0DB1000!".as_slice(),
        b"0R!".as_slice(),
        b"0RC!".as_slice(),
        b"0IR0!".as_slice(),
        b"0IHA_1000!".as_slice(),
        b"?I!".as_slice(),
        b"?XHELP!".as_slice(),
    ];

    for command in malformed {
        assert!(sdi12_core::parse_command(command).is_err());
    }
}

#[test]
fn explicit_extended_command_parser_accepts_manufacturer_commands() {
    assert_eq!(
        sdi12_core::parse_command(b"0XHELP!").unwrap(),
        Command::Extended {
            target: Target::Address(Address::zero()),
            body: "XHELP"
        }
    );
    assert_eq!(
        sdi12_core::parse_extended_command(b"0XHELP!").unwrap(),
        Command::Extended {
            target: Target::Address(Address::zero()),
            body: "XHELP"
        }
    );
    assert_eq!(
        sdi12_core::parse_basic_command(b"0XHELP!").unwrap_err(),
        sdi12_core::Error::UnsupportedCommand
    );
}

#[test]
fn extended_multiline_text_vector_parses() {
    let parsed = sdi12_core::parse_extended_text_response::<4>(
        b"0\x02This is the first line of text.\r\nThis is the second line of text.\r\nThis is the third and final line of text.\r\n\x03",
    )
    .unwrap();
    assert_eq!(parsed.address, Address::zero());
    assert_eq!(parsed.lines.len(), 3);
    assert_eq!(parsed.lines[0], "This is the first line of text.");
    assert_eq!(parsed.lines[2], "This is the third and final line of text.");
}

#[test]
fn identification_vector_parses_into_fixed_fields() {
    let id = sdi12_core::parse_identification_response(b"013NRSYSINC1000001.2101\r\n").unwrap();
    assert_eq!(id.address, Address::zero());
    assert_eq!(id.compatibility, Version::new(1, 3));
    assert_eq!(id.vendor, "NRSYSINC");
    assert_eq!(id.model, "100000");
    assert_eq!(id.sensor_version, "1.2");
    assert_eq!(id.extra, "101");
}

#[test]
fn measurement_status_width_vectors_parse() {
    let m = sdi12_core::parse_measurement_status_response(b"00053\r\n", MeasurementCountWidth::One)
        .unwrap();
    assert_eq!((m.seconds, m.count), (5, 3));

    let c =
        sdi12_core::parse_measurement_status_response(b"004512\r\n", MeasurementCountWidth::Two)
            .unwrap();
    assert_eq!((c.seconds, c.count), (45, 12));

    let hv =
        sdi12_core::parse_measurement_status_response(b"0045012\r\n", MeasurementCountWidth::Three)
            .unwrap();
    assert_eq!((hv.seconds, hv.count), (45, 12));
}

#[test]
fn crc_measurement_data_vectors_validate() {
    let vectors = [
        b"0+3.14OqZ\r\n".as_slice(),
        b"0+3.14+2.718+1.414Ipz\r\n".as_slice(),
        b"0+1.11+2.22+3.33+4.44+5.55+6.66I]q\r\n".as_slice(),
        b"0+7.77+8.88+9.99IvW\r\n".as_slice(),
        b"0+3.14+2.718IWO\r\n".as_slice(),
        b"1+1.23+2.34+345+4.4678KoO\r\n".as_slice(),
    ];

    for vector in vectors {
        let parsed = sdi12_core::parse_data_response::<40>(vector, true).unwrap();
        assert!(!parsed.values.is_empty());
    }
}

#[test]
fn metadata_csv_crc_vector_validates() {
    let parsed = sdi12_core::parse_metadata_response::<8>(
        b"0,CU,degrees C,average air temperature,calibration data,40,1235;@|e\r\n",
        true,
    )
    .unwrap();
    assert_eq!(parsed.fields[0], "CU");
    assert_eq!(parsed.fields[1], "degrees C");
    assert_eq!(parsed.fields[2], "average air temperature");
}

#[test]
fn high_volume_binary_packet_vectors_validate_and_decode() {
    let packet = sdi12_core::parse_binary_packet(&[
        0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac,
    ])
    .unwrap();
    assert_eq!(packet.address, Address::new(b'1').unwrap());
    assert_eq!(packet.data_type, BinaryDataType::I16);
    let decoded = packet.decode_values::<4>().unwrap();
    assert_eq!(
        decoded.as_slice(),
        &[BinaryValue::I16(-1), BinaryValue::I16(1)]
    );

    let packet = sdi12_core::parse_binary_packet(&[
        0x31, 0x08, 0x00, 0x09, 0xc3, 0xf5, 0x48, 0x40, 0x00, 0x00, 0x80, 0x3f, 0x3b, 0x6e,
    ])
    .unwrap();
    assert_eq!(packet.data_type, BinaryDataType::F32);
    let decoded = packet.decode_values::<4>().unwrap();
    let expected = f32::from_bits(0x4048_f5c3);
    assert!(matches!(decoded[0], BinaryValue::F32(value) if (value - expected).abs() < 0.0001));
    assert!(matches!(decoded[1], BinaryValue::F32(value) if (value - 1.0).abs() < 0.0001));

    let empty = sdi12_core::parse_binary_packet(&[0x31, 0x00, 0x00, 0x00, 0x0e, 0xfc]).unwrap();
    assert_eq!(empty.data_type, BinaryDataType::InvalidRequest);
    assert!(empty.payload.is_empty());
}

#[test]
fn ascii_value_fragmentation_vector_parses_all_values() {
    let response =
        sdi12_core::parse_data_response::<16>(b"0+1.11+2.22+3.33+4.44+5.55+6.66\r\n", false)
            .unwrap();
    assert_eq!(response.raw_values_len, 30);
    assert_eq!(response.values.len(), 6);
    assert_eq!(response.values[5].as_str(), "+6.66");

    let mut values: Vec<sdi12_core::AsciiValue, 16> = Vec::new();
    sdi12_core::parse_ascii_values("+7.77+8.88+9.99", &mut values).unwrap();
    assert_eq!(values.len(), 3);
}

#[test]
fn data_response_values_field_limits_follow_spec_context() {
    let long_values = b"0+1234567+1234567+1234567+1234567+1234567\r\n";
    assert_eq!(
        sdi12_core::parse_data_response_limited::<8>(
            long_values,
            false,
            sdi12_core::ValuesFieldLimit::Standard,
        )
        .unwrap_err(),
        sdi12_core::Error::InvalidLength
    );

    let parsed = sdi12_core::parse_data_response_limited::<8>(
        long_values,
        false,
        sdi12_core::ValuesFieldLimit::Large,
    )
    .unwrap();
    assert_eq!(parsed.raw_values_len, 40);
    assert_eq!(parsed.values.len(), 5);
}
