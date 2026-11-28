use super::Mutation;

pub const MUTATIONS: &[Mutation] = &[
    Mutation {
        name: "ZCL-11: a temperature below the minimum is not held to it",
        file: "temperature.rs",
        old: "        if v < low {\n            low\n",
        new: "        if v < low - 1 {\n            low\n",
    },
    Mutation {
        name: "ZCL-11: Tolerance of a temperature is listed without being given",
        file: "temperature.rs",
        old: "            if id != TOLERANCE || self.tolerance.is_some() {",
        new: "            if true {",
    },
    Mutation {
        name: "ZCL-11: a new temperature is not announced",
        file: "temperature.rs",
        old: "            cx.changed(Self::measured_at(self.ep));\n",
        new: "",
    },
    Mutation {
        name: "ZCL-11: ClusterRevision of Temperature Measurement 2",
        file: "temperature.rs",
        old: "pub const REVISION: u16 = 3;",
        new: "pub const REVISION: u16 = 2;",
    },
    Mutation {
        name: "ZCL-11: a humidity above the maximum is not held to it",
        file: "humidity.rs",
        old: "        } else if v > high {",
        new: "        } else if v > high + 1 {",
    },
    Mutation {
        name: "ZCL-11: an unknown humidity is 0xFFFE",
        file: "humidity.rs",
        old: "pub const UNKNOWN: u16 = 0xFFFF;",
        new: "pub const UNKNOWN: u16 = 0xFFFE;",
    },
    Mutation {
        name: "ZCL-11: the lux are not interpolated between the points of the table",
        file: "illuminance.rs",
        old: " + a + (((b - a) * rest) >> n);",
        new: " + a;",
    },
    Mutation {
        name: "ZCL-11: the MeasuredValue of lux without its + 1",
        file: "illuminance.rs",
        old: "    let value = (total + 500) / 1000 + 1;",
        new: "    let value = (total + 500) / 1000;",
    },
    Mutation {
        name: "ZCL-11: more than 3.576 Mlx is not held to 0xFFFE",
        file: "illuminance.rs",
        old: "    if value > HIGHEST as u64 {",
        new: "    if false {",
    },
    Mutation {
        name: "ZCL-11: an illuminance too low to be measured is raised to the minimum",
        file: "illuminance.rs",
        old: "            Some(TOO_LOW) => TOO_LOW,\n",
        new: "",
    },
    Mutation {
        name: "ZCL-11: LightSensorType is listed without being given",
        file: "illuminance.rs",
        old: "                LIGHT_SENSOR_TYPE => self.sensor_type.is_some(),",
        new: "                LIGHT_SENSOR_TYPE => true,",
    },
    Mutation {
        name: "ZCL-11: physical contact and PIR is an ultrasonic sensor type",
        file: "occupancy.rs",
        old: "    (0x00, PHYSICAL_CONTACT | PIR),",
        new: "    (0x01, PHYSICAL_CONTACT | PIR),",
    },
    Mutation {
        name: "ZCL-11: a second unoccupied reading restarts the delay",
        file: "occupancy.rs",
        old: "            (false, s) if self.occupied && self.clear_at.is_none() => {",
        new: "            (false, s) if self.occupied => {",
    },
    Mutation {
        name: "ZCL-11: a movement within the delay does not end it",
        file: "occupancy.rs",
        old: "            (true, _) => {\n                self.clear_at = None;\n",
        new: "            (true, _) => {\n",
    },
    Mutation {
        name: "ZCL-11: an OccupiedToUnoccupiedDelay of 0xFFFF is taken",
        file: "occupancy.rs",
        old: "            (Some(_), &[lo, hi]) if u16::from_le_bytes([lo, hi]) <= DELAY_MAX_S => Status::SUCCESS,",
        new: "            (Some(_), &[_, _]) => Status::SUCCESS,",
    },
    Mutation {
        name: "ZCL-11: the end of the delay never comes",
        file: "occupancy.rs",
        old: "        if self.clear_at.is_some_and(|at| due(now, at)) {",
        new: "        if false {",
    },
    Mutation {
        name: "ZCL-11: the occupancy asks for no deadline",
        file: "occupancy.rs",
        old: "    pub const fn next_deadline(&self) -> Option<u32> {\n        self.clear_at\n",
        new: "    pub const fn next_deadline(&self) -> Option<u32> {\n        None\n",
    },
];
