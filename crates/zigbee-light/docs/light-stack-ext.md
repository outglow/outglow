The methods of the lamp on a stack whose application is a [`Light`]. The
stack has no method of its own for a light; these reach the lamp through
[`Stack::app_mut`](zigbee::Stack::app_mut) and, where the lamp needs the
stack, [`Stack::with_cx`](zigbee::Stack::with_cx).

- `poll`: one [`Stack::step`](zigbee::Stack::step), then the oldest command
  the lamp queued for the hardware, or `None`. Call it until it returns
  `None`: the lamp stops the stack taking frames from the HAL while its queue
  of commands is filling.
- `set_light`: what the hardware really shows, after construction and after
  every change of it, whatever caused the change. The lamp predicts the
  result of each command it queues; this replaces the prediction. The first
  report of the true state also takes the values of the configured reports
  as reported ([`Stack::reports_take_values`](zigbee::Stack::reports_take_values)).
- `light_settings`, `set_level_options`, `set_color_options`: the lamp's
  start-up and option attributes, for the product's own settings channel.
- `ble_mode`, `ble_window_minutes`, `set_ble_active`, `set_ble_counters`,
  `ble_counters`: the BLE settings and counters of the Outglow product, which
  live with the lamp for now.
