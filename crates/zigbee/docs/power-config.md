The Power Configuration cluster (0x0001, ZCL8 3.3) for a battery device,
behind the feature `power-config`: battery voltage and percentage remaining,
the battery's settings, voltage thresholds and the alarm state.

The state is one [`Battery`](crate::stack::power_config::Battery) that the application owns and
serves, as it serves [Basic](crate::stack::basic), by handing the cluster to
it. The cluster reads no hardware: the application measures the battery
through its HAL and gives the value to
[`Battery::measured`](crate::stack::power_config::Battery::measured), which works out what the
attributes show and announces the ones that changed (`Cx::changed`, ZCL-02):

```text
fn attributes(.., cluster, .., each) { if cluster == power_config::CLUSTER { power_config::attributes(each) } .. }
fn read(&mut self, cx, at, out)      { if at.cluster == power_config::CLUSTER { self.battery.read(at.id, out); } .. }
fn check(&self, at, value)           { if at.cluster == power_config::CLUSTER { return self.battery.check(at.id, value) } .. }
fn write(&mut self, cx, at, value)   { if at.cluster == power_config::CLUSTER { self.battery.write(cx, at.id, value); /* store record() */ } .. }
fn announces(&self, at)              { self.battery.announces(at) || .. }
// after a transmission, at most once a period:
self.battery.measured(cx, millivolts);
```

An endpoint with this server shall have Basic too (3.3.2.1).

# Measuring

The value should be measured at a consistent moment, the moment of radio
transmission for example, and smoothed by a hysteresis (both should,
3.3.2.2.3). The first is the HAL's: the voltage under load, during or just
after a transmission, not more often than the application's period, so that
measuring wakes the device for nothing of its own. The second is this
module's. It holds one voltage, the one the attributes show, and takes a new
reading only when it is more than [`JITTER_MV`](crate::stack::power_config::JITTER_MV) (20 mV) below
it, or at least [`RISE_MV`](crate::stack::power_config::RISE_MV) (100 mV) above it (a new battery).
A reading that only jitters changes nothing and announces nothing; a battery
that recovers a little at rest does not raise the percentage again.

From the voltage held:

- BatteryVoltage is the voltage in units of 100 mV, rounded down, 0xFE at
  most; 0xFF before the first measurement (3.3.2.2.3.1);
- BatteryPercentageRemaining is linear between
  [`BatteryProfile::empty_mv`](crate::stack::power_config::BatteryProfile::empty_mv) (0) and
  [`full_mv`](crate::stack::power_config::BatteryProfile::full_mv) (0xC8, 100 %) in half percent,
  rounded down and saturated at both ends; 0xFF before the first
  measurement (3.3.2.2.3.2). The discharge curve of a lithium cell is not
  linear; the line is a simplification.

# Thresholds and alarms

BatteryVoltageMinThreshold and BatteryVoltageThreshold1 to 3 are in units of
100 mV, like BatteryVoltage. A threshold of 0 or 0xFF (the non-value) is not
set and generates no alarm (3.3.2.2.4.8). The ones that are set rise
strictly from the minimum to threshold 3 (3.3.2.2.4.8, shall): a write that
breaks the order, an equal value included, is refused with INVALID_VALUE,
and so is a BatteryAlarmMask with a bit beyond 3 (Table 3-24). Thresholds
not set are left out of the order, so they can be written in any order from
their defaults of 0.

Bit 0 of BatteryAlarmState is the minimum threshold, bits 1 to 3 the
thresholds 1 to 3 of battery source 1 (Table 3-26). A bit is set when
BatteryVoltage drops below its threshold and BatteryAlarmMask enables it,
and cleared when the voltage is above the threshold again (equal keeps it,
the hysteresis of one unit), when the threshold is no longer set or when the
mask disables it. A write of the mask or a threshold is looked at at once.
Bits 10 to 30, of sources 2 and 3 and of the mains, stay 0.

A server with BatteryVoltageMinThreshold shall tell of the alarm through the
Alarms cluster, the reporting of BatteryAlarmState, or both (3.3.2.2.4.7);
this one has BatteryAlarmState, which is reportable as 3.3.2.2.4.11 asks.
The Alarms cluster (3.11) is not in the stack.

# Reporting

BatteryPercentageRemaining and BatteryAlarmState are reportable (Table 3-21
and 3-22, P), and so is BatteryVoltage, a manufacturer option (2.5.7.3:
Table 3-21 does not mark it P; coordinators configure it all the same).
[`Battery::announces`](crate::stack::power_config::Battery::announces) says yes to the three, and
[`measured`](crate::stack::power_config::Battery::measured) and [`write`](crate::stack::power_config::Battery::write)
call `Cx::changed` for each whose value changed, and for no other. The
default reports are the application's
([`Application::default_reports`](crate::stack::Application::default_reports));
for a sensor that reports every 12 hours:

```text
static DEFAULTS: [ReportDefault; 2] = [
    ReportDefault::new(Attr { ep: 1, cluster: power_config::CLUSTER, id: power_config::BATTERY_PERCENTAGE_REMAINING, mfr: None }, 3600, 43200, 2),
    ReportDefault::new(Attr { ep: 1, cluster: power_config::CLUSTER, id: power_config::BATTERY_ALARM_STATE, mfr: None }, 0, 0, 0),
];
```

the percentage at most once an hour, at least every 12 hours and on a change
of 1 %, the alarm state on every change only.

# What is left out

The mains attributes (0x0000 to 0x0013), BatteryManufacturer,
BatteryAHrRating, the percentage thresholds (0x003A to 0x003D), battery
sources 2 and 3, and the Alarms cluster. BatterySize, BatteryQuantity and
BatteryRatedVoltage come from the [`BatteryProfile`](crate::stack::power_config::BatteryProfile)
and are read-only, though Table 3-22 has them writable: they describe the
device, not a setting. The mask and the thresholds are writable, and it is
the application's to keep them in its NV
([`Battery::record`](crate::stack::power_config::Battery::record)).
