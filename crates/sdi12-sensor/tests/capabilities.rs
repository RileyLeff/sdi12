#[test]
fn sensor_capability_bounds_are_checked() {
    let cases = trybuild::TestCases::new();
    cases.pass("tests/trybuild/sensor_full_responder_bus.rs");
    cases.compile_fail("tests/trybuild/sensor_missing_break_detection.rs");
}
