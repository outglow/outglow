The Outglow bulb on the Zigbee stack: the product's application around the
lamp of `zigbee-light`, with what the bulb has that a lamp does not.

The lamp ([`LightApp`](zigbee_light::LightApp)) is a pure light: endpoint 1
with its light clusters and nothing else. [`ProductApp`] wraps it, or an
application around it such as the motion sensing of `zigbee-sense`
(`ProductApp<Sensing<LightApp>>` in the firmware), and passes everything on
to it but

- the BLE settings: the manufacturer cluster 0xFC5F ([`SETTINGS`]) on
  endpoint 1, with the mode of BLE ([`BleMode`]: on, for a window after
  power-on, or off), the minutes of the window and whether BLE runs now;
  writable with the node's manufacturer code, offered only when the product
  has BLE (`ble` of [`ProductApp::new`]);
- their NV record 18 ([`RECORD`]), as the firmware always wrote it:
  version 1, the mode, the minutes;
- endpoints 2 to 8, one Analog Input, Analog Output or Binary Output
  cluster each (ZCL8 3.14), showing values of the router from
  [`Cx`](zigbee::stack::Cx): relayed frames lost, MAC retries, the share of
  radio time lent to BLE, router neighbours, end-device children, whether
  end devices may join (writable) and the BLE window after power-on
  (writable, 0 for BLE always on);
- the BLE counters of the Diagnostics cluster, manufacturer-specific
  attributes 0x5041 to 0x504C on endpoint 1 ([`BleCounters`]), and the
  events of BLE in the core's log ([`ble_ev`]).

The input clusters of endpoint 1 are given to [`ProductApp::new`] as one
`'static` list: the lamp's ([`LightApp::clusters`](zigbee_light::LightApp::clusters)),
0xFC5F when the product has BLE, and those of the applications around the
lamp ([`endpoint_clusters`] makes it at compile time). [`ProductStackExt`]
adds the product's methods to its stack: the BLE settings for the firmware's
BLE stack, and the counters the firmware hands back.

```text
ProductApp::new(app, manufacturer_code, ble, clusters) -> ProductApp<A>
stack.ble_mode() / ble_window_minutes()                (ProductStackExt)
stack.set_ble_active(on) / set_ble_counters(counters)  (ProductStackExt)
```

The lamp's own methods ([`LightStackExt`](zigbee_light::LightStackExt):
`poll`, `set_light`, the light settings) reach the lamp through
[`Light`](zigbee_light::Light), which `ProductApp` implements. `no_std`, no
allocation. The tests run the bulb as the firmware builds it on the
simulated network of `crates/zigbee-sim`, with the lamp's model of
`crates/zigbee-light/tests/sim.rs`.
