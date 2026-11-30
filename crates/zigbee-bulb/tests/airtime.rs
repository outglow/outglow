use crate::sim::airtime;

const DRIVER: &str = include_str!("../../bulb-tc32/src/radio.rs");

#[test]
fn the_constants_of_the_simulated_air_time_are_those_of_the_radio_driver() {
    for (name, value) in airtime::DRIVER {
        let line = DRIVER.lines().find(|l| l.trim_start().starts_with(&format!("const {name}: "))).unwrap_or_else(|| panic!("{name} not in the driver"));
        let theirs: u64 = line.rsplit('=').next().unwrap().trim().trim_end_matches(';').parse().unwrap();
        assert_eq!(theirs, *value, "{name}");
    }
    assert_eq!(airtime::DRIVER.len(), 5);
}
