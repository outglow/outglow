pub struct Profile {
    pub name: &'static str,
    pub zigbee: &'static [&'static str],
    pub firmware: &'static [&'static str],
    pub tc32: bool,
}

pub const PROFILES: &[Profile] = &[
    Profile { name: "router-light", zigbee: &["profile-router-light", "sense"], firmware: &["ble", "sense"], tc32: true },
    Profile { name: "router", zigbee: &["profile-router"], firmware: &[], tc32: false },
    Profile { name: "end-device", zigbee: &["profile-end-device"], firmware: &[], tc32: false },
    Profile { name: "sleepy-sensor", zigbee: &["profile-sleepy-sensor"], firmware: &[], tc32: false },
];

pub const NONE: &str = "none";

pub const FEATURES: &[&str] = &[
    "router",
    "parent",
    "green-power-proxy",
    "touchlink-target",
    "touchlink-initiator",
    "ota-client",
    "fragmentation",
    "groups",
    "diagnostics",
    "blackbox",
    "sleepy",
    "power-config",
    "poll-control",
    "sense",
];
