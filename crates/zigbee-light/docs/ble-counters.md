Counters of the Outglow bulb's BLE stack, handed to the lamp by the product
([`Stack::set_ble_counters`](crate::LightStackExt::set_ble_counters)).

They are not the core's: the radio of the bulb is shared with a BLE stack
the Zigbee stack knows nothing of. Each field is a running total since the
device started, unless noted.

| Field | Meaning | Where it shows |
|---|---|---|
| `lends`, `ms` | how often and for how long in total the radio was lent to BLE | the core's application counters ([`DiagCounter`](zigbee::stack::DiagCounter)), Diagnostics 0x5012 and 0x5013 (manufacturer-specific), kept over restarts as the core's counters are |
| `lend_max_us` | the longest the radio was lent at once, in µs (a maximum) | Diagnostics 0x5041 |
| `connections`, `disconnects`, `links_lost` | totals of the BLE link layer | Diagnostics 0x5048 to 0x504A; a change is written to the event log (kinds 15 to 17, [`ble_ev`](zigbee::stack::ble_ev)) |
| `events`, `events_skipped` | connection events run and skipped | Diagnostics 0x504B and 0x504C |

The attributes from 0x5041 on are the lamp's on endpoint 1, added to the
core's Diagnostics cluster (see [`Application`](zigbee::stack::Application),
"Diagnostics"); their identifiers are those Outglow always had, so the
converter of Zigbee2MQTT reads them as before. `ms` also gives the share of
the radio time lent to BLE on the lamp's endpoint 4.
