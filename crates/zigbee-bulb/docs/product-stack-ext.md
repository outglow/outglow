The methods of the product on its stack, beside the lamp's
([`LightStackExt`](zigbee_light::LightStackExt)):

- `ble_mode`, `ble_window_minutes`: what the BLE settings say, for the
  firmware that starts and stops its BLE stack;
- `set_ble_active`: whether BLE runs now (the Binary Input of endpoint 10);
- `set_ble_counters`, `ble_counters`: the counters of the BLE stack, see
  [`BleCounters`].
