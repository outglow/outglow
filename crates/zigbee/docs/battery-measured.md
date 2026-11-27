Takes a measurement of the battery, in mV, through the hysteresis of the
[module](crate::stack::power_config): the first one is taken as it is, a later one only when it is
more than [`JITTER_MV`](crate::stack::power_config::JITTER_MV) below the voltage held or at least
[`RISE_MV`](crate::stack::power_config::RISE_MV) above it. Then the alarm state is worked out again
and `Cx::changed` is called for each of BatteryVoltage,
BatteryPercentageRemaining and BatteryAlarmState whose value changed, so a
measurement that changes nothing asks the core for nothing.
