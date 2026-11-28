use super::Mutation;

pub const MUTATIONS: &[Mutation] = &[
    Mutation {
        name: "objects: a BLE window out of range taken",
        file: "objects.rs",
        old: "    f >= o.min && f <= o.max && f == (f as u16) as f32\n",
        new: "    f >= o.min\n",
    },
    Mutation {
        name: "settings: the BLE setting not stored",
        file: "nv.rs",
        old: "        cx.nv_store_uncounted(RECORD, b.slice());\n",
        new: "",
    },
    Mutation {
        name: "settings: endpoint 8 sets the window but not the mode",
        file: "objects.rs",
        old: "            self.ble_mode = BleMode::Window;\n            self.ble_window = minutes;\n",
        new: "            self.ble_window = minutes;\n",
    },
    Mutation {
        name: "settings: the record not read at the start",
        file: "lib.rs",
        old: "        self.load_settings(cx);\n        self.app.restore(cx, joined);\n",
        new: "        self.app.restore(cx, joined);\n",
    },
    Mutation {
        name: "settings: the cluster served without BLE",
        file: "lib.rs",
        old: "(cluster == SETTINGS && self.ble && ep == ENDPOINT && code == self.manufacturer_code)",
        new: "(cluster == SETTINGS && ep == ENDPOINT && code == self.manufacturer_code)",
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
        name: "settings: a window of 0 minutes taken",
        file: "lib.rs",
        old: "            _ => (1..=BLE_WINDOW_MAX_MIN).contains(&v),\n",
        new: "            _ => v <= BLE_WINDOW_MAX_MIN,\n",
    },
    Mutation {
        name: "settings: whether BLE runs reads as the mode",
        file: "lib.rs",
        old: "            _ => out.u8(self.ble_active as u8),\n",
        new: "            _ => out.u8(self.ble_mode.to_u8()),\n",
    },
    Mutation {
        name: "endpoint 1: the lamp's own list instead of the product's",
        file: "lib.rs",
        old: "            None => self.app.endpoint(0).map(|e| Endpoint { in_clusters: self.clusters, ..e }),\n",
        new: "            None => self.app.endpoint(0),\n",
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
