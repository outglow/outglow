The Outglow bulb on the Zigbee stack: the product's application around the
lamp of `zigbee-light`, with what the bulb has that a lamp does not.

The lamp ([`LightApp`](zigbee_light::LightApp)) is a pure light: endpoint 1
with its light clusters and nothing else. [`ProductApp`] wraps it, or an
application around it such as the motion sensing of `zigbee-sense`
(`ProductApp<Sensing<LightApp>>` in the firmware), and passes everything on
to it but

- endpoints 2 to 10, one standard object each (ZCL8 3.14: Analog Input,
  Analog Value, Binary Input, Binary Value or Multistate Value), showing
  values of the router from [`Cx`](zigbee::stack::Cx) (relayed frames lost,
  MAC retries, the share of radio time lent to BLE, router neighbours,
  end-device children) and the settings: whether end devices may join, and
  the BLE settings, the window after power-on in minutes, the mode of BLE
  ([`BleMode`]: always on, for the window after power-on, or off) and
  whether BLE runs now; the BLE objects only when the product has BLE
  (`ble` of [`ProductApp::new`]); see `docs/objects.md`;
- the NV record 18 of the BLE settings ([`RECORD`]), as the firmware always
  wrote it: version 1, the mode, the minutes;
- the BLE counters of the Diagnostics cluster, manufacturer-specific
  attributes 0x5041 to 0x504C on endpoint 1 ([`BleCounters`]), and the
  events of BLE in the core's log ([`ble_ev`]).

Endpoint 1 is the lamp's, or that of the application around it, as it is:
the product adds no cluster to it. [`ProductStackExt`] adds the product's methods to its stack: the BLE settings for the firmware's
BLE stack, and the counters the firmware hands back.

```text
ProductApp::new(app, manufacturer_code, ble) -> ProductApp<A>
stack.ble_mode() / ble_window_minutes()                (ProductStackExt)
stack.set_ble_active(on) / set_ble_counters(counters)  (ProductStackExt)
```

The lamp's own methods ([`LightStackExt`](zigbee_light::LightStackExt):
`poll`, `set_light`, the light settings) reach the lamp through
[`Light`](zigbee_light::Light), which `ProductApp` implements. `no_std`, no
allocation. The tests run the bulb as the firmware builds it on the
simulated network of `crates/zigbee-sim`, with the lamp's model of
`crates/zigbee-light/tests/sim.rs`.
