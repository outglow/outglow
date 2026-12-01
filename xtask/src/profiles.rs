pub struct Profile {
    pub name: &'static str,
    pub zigbee: &'static [&'static str],
    pub firmware: &'static [&'static str],
    pub tc32: bool,
    pub limits: &'static [(&'static str, usize)],
    pub image_limits: &'static [(&'static str, usize)],
}

pub const PROFILES: &[Profile] = &[
    Profile { name: "router-light", zigbee: &["profile-router-light"], firmware: &["ble", "sense"], tc32: true, limits: &[], image_limits: &[("HEARD", 0)] },
    Profile { name: "router", zigbee: &["profile-router"], firmware: &[], tc32: false, limits: &[], image_limits: &[] },
    Profile { name: "end-device", zigbee: &["profile-end-device"], firmware: &[], tc32: false, limits: &[], image_limits: &[] },
    Profile { name: "sleepy-sensor", zigbee: &["profile-sleepy-sensor"], firmware: &["sensor"], tc32: true, limits: &[], image_limits: &[] },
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
    Image { name: "sensor", stack: "profile-sleepy-sensor", firmware: &["sensor"], lamp: false },
];

pub const SLEEPS_DEEP: &str = "sensor";

pub const NONE: &str = "none";

pub const LIMITS: [&str; 16] = ["NEIGHBORS", "HEARD", "ROUTES", "DISCOVERIES", "BTT", "HELD", "BCAST", "APS_DUPS", "GROUPS", "BINDINGS", "ADDR_MAP", "CHILDREN", "INDIRECT", "CANDIDATES", "APS_ACKED", "MAX_TRANSFER"];

pub const CHECKED_LIMITS: &[(&str, &[&str], &[(&str, usize)])] = &[("router without children", &["profile-router"], &[("CHILDREN", 0)])];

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
    "zcl-client",
    "finding-binding",
    "eui64",
    "sender-check",
    "extra-default-reports",
    "fwlog",
];
