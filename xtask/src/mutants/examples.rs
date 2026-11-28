use super::Mutation;

pub const MUTATIONS: &[Mutation] = &[
    Mutation {
        name: "plug: Toggle turns on",
        file: "plug.rs",
        old: "            TOGGLE => !self.on,\n",
        new: "            TOGGLE => true,\n",
    },
    Mutation {
        name: "plug: a switch of the relay not reported",
        file: "plug.rs",
        old: "            cx.changed(ON_OFF_AT);\n",
        new: "",
    },
    Mutation {
        name: "plug: the relay not kept in NV",
        file: "plug.rs",
        old: "            Self::announce(cx);\n            self.store(cx);\n",
        new: "            Self::announce(cx);\n",
    },
    Mutation {
        name: "plug: a new reading not announced",
        file: "plug.rs",
        old: "        self.meter = meter;\n        Self::announce(cx);\n",
        new: "        self.meter = meter;\n",
    },
    Mutation {
        name: "plug: power through an open relay",
        file: "plug.rs",
        old: "            false => Reading { milliamps: 0, deciwatts: 0, ..self.meter },\n",
        new: "            false => self.meter,\n",
    },
    Mutation {
        name: "plug: StartUpOnOff toggle keeps the previous value",
        file: "plug.rs",
        old: "            START_UP_TOGGLE => !previous,\n",
        new: "            START_UP_TOGGLE => previous,\n",
    },
    Mutation {
        name: "plug: a reserved StartUpOnOff accepted",
        file: "plug.rs",
        old: "            [START_UP_OFF | START_UP_ON | START_UP_TOGGLE | START_UP_PREVIOUS] => Status::SUCCESS,\n",
        new: "            [_] => Status::SUCCESS,\n",
    },
    Mutation {
        name: "plug: the factory reset leaves StartUpOnOff as it was",
        file: "plug.rs",
        old: "        self.start_up = START_UP_DEFAULT;\n        self.store(cx);\n",
        new: "        self.store(cx);\n",
    },
    Mutation {
        name: "plug: the end of the identification not shown",
        file: "plug.rs",
        old: "            self.identifying = seconds != 0;\n",
        new: "            self.identifying |= seconds != 0;\n",
    },
    Mutation {
        name: "plug: a current divisor of 1",
        file: "plug.rs",
        old: "(0x0603, 1000)",
        new: "(0x0603, 1)",
    },
    Mutation {
        name: "thermometer: Basic says mains",
        file: "thermometer.rs",
        old: "    BasicInfo { power_source: PowerSource::Battery, ..BasicInfo::new(node) }\n",
        new: "    BasicInfo::new(node)\n",
    },
    Mutation {
        name: "thermometer: no wake for the next measurement",
        file: "thermometer.rs",
        old: "        let measure = joined.then_some(self.measure_at);\n",
        new: "        let measure = None;\n",
    },
    Mutation {
        name: "thermometer: the battery without its low voltage alarm",
        file: "thermometer.rs",
        old: "    Battery::new(EP, BATTERY).with_alarms(ALARM_MIN_VOLTAGE, LOW_100MV, [0; 3])\n",
        new: "    Battery::new(EP, BATTERY)\n",
    },
    Mutation {
        name: "thermometer: a reading of the temperature not kept",
        file: "thermometer.rs",
        old: "        self.temperature.set(cx, Some(centi_c));\n",
        new: "",
    },
    Mutation {
        name: "switch: a hold moves up first",
        file: "switch.rs",
        old: "        let direction = if self.down { Direction::Down } else { Direction::Up };\n",
        new: "        let direction = if self.down { Direction::Up } else { Direction::Down };\n",
    },
    Mutation {
        name: "switch: a press sends On",
        file: "switch.rs",
        old: "        self.send(cx, client::toggle());\n",
        new: "        self.send(cx, client::on());\n",
    },
    Mutation {
        name: "switch: the release sends nothing",
        file: "switch.rs",
        old: "            Wake::Input(RELEASE) => self.released(cx),\n",
        new: "",
    },
    Mutation {
        name: "switch: a Default Response not told",
        file: "switch.rs",
        old: "            Event::DefaultResponse { handle, status, .. } => self.tell(handle, Told::Answered(status)),\n",
        new: "",
    },
    Mutation {
        name: "switch: the stack's default poll",
        file: "switch.rs",
        old: "        cx.set_poll(POLLS);\n",
        new: "",
    },
];
