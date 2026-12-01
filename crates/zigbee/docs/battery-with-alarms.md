The battery with the application's own BatteryAlarmMask, minimum threshold
and thresholds 1 to 3, for a device that comes with alarms configured. Panics
on a mask with a bit beyond 3 or thresholds out of order, as a write of them
would be refused.
