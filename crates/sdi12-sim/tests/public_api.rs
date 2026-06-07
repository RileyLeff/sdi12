#[test]
fn public_api_surface_snapshot() {
    let tests = trybuild::TestCases::new();
    tests.pass("tests/trybuild/public_api_surface.rs");
    tests.compile_fail("tests/trybuild/reserved_future_exports.rs");
}
