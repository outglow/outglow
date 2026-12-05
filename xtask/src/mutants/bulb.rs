use super::Mutation;

pub const MUTATIONS: &[Mutation] = &[
    Mutation {
        name: "objects: a BLE window out of range taken",
        file: "objects.rs",
        old: "            f >= min && f <= max && f == (f as u16) as f32\n",
        new: "            f >= min\n",
    },
    Mutation {
        name: "settings: the BLE setting not stored",
        file: "nv.rs",
        old: "        cx.nv_store_uncounted(RECORD, b.slice());\n",
        new: "",
    },
    Mutation {
        name: "settings: the states of the mode taken from 0, not 1",
        file: "objects.rs",
        old: "BleMode::from_u8((super::le(value) as u8).wrapping_sub(1))",
        new: "BleMode::from_u8(super::le(value) as u8)",
    },
    Mutation {
        name: "settings: the record not read at the start",
        file: "lib.rs",
        old: "        self.load_settings(cx);\n        self.app.restore(cx, joined);\n",
        new: "        self.app.restore(cx, joined);\n",
    },
    Mutation {
        name: "settings: the BLE objects served without BLE",
        file: "objects.rs",
        old: "    OBJECTS.iter().filter(move |o| ble || !o.ble)\n",
        new: "    OBJECTS.iter().filter(move |_| ble || true)\n",
    },
    Mutation {
        name: "settings: a reset to factory defaults keeps the BLE mode",
        file: "lib.rs",
        old: "        if self.ble {\n            self.forget();\n            self.store_settings(cx);\n        }\n",
        new: "        if self.ble {\n            self.store_settings(cx);\n        }\n",
    },
    Mutation {
        name: "settings: a factory reset of the node keeps the BLE mode in RAM",
        file: "lib.rs",
        old: "        self.app.factory_reset(cx);\n        self.forget();\n",
        new: "        self.app.factory_reset(cx);\n",
    },
    Mutation {
        name: "settings: a mode past the last state taken",
        file: "objects.rs",
        old: "        MULTISTATE_VALUE => (1..=o.texts.len() as u32).contains(&super::le(value)),\n",
        new: "        MULTISTATE_VALUE => (1..=4).contains(&super::le(value)),\n",
    },
    Mutation {
        name: "settings: whether BLE runs reads as the mode",
        file: "objects.rs",
        old: "            Value::BleRunning => return self.ble_active as u32,\n",
        new: "            Value::BleRunning => return self.ble_mode.to_u8() as u32,\n",
    },
    Mutation {
        name: "diagnostics: the BLE counters listed for any manufacturer code",
        file: "lib.rs",
        old: "            if (ep, mfr) == (ENDPOINT, Some(self.manufacturer_code)) {\n",
        new: "            if ep == ENDPOINT {\n",
    },
    Mutation {
        name: "diagnostics: a BLE disconnection not logged",
        file: "ble_diag.rs",
        old: "            cx.event(ble_ev::DISCONNECT, c.disconnects as u16, 0);\n",
        new: "",
    },
    Mutation {
        name: "sensing: the product does not pass the frames before the MAC on",
        file: "lib.rs",
        old: "        self.app.raw_frame(cx, mpdu, rssi)\n",
        new: "        false\n",
    },
];
