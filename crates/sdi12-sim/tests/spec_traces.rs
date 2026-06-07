mod support;

#[cfg(feature = "serde")]
#[test]
fn golden_identify_static_sensor_matches_committed_projection() {
    let projection = support::traces::semantic_json_identify_projection();
    assert_eq!(projection.format_version(), 2);

    let actual = serde_json::to_string_pretty(&projection).unwrap();
    let expected = include_str!("golden/identify_static.v2.json").trim_end();
    assert_eq!(actual, expected, "\nactual:\n{actual}");
}
