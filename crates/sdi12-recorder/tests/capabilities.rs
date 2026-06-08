#[test]
fn recorder_capability_bounds_are_checked() {
    let cases = trybuild::TestCases::new();
    cases.pass("tests/trybuild/recorder_full_bus.rs");
    cases.compile_fail("tests/trybuild/recorder_missing_line_control.rs");
    cases.compile_fail("tests/trybuild/recorder_embedded_io_not_full_bus.rs");
}
