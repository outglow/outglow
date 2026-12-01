pub struct Profile {
    pub zigbee: &'static [&'static str],
    pub limits: &'static [(&'static str, usize)],
    pub image_limits: &'static [(&'static str, usize)],
}

pub const PROFILES: &[Profile] = &[
    Profile { zigbee: &["profile-router-light"], limits: &[], image_limits: &[("HEARD", 0)] },
    Profile { zigbee: &["profile-sleepy-sensor"], limits: &[], image_limits: &[] },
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

pub const LIMITS: [&str; 16] = ["NEIGHBORS", "HEARD", "ROUTES", "DISCOVERIES", "BTT", "HELD", "BCAST", "APS_DUPS", "GROUPS", "BINDINGS", "ADDR_MAP", "CHILDREN", "INDIRECT", "CANDIDATES", "APS_ACKED", "MAX_TRANSFER"];
