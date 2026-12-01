The attributes of the cluster, in ascending order: their type, whether they
are writable and whether they are reportable.

| Id | Attribute | Type | Access | Value |
|---|---|---|---|---|
| 0x0020 | BatteryVoltage | uint8 | read, report | [`Battery::voltage`](crate::stack::power_config::Battery::voltage) |
| 0x0021 | BatteryPercentageRemaining | uint8 | read, report | [`Battery::percentage_x2`](crate::stack::power_config::Battery::percentage_x2) |
| 0x0031 | BatterySize | enum8 | read | [`BatteryProfile::size`](crate::stack::power_config::BatteryProfile::size) |
| 0x0033 | BatteryQuantity | uint8 | read | [`BatteryProfile::quantity`](crate::stack::power_config::BatteryProfile::quantity) |
| 0x0034 | BatteryRatedVoltage | uint8 | read | [`BatteryProfile::rated_100mv`](crate::stack::power_config::BatteryProfile::rated_100mv) |
| 0x0035 | BatteryAlarmMask | map8 | read, write | bits 0 to 3, 0 by default |
| 0x0036 | BatteryVoltageMinThreshold | uint8 | read, write | 0 by default |
| 0x0037 to 0x0039 | BatteryVoltageThreshold1 to 3 | uint8 | read, write | 0 by default |
| 0x003E | BatteryAlarmState | map32 | read, report | [`Battery::alarm_state`](crate::stack::power_config::Battery::alarm_state) |
| 0xFFFD | ClusterRevision | uint16 | read | [`REVISION`](crate::stack::power_config::REVISION), 2 (3.3.1.1) |
