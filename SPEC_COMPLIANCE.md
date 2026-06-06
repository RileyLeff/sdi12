# SDI-12 1.4 Compliance Matrix

This matrix tracks SDI-12 Version 1.4 behavior against the Rust implementation. It is intentionally conservative: a row is `Implemented` only when current code and tests directly cover it. `Partial` means there is useful support, but not enough to claim spec parity.

Status legend:

- `Implemented`: Code and tests currently cover the behavior.
- `Partial`: Some code exists, but behavior is incomplete or not fully verified.
- `Planned`: Required by the plan, but not implemented yet.
- `Adapter`: Depends on physical bus adapter capabilities.
- `Hardware validation`: Implementable in software, but strict correctness requires target hardware/OS validation.

## Electrical Interface

| Spec | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| 3.0 | SDI-12 bus has serial data, ground, and 12 V conductors. | Adapter/docs | Partial | `docs/hardware.md` | Adapter examples still need concrete wiring diagrams. |
| 3.0 | Bus supports at least 10 sensors with 200 ft cable each. | Adapter/docs | Hardware validation | `docs/hardware.md` | Electrical validation is hardware and installation dependent. |
| 3.1 | Data line is bidirectional and tri-state. | Bus/adapter | Partial | `DriveLine`; `ReleaseLine`; `SendBreak`; fake bus tests; `docs/hardware.md` | Adapter implementations still need hardware validation. |
| 3.1 | Data line uses negative logic: marking is logical 1 and low voltage, spacing is logical 0 and high voltage. | Bus/adapter/docs | Partial | `LineState::{Marking, Spacing}`; `docs/hardware.md` | Adapters must still document target-specific inversion/electrical interface. |
| 3.1.1 | Data line slew rate must not exceed 1.5 V/us. | Adapter/hardware | Hardware validation | `docs/hardware.md` | Circuit measurement required. |
| 3.1.2 | Transmitter-on DC source resistance is >1000 and <2000 ohms. | Adapter/hardware | Hardware validation | `docs/hardware.md` | Circuit measurement required. |
| 3.1.2 | Transmitter-off resistance to ground is 160K to 360K ohms. | Adapter/hardware | Hardware validation | `docs/hardware.md` | Circuit measurement required. |
| 3.2 | Ground line grounding guidance and max voltage drop. | Adapter/docs | Partial | `docs/hardware.md` | Concrete adapter wiring examples still planned. |
| 3.2.1 | Transient protection recommended. | Adapter/docs | Partial | `docs/hardware.md` | Concrete adapter circuits still planned. |
| 3.3 | 12 V line is 9.6 V to 16 V under load. | Adapter/docs | Partial | `docs/hardware.md` | Supply/load validation is hardware dependent. |
| 3.4 | Connector type unspecified. | Docs | Partial | `docs/hardware.md` | Product examples should document their own pinouts. |

## Byte Framing And Characters

| Spec | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| 4.1 | SDI-12 baud rate is 1200. | Bus/adapter | Partial | `sdi12-bus::BAUD_RATE`; `configures_ascii_and_binary_frame_modes` | Hardware validation still adapter-specific. |
| 4.1 | Normal byte frame is 1 start, 7 data, even parity, 1 stop. | Bus/core/adapter | Partial | `FrameMode::Ascii7E1`; `FrameMode::PackedAscii7E1Over8N1`; `SetFrameMode`; parity tests; `configures_ascii_and_binary_frame_modes` | Hardware validation still adapter-specific. |
| 4.2 | Commands and normal responses use printable ASCII, with CR/LF response terminator. | Core | Implemented | Core parser tests, spec vectors | Exceptions tracked separately. |
| 4.2 | CRC second/third characters may be non-printable. | Core | Implemented | CRC encode/decode tests | Current parser permits CRC bytes through `decode_crc_ascii`. |
| 4.2 | High-volume binary packet payload may contain arbitrary bytes. | Core | Implemented | Binary packet spec vectors | Adapter frame switching still partial. |
| 4.3 | Standard addresses `0` through `9` are required. | Core | Implemented | `Address::new`, command tests | Extended `A-Z` and `a-z` also supported. |
| 4.3 | Response starts with sensor address for verification. | Core/recorder | Partial | Parser tests, recorder address checks | More recorder flows need coverage. |

## Basic Commands

| Spec | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| 4.4 | First command/response character is address; command ends with `!`; response ends with CR/LF. | Core | Implemented | `spec_vectors.rs`; `command_builders_encode_all_command_families`; `rejects_invalid_commands_before_writing` | Extended multi-line response is separate. |
| 4.4 | Malformed reserved basic commands are rejected rather than treated as extensions. | Core | Implemented | `malformed_basic_command_vectors_are_rejected`; `rejects_query_target_with_command_body`; core parser unit tests | Explicit extended parser remains available for manufacturer commands. |
| 4.4 | Basic commands must not affect sensor calibration. | Sensor/docs | Partial | `docs/sensor_handler_contract.md` | Framework routes basic commands; device-specific calibration behavior remains handler responsibility. |
| 4.4 | D response values field max is 35 for non-concurrent/non-high-volume, 75 otherwise. | Core/recorder/sensor | Implemented | `ValuesFieldLimit`; `data_response_values_field_limits_follow_spec_context`; recorder/sensor limited parse/write paths | Adapter timing still tracked separately. |
| 4.4.1 | Acknowledge active `a!` returns `a<CR><LF>`. | Core/recorder/sensor | Implemented | Core, recorder, sensor tests |  |
| 4.4.2 | Identification `aI!` returns version, vendor, model, sensor version, optional extra. | Core/sensor/recorder | Implemented | Core and sensor tests; `command_builders_encode_all_command_families` | Need stricter field docs. |
| 4.4.3 | Address query `?!` returns sensor address; multiple sensors contend. | Core/sensor/recorder | Partial | Parser and sensor tests | Bus contention handling planned. |
| 4.4.4 | Change address `aAb!` returns new or original address. | Core/sensor/recorder | Partial | Core tests; `change_address_accepts_new_or_original_address_response`; `async_change_address_accepts_new_or_original_address_response`; sensor tests; `serve_one_honors_address_change_quiet_period`; `serve_one_async_honors_address_change_quiet_period` | Recorder accepts only the original or requested new address; sensor runtime supports an opt-in one-second non-response window after address changes. Hardware validation remains open. |
| 4.4.5 | Start measurement `aM!` returns `atttn`. | Core/sensor/recorder | Partial | Core vectors, recorder/sensor tests | Full lockout/service-request flow incomplete. |
| 4.4.5 | `ttt == 000` means data immediately available. | Recorder/sensor | Partial | `d0_after_immediate_measurement_omits_initial_break`; `async_d0_after_immediate_measurement_omits_initial_break`; `break_does_not_abort_immediate_non_concurrent_measurement`; sensor tests | Recorder collection now treats immediate `D0` as same-sensor no-break traffic; broader scheduler integration remains partial. |
| 4.4.5 | If `ttt != 000`, recorder waits service request or full `ttt`; no other sensor communication. | Recorder | Partial | Initial `collect_ascii`; `d0_after_service_request_omits_initial_break`; `MeasurementSession`; `MeasurementScheduler`; `measurement_session_tracks_lockout_until_service_request_or_ttt`; `scheduler_tracks_nonconcurrent_lockout_until_service_request_or_ttt` | Recorder exposes lockout/readiness state and a scheduler helper for non-concurrent waits; hardware timing and app-level scheduling policy remain integration concerns. |
| 4.4.5 | Sensor retains measured data until another data-returning command. | Sensor | Partial | Responder pending state; `repeated_d_commands_return_retained_data_until_next_measurement`; `serve_one_break_after_processing_time_preserves_data` | Handler owns the actual measurement buffer; responder preserves pending transfer identity across repeated `D` requests. |
| 4.4.5.1 | Break before service request aborts `M`; later `D` returns no data. | Sensor/recorder | Partial | `break_aborts_processing_non_concurrent_measurement`; `break_does_not_abort_immediate_non_concurrent_measurement`; `serve_one_break_during_nonconcurrent_processing_aborts_data` | Runtime and manual break handling distinguish still-processing non-concurrent measurements from immediate or ready data; recorder abort API planned. |
| 4.4.6 | Service request is `a<CR><LF>` after `M`, `MC`, or `V` when data are ready. | Sensor/recorder | Partial | `service_request_is_one_shot_only_when_required`; `service_request_waits_until_measurement_ready`; `timed_service_request_reports_pending_then_ready_before_ttt`; `serve_service_request_since_uses_fake_time_deadline`; `serve_service_request_writes_one_shot_request_when_due`; `service_request` helper | Sensor runtime can write the one-shot request after handler readiness and expose timed pending/ready outcomes; full Appendix B state-machine integration remains planned. |
| 4.4.6 | Service request required if sensor reports one second or longer; forbidden if zero seconds. | Sensor | Partial | `service_request_is_one_shot_only_when_required`; `service_request_waits_until_measurement_ready`; `timed_service_request_expires_at_ttt_boundary`; `serve_service_request_since_expires_without_writing_at_ttt`; `serve_service_request_is_quiet_when_not_due` | Covers responder obligation flag, readiness gating, one-shot helper, fake-time runtime writes, and expiration at the `ttt` boundary; full Appendix B state-machine integration remains planned. |
| 4.4.7 | Concurrent measurement `aC!` returns `atttnn`, allows other sensors during measurement. | Core/recorder/sensor | Partial | Core vectors, `MeasurementSession`; `MeasurementScheduler`; `concurrent_measurement_session_allows_other_sensor_traffic_while_waiting`; `scheduler_allows_concurrent_overlap_and_polls_after_processing_time` | Recorder exposes concurrent wait state and a no-std scheduler helper for overlapping sessions; application policy still chooses which ready session to collect first. |
| 4.4.7 | Concurrent measurement must not issue service request. | Sensor/recorder | Partial | `MeasurementKind::is_concurrent`; `service_request_is_one_shot_only_when_required`; `concurrent_measurement_session_allows_other_sensor_traffic_while_waiting`; `scheduler_allows_concurrent_overlap_and_polls_after_processing_time` | Recorder and sensor distinguish processing-time waits from service-request waits; scheduler polls by processing-time deadline rather than service request. |
| 4.4.7.1 | Valid command to same sensor during concurrent measurement aborts unless retrieving completed data. | Sensor | Partial | `same_address_command_aborts_concurrent_measurement`; `early_d_command_aborts_concurrent_measurement`; `d_command_after_concurrent_processing_preserves_data` | Handler readiness is used to distinguish early `D` from valid data retrieval after processing. |
| 4.4.8 | Send data `aD0! ... aD9!` returns values with optional CRC. | Core/recorder/sensor | Partial | Core vectors, recorder/sensor tests | Fragmentation helper incomplete. |
| 4.4.8 | Values require sign, 1-7 digits, optional decimal, max 9 chars. | Core | Implemented | `AsciiValue` tests |  |
| 4.4.8 | Sensor must not split an individual data value across D responses. | Sensor/core | Partial | `fragment_ascii_values`; `ascii_values_fragment`; `fragments_ascii_values_without_splitting_values`; `responder_fragments_retained_ascii_values_without_splitting_values` | Responder can auto-fragment opt-in retained ASCII value sets; handler-indexed high-volume fragmentation remains handler-owned. |
| 4.4.8 | Empty valid D response means measurement aborted. | Core/sensor/recorder | Partial | Sensor abort test; `empty_data_response_after_nonzero_count_reports_measurement_aborted` | Binary/edge scheduler interpretation still partial. |
| 4.4.8.1 | Continuous `aR0! ... aR9!` returns D-style data without prior M. | Core/sensor/recorder | Partial | Parser, recorder methods, metadata polling test, `unsupported_continuous_measurement_returns_address_only_response` | Broader indexed coverage still useful. |
| 4.4.9 | Additional `M1 ... M9` supported; unsupported returns `a0000`. | Core/sensor/recorder | Partial | Parser; `unsupported_indexed_measurement_commands_return_zero_count_status`; `zero_count_collection_does_not_send_data_command` | Recorder stops collection without `D` reads when status reports zero values. |
| 4.4.10 | Additional `C1 ... C9` supported; unsupported returns `a00000`. | Core/sensor/recorder | Partial | Parser; `unsupported_indexed_measurement_commands_return_zero_count_status` | Recorder flow coverage still partial. |
| 4.4.11 | Verification `aV!` returns M-style status and D-style diagnostic data. | Core/sensor/recorder | Partial | Parser/status code; `verification_starts_diagnostic_transfer`; `collects_verification_diagnostic_data` | End-to-end responder and recorder paths are covered; broader delayed-service-request verification timing remains part of scheduler work. |

## CRC

| Spec | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| 4.4.12 | CRC commands `MC`, `MCn`, `CC`, `CCn`, and `RCn` append CRC to data responses. | Core/recorder/sensor | Partial | Core CRC vectors; `starts_measurement_and_returns_data_with_crc`; `crc_concurrent_and_continuous_commands_append_crc`; `reads_continuous_crc_response` | Additional indexed-family tests still useful. |
| 4.4.12 | CRC command produces same measurements as non-CRC variant. | Sensor/docs | Partial | `docs/sensor_handler_contract.md`; `crc_measurement_returns_same_values_as_non_crc_variant`; `crc_concurrent_and_continuous_commands_append_crc` | Framework carries CRC mode; handler owns semantic equivalence of measured values. |
| 4.4.12.1 | CRC-16 algorithm initialized to zero with polynomial `0xA001`. | Core | Implemented | CRC spec examples |  |
| 4.4.12.2 | CRC encoded as three ASCII characters after data before CR/LF. | Core | Implemented | CRC spec examples; `crc_ascii_round_trips` |  |
| 4.4.12 | Version 1.3+ sensors must support CRCs. | Sensor/compliance | Partial | Sensor can respond with CRC | Compliance profile planned. |

## Extended And Transparent Commands

| Spec | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| 4.4.13 | Extended commands are address-prefixed, `!`-terminated, address-prefixed response, CR/LF-terminated. | Core/sensor/recorder | Partial | `Command::Extended`, sensor hooks, explicit parser tests | User-facing docs and exact transparent-mode timing still planned. |
| 4.4.13 | Extended commands should be prefixed with uppercase `X`, but not required. | Core/docs | Partial | `explicit_extended_command_parser_accepts_manufacturer_commands` | Need user-facing docs. |
| 4.4.13.1 | Multi-line extended response starts first line with STX after address. | Core/sensor/recorder | Implemented | `extended_multiline_text_vector_parses`; `parses_and_writes_extended_text_response`; `extended_command_returns_multi_line_text`; `transparent_extended_text_reads_until_etx` |  |
| 4.4.13.1 | Multi-line final line followed by ETX after CR/LF. | Core/sensor/recorder | Implemented | `extended_multiline_text_vector_parses`; `parses_and_writes_extended_text_response`; `transparent_extended_text_reads_until_etx` | Writer emits ETX without inventing a trailing CR/LF. |
| 4.4.13.1 | Each text line max 75 chars excluding address/STX/CR/LF/ETX. | Core | Implemented | `rejects_malformed_extended_text_responses` |  |
| 4.4.13.1 | No CRC appended to multi-line text. | Core/sensor | Implemented | `write_extended_text_response`; `extended_command_returns_multi_line_text` | Writer has no CRC path for extended text. |
| 4.4.13.1 | Inter-line time must be <=150 ms. | Bus/recorder/sensor | Partial | `EXTENDED_TEXT_INTERLINE_MAX`; `transparent_extended_text_reads_until_etx` | Recorder read timeout modeled; full fake-time sensor/adapter timing planned. |
| 4.4.14 | Transparent mode buffers external command, wakes sensor, sends command, relays response. | Recorder | Partial | `transparent_command`; `transparent_extended_text` | Multi-line collection exists; strict timing/state-machine coverage incomplete. |

## High-Volume Commands

| Spec | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| 5.1 | High-volume ASCII `aHA!` returns `atttnnn`. | Core/recorder/sensor | Partial | Parser/status vectors; `high_volume_ascii_returns_three_digit_status_and_crc_data`; `collects_high_volume_ascii_with_crc_fragments` | Scheduler timing still partial. |
| 5.1 | High-volume ASCII data uses `D0 ... D999`, no leading zeros. | Core/recorder/sensor | Partial | Parser supports `D999` and rejects padded indices; malformed vector tests; `collects_high_volume_ascii_with_crc_fragments`; `reads_high_volume_ascii_fragment_999_without_padded_index`; `collects_999_high_volume_ascii_fragments_without_padded_indices`; `responder_fragments_retained_ascii_values_without_splitting_values` | Recorder covers the `D999` boundary and a 999-fragment high-volume collection without padded indices; very large sensor high-volume data remains handler-indexed. |
| 5.1 | High-volume ASCII D responses max 75 chars and always include CRC. | Core/recorder/sensor | Partial | `expects_data_crc`; `ValuesFieldLimit::Large`; `collects_high_volume_ascii_with_crc_fragments`; `high_volume_ascii_returns_three_digit_status_and_crc_data` |  |
| 5.2 | High-volume binary `aHB!` returns `atttnnn`. | Core/recorder/sensor | Partial | Parser/status vectors; `collects_high_volume_binary_values`; `collects_high_volume_binary_values_with_mixed_packet_types`; `collect_binary_from_unready_session_reports_not_ready`; `zero_count_binary_collection_does_not_send_data_command`; `binary_high_volume_packet_round_trip` | Recorder binary collection now uses `MeasurementSession`; broader concurrent scheduler timing still partial. |
| 5.2 | Binary retrieval uses `DB0 ... DB999`, no leading zeros. | Core/recorder/sensor | Partial | Parser rejects padded indices; recorder binary tests; `command_builders_encode_all_command_families`, `collects_high_volume_binary_values`, `collects_high_volume_binary_values_with_mixed_packet_types` | Runtime frame switching is covered in fake bus; hardware validation remains adapter-specific. |
| 5.2 | DB response frame is 8 data bits, no parity. | Bus/adapter/recorder | Partial | `FrameMode::Binary8N1`; `configures_ascii_and_binary_frame_modes` | Hardware validation still adapter-specific. |
| 5.2 | Binary packet: address, 16-bit little-endian size, data type, <=1000 byte payload, 16-bit little-endian CRC. | Core | Implemented | Binary packet vectors; `rejects_invalid_binary_empty_packet_shapes` | Parser and writer reject non-canonical type-0/payload combinations. |
| 5.2 | Empty invalid DB packet has address, zero size, zero data type, CRC. | Core | Implemented | Binary packet vectors; `writes_empty_and_rejects_mixed_binary_values`; `rejects_invalid_binary_empty_packet_shapes` | Type 0 is accepted only for the six-byte empty invalid-request packet shape. |
| 5.2.1 | Binary data types 0-10 supported. | Core | Implemented | `writes_and_decodes_all_binary_value_types`; binary packet vectors | Core exposes raw packet APIs and typed `BinaryValue` helpers. |
| 5.3 | High-volume commands are concurrent commands. | Core/recorder/sensor | Partial | `is_concurrent`; `MeasurementScheduler`; high-volume collection tests | Scheduler treats high-volume sessions as processing-time waits; hardware timing remains adapter-specific. |
| 5.4 | Version 1.4 recorders must support high-volume commands. | Recorder/compliance | Partial | `collects_high_volume_ascii_with_crc_fragments`; `collects_999_high_volume_ascii_fragments_without_padded_indices`; `collects_high_volume_binary_values`; `collect_binary_from_unready_session_reports_not_ready`; `MeasurementScheduler` | ASCII and binary collection paths use session readiness; scheduler helper can overlap high-volume/concurrent sessions, while app policy owns collection order. |
| 5.4 | Sensors not supporting high-volume should return `a000000`. | Sensor | Implemented | `unsupported_high_volume_commands_return_zero_count_status` | Handler expresses unsupported high-volume by returning `MeasurementPlan::unavailable(kind.count_width())`. |

## Metadata Commands

| Spec | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| 6.1 | Identify measurement commands insert `I` after address and return same status as measurement without starting it. | Core/recorder/sensor | Partial | Parser/status tests; `identify_measurement_reports_status_without_replacing_pending_data`; `identify_measurement_without_pending_data_does_not_start_data_transfer` | Sensor responder now covers non-mutating identify behavior; recorder indexed identify coverage can still be expanded. |
| 6.1 | Continuous measurements do not have identify measurement commands. | Core | Implemented | `malformed_basic_command_vectors_are_rejected`; `malformed_reserved_commands_do_not_fall_back_to_extended` | Metadata parameter commands such as `IR0_001` remain valid. |
| 6.1 | `IHA` and `IHB` return high-volume status. | Core/recorder/sensor | Partial | Parser tests |  |
| 6.2 | Identify measurement parameter commands use `_nnn` before `!`. | Core/recorder/sensor | Implemented | Metadata command vectors |  |
| 6.2 | Metadata response is CSV, first two fields required. | Core/sensor | Implemented | `parses_metadata_response_with_crc`; `enforces_metadata_response_length_and_field_rules`; `metadata_command_returns_csv_response` | Core enforces syntactic fields; semantic field meaning is handler/docs responsibility. |
| 6.2.1 | Field one should use concise ID/SHEF code when appropriate. | Sensor/docs | Partial | `docs/sensor_handler_contract.md` | Semantic appropriateness is handler/device documentation responsibility. |
| 6.2.2 | Field two contains units; present even when unitless. | Core/sensor | Partial | Parser requires >=2 fields | No semantic enforcement beyond presence. |
| 6.2.3 | Optional fields allowed; comma/semicolon delimiters not allowed in fields. | Core/sensor | Implemented | `enforces_metadata_response_length_and_field_rules` | Writer rejects commas/semicolons inside fields; parser rejects interior semicolons. |
| 6.2.3 | Metadata response through semicolon max 75 chars. | Core/sensor | Implemented | `enforces_metadata_response_length_and_field_rules` | CRC characters and CRLF are excluded from the 75-character data-part limit. |
| 6.2.3 | Invalid parameter returns address-only response, with CRC if expected. | Sensor/core | Implemented | `writes_metadata_invalid_parameter_response_with_optional_crc`; `metadata_invalid_parameter_uses_crc_when_command_requires_it` |  |
| 6.2.3 | Continuous metadata is polled by incrementing parameter until invalid. | Recorder/sensor | Implemented | `polls_continuous_metadata_until_invalid_parameter`; `metadata_invalid_parameter_uses_crc_when_command_requires_it` | Recorder helper is callback-based so borrowed CSV fields do not escape the reusable read buffer. |
| 6.3 | Version 1.4 sensors must support metadata commands. | Sensor/compliance | Partial | Handler hook exists | Compliance profile planned. |
| 6.3 | Recorder transparent mode is sufficient metadata support. | Recorder | Partial | `transparent_command` | Multi-line and strict timing incomplete. |

## Timing And Flow Control

| Spec | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| 7.0 | Timing tolerance is +/-0.40 ms except inter-character max 1.66 ms. | Bus/tests | Partial | Constants; `MonotonicClock`; `fake_bus_advances_deterministic_time`; `fake_bus_timestamps_writes_and_advances_byte_time` | Full flow-chart fake-time tests planned. |
| 7.0 | Recorder break is spacing for at least 12 ms. | Bus/recorder | Partial | `send_break` fake bus test | Adapter enforcement planned. |
| 7.0 | Sensor ignores spacing <6.5 ms and recognizes >12 ms as break. | Sensor/adapter | Partial | Constants; `BusEvent::Break(Duration)`; `DetectBreak`; `serve_one_ignores_short_breaks`; `serve_one_writes_response_after_valid_break_and_mark` | Runtime requires >=12 ms break; adapter electrical validation still planned. |
| 7.0 | After break, sensor detects 8.33 ms marking before address. | Sensor/bus | Partial | `serve_one_requires_mark_before_command`; `serve_one_writes_response_after_valid_break_and_mark` | Covered in blocking fake-bus runtime; broader polling/async runtime planned. |
| 7.0 | Sensor wakes and detects command start within 100 ms after break. | Sensor/adapter | Partial | `serve_one_times_out_when_command_start_is_missing` | Blocking runtime uses `SENSOR_WAKE_MAX`; hardware validation still adapter-specific. |
| 7.0 | Recorder releases data line within 7.5 ms after command. | Recorder/adapter | Partial | `release_line` call | Timing proof planned. |
| 7.0 | Sensor marks 8.33 ms before response; first response byte starts within 15 ms after command stop bit. | Sensor/adapter | Partial | `serve_one_writes_response_after_valid_break_and_mark` | Blocking runtime drives mark before response; exact first-byte timing depends on adapter write implementation. |
| 7.0 | Sensor releases data line within 7.5 ms after response. | Sensor/adapter | Partial | `serve_one_writes_response_after_valid_break_and_mark` | Blocking runtime releases after write/flush; hardware timing validation remains adapter-specific. |
| 7.0 | Max marking between characters is 1.66 ms. | Bus/recorder/sensor | Partial | Constants/read loop | Fake-time write/read enforcement planned. |
| 7.0 | Sensors return to low-power standby after invalid address or 100 ms marking. | Sensor/bus | Partial | `BusEvent::Idle(Duration)`; `DetectIdle`; `serve_one_returns_to_quiet_for_wrong_address`; `serve_one_times_out_when_command_start_is_missing` | Blocking runtime covers quiet outcomes; full low-power state modeling still planned. |
| 7.0 | New sensor address or >87 ms marking requires break. | Recorder | Partial | `new_sensor_address_gets_fresh_break`; `standalone_data_command_after_idle_boundary_sends_break`; `IDLE_BEFORE_BREAK_REQUIRED` | Conservative top-level/standalone paths covered; full scheduler tracking still planned. |
| 7.1 | D0 after same-sensor immediate response or service request within 87 ms does not require break; after >87 ms requires break. | Recorder | Partial | `d0_after_immediate_measurement_omits_initial_break`; `async_d0_after_immediate_measurement_omits_initial_break`; `d0_after_service_request_omits_initial_break`; `d0_after_recent_service_request_can_be_read_without_break`; `d0_after_stale_service_request_uses_break`; `collect_ascii_from_session` | Helper and session-based collection cover immediate and service-request `D0` decisions; full recorder scheduler still planned. |
| 7.2 | Recorder must support retries. | Recorder | Partial | `retries_after_no_response`; `retries_after_parity_error`; `retry_window_keeps_trying_until_sensor_wake_window_passes`; `breakless_d0_retry_repeats_outer_sequence_with_break` | Clock-backed retry loop is implemented for recorder transactions; hardware-specific event detection remains adapter-dependent. |
| 7.2 | Retry wait is at least 16.67 ms and no more than 87 ms after command. | Recorder | Partial | `retry_timing_keeps_retry_gap_bounded_and_late_retry_after_break_edge`; `retry_window_keeps_trying_until_sensor_wake_window_passes` | Fake-time tests cover ASCII transaction retry gaps; hardware timing remains adapter-specific. |
| 7.2 | At least one retry must be >100 ms after break falling edge. | Recorder | Partial | `retry_timing_keeps_retry_gap_bounded_and_late_retry_after_break_edge`; `retry_window_keeps_trying_until_sensor_wake_window_passes` | Retry-window helper keeps trying across the wake window before consuming the inner loop. |
| 7.2 | Retry on no response, 8.33 ms marking after response start, invalid response, parity, framing, CRC, contention. | Recorder/bus/core | Partial | No-response and invalid parse paths; `BusEvent::{ParityError, FramingError, BusContention, Timeout}`; `Error::{ParityError, FramingError, BusContention, Timeout}`; `fake_bus_read_event_reports_wire_failures`; `retries_after_parity_error`; `retries_after_invalid_response_format`; `undersized_response_buffer_surfaces_too_long_without_retry`; `too_many_values_surfaces_without_retry`; `retries_binary_packet_after_framing_error`; `retries_binary_packet_after_crc_error`; `service_request_wait_surfaces_bus_contention` | ASCII, extended-text, and binary recorder reads share the retry loop for typed parity/framing/contention and wire-originated protocol errors; local caller buffer/value-capacity errors surface immediately; exact 8.33 ms response-start marking detection remains adapter/event-model work. |
| Appendix B | Recorder flow chart nested inner/outer retries. | Recorder | Partial | `retry_window_keeps_trying_until_sensor_wake_window_passes`; `breakless_d0_retry_repeats_outer_sequence_with_break`; `retry_timing_keeps_retry_gap_bounded_and_late_retry_after_break_edge` | Nested outer/inner retry loop and 112.5 ms retry window are implemented with fake-time coverage; physical response-start edge cases remain adapter-dependent. |
| Appendix B | Sensor flow chart standby, command parsing, processing, service request, abort paths. | Sensor | Partial | Initial responder; `serve_one_*` blocking runtime tests; `serve_service_request_since_*` fake-time tests; `serve_one_break_during_nonconcurrent_processing_aborts_data`; `serve_one_break_after_processing_time_preserves_data`; concurrent abort tests | Runtime now applies break-abort behavior against fake-time measurement start state and direct responder tests cover concurrent abort/data-ready branches; full integrated runtime state chart remains incomplete. |

## Adapter And Platform Support

| Plan | Requirement | Applies To | Status | Evidence / Tests | Notes |
| --- | --- | --- | --- | --- | --- |
| Plan | Facade crate re-exports core crates and gates recorder/sensor APIs behind features. | Facade | Implemented | `sdi12` crate; workspace feature checks; facade fake examples; trybuild capability tests | Adapter and async re-exports are opt-in facade features. |
| Plan | Async bus traits are opt-in and expose recorder/responder timing capabilities. | Bus/recorder/sensor/adapters | Partial | Async capability traits; `AsyncBus`; `AsyncMonotonicClock`; `AsyncResponderBus`; `AsyncRecorder`; `serve_one_async`; `serve_service_request_since_async`; `async_fake_bus_mirrors_blocking_capabilities`; async recorder tests; async sensor runtime tests; async adapter tests; trybuild capability tests | Async transport boundary now mirrors blocking capability traits and allows byte-stream adapters to expose partial async capabilities without claiming full SDI-12 line control; async handler traits remain planned. |
| Plan | Generic bitbang adapter. | Adapter | Partial | `sdi12-adapter-bitbang`; `break_drives_spacing_then_releases_to_marking`; `writes_ascii_as_7e1_negative_logic_waveform`; `binary_mode_writes_raw_8n1_bits`; `std_delay_supports_host_side_bitbang_construction` | Transmit-side only; reads, edge timing, and sensor mode require target-specific timing support. |
| Plan | Packed UART adapter. | Adapter | Partial | `sdi12-adapter-packed-uart`; `FrameMode::PackedAscii7E1Over8N1`; `async_packs_ascii_writes_and_passes_binary_through`; packed adapter tests | Blocking and async wrappers pack ASCII and pass binary through; hardware UART break/line-release validation still adapter/platform dependent. |
| Plan | Embedded-io adapter. | Adapter | Partial | `sdi12-adapter-embedded-io`; `reads_and_writes_bytes_over_embedded_io`; `async_reads_and_writes_bytes_over_embedded_io` | Blocking and async byte-stream support exists; recorder/sensor use still requires composition with break/line-control capabilities. |
| Plan | Serialport adapter. | Adapter | Partial | `sdi12-adapter-serialport`; `configures_ascii_and_binary_frame_modes`; `reads_with_timeout_and_writes_bytes`; `break_control_maps_to_serial_break` | Host serial break/line-release semantics and electrical compliance require adapter hardware validation. |
| Plan | Linux GPIO adapter. | Adapter | Partial | `sdi12-adapter-linux-gpio`; `gpiocdev_recorder` example; Linux GPIO unit tests; `docs/platform_validation.md` | Best-effort semantic GPIO bus and Linux `gpiocdev` backend exist; recorder/responder compliance still needs board, OS, timing, and electrical validation. |
| Plan | Raspberry Pi `rppal` adapter. | Adapter | Partial | `sdi12-adapter-rppal`; `recorder` example; `docs/platform_validation.md` | Thin `rppal` GPIO backend reuses the shared Linux GPIO bus; Raspberry Pi timing/electrical validation remains required before compliance claims. |
| Plan | Embassy RP PIO adapter. | Adapter | Planned | `docs/platform_validation.md` | Strong recorder/sensor candidate for Pico/RP. |
| Plan | Embassy STM32 adapter. | Adapter | Planned | `docs/platform_validation.md` | UART/GPIO/timer family differences. |
| Plan | ESP UART/RMT adapter. | Adapter | Planned | `docs/platform_validation.md` | Family differences and timing validation. |
