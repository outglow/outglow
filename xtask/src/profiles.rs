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

pub struct Image {
    pub name: &'static str,
    pub stack: &'static str,
    pub firmware: &'static [&'static str],
    pub lamp: bool,
}

pub const IMAGES: &[Image] = &[
    Image { name: "bulb", stack: "profile-router-light", firmware: &["ble", "sense"], lamp: true },
    Image { name: "bulb-noble", stack: "profile-router-light", firmware: &["sense"], lamp: true },
    Image { name: "bulb-nosense", stack: "profile-router-light", firmware: &["ble"], lamp: true },
    Image { name: "bulb-trace", stack: "profile-router-light", firmware: &["ble", "sense", "trace"], lamp: true },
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
