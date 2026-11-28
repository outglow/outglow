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
        name: "plug: Add Group If Identifying adds while not identifying",
        file: "plug.rs",
        old: "                return Some(match cx.identifying(ENDPOINT) {\n",
        new: "                return Some(match true {\n",
    },
    Mutation {
        name: "plug: Remove Group removes nothing",
        file: "plug.rs",
        old: "                    cx.group_remove(group);\n",
        new: "",
    },
    Mutation {
        name: "plug: Get Group Membership lists every group whatever was asked",
        file: "plug.rs",
        old: "asked == 0 || wanted.chunks(2)",
        new: "true || wanted.chunks(2)",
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
];
