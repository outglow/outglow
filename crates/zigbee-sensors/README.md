Measurement and sensing clusters for an application on the Zigbee stack
(ZCL8 chapter 4). The stack (`zigbee`) knows nothing of them: each cluster is
a small value the application keeps and delegates to by hand, from its own
[`Application`](zigbee::stack::Application) methods, as the stack's own
blocks (`power_config::Battery`, `poll_control::PollControl`) are used.

| Feature | Block | Cluster | Revision |
|---|---|---|---|
| `temperature` | `Temperature` | Temperature Measurement 0x0402 (4.4) | 3 |
| `humidity` | `Humidity` | Relative Humidity 0x0405 (4.7), or Leaf Wetness 0x0407 and Soil Moisture 0x0408 with the same attributes | 2 |
| `illuminance` | `Illuminance` | Illuminance Measurement 0x0400 (4.2) | 2 |
| `occupancy` | `Occupancy` | Occupancy Sensing 0x0406 (4.8) | 2 |
| `ias-zone` | `IasZone` | IAS Zone 0x0500 (8.2), not a default | 2 |

Every block has the same shape:

- `new(ep, …)` with the range of the sensor, checked at compile time when
  the block is a constant, and `with_…` for the optional attributes;
- `attributes(each)` for [`Application::attributes`](zigbee::stack::Application::attributes):
  exactly the attributes the block serves, the optional ones only when they
  were given, and ClusterRevision;
- `read(id, out)` for [`Application::read`](zigbee::stack::Application::read),
  with the status of the read;
- `set(cx, …)`: a new reading. It is held to the range of the sensor
  (MinMeasuredValue to MaxMeasuredValue, or the range of the type where they
  are unknown), stored, and announced to the core by
  [`Cx::changed`](zigbee::stack::Cx::changed) when the value changed;
- `announces(at)` for [`Application::announces`](zigbee::stack::Application::announces):
  the reportable attribute of the block;
- `report_default(ep)`, a constant
  [`ReportDefault`](zigbee::stack::ReportDefault) of the reportable
  attribute for [`Application::default_reports`](zigbee::stack::Application::default_reports)
  (BDB 3.0.1 6.7): temperature 10 s / 3600 s / 0.20 °C, humidity 10 s /
  3600 s / 1 %, illuminance 10 s / 3600 s / 1000, occupancy 0 s / 3600 s.

None of the four clusters has commands (4.2.2.3, 4.4.2.3, 4.7.2.2, 4.8.2.3).

`Illuminance::set_lux` turns lux into the MeasuredValue 10000·log10(lx) + 1
without floating point: the binary logarithm from the highest bit and a
table of 65 points of log10 between 1 and 2 with linear interpolation, within
one unit of the formula.

`Occupancy` takes the kind of its sensor as one value of `occupancy::Kind`,
from which both OccupancySensorType and OccupancySensorTypeBitmap come (one
table, Table 4-24). With `with_delay` it serves the writable
OccupiedToUnoccupiedDelay of its first sensor (PIR, 0x0010, or ultrasonic,
0x0020) and holds the occupied state for that many seconds after the
reading went to unoccupied; the application passes its `tick` and
`next_deadline` on, and the end of the delay is the only deadline the block
asks for.

`IasZone` (feature `ias-zone`) is a block of another kind: a server with
commands, an enrollment and a record in NV. Besides `new`, `attributes` and
`read` it takes `check`, `write`, `command`, `event`, `tick`,
`next_deadline`, `restore`, `reset` and `accepts` from the application's
methods of those names, and `set_status(cx, bits)` and `trip(cx)` from the
sensor; see the module. Its tests need the feature `sleepy` as well
(`cargo test -p zigbee-sensors --all-features`).
