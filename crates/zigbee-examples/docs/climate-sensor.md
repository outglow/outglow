A battery temperature and humidity sensor on one endpoint (HA Temperature
Sensor 0x0302): Basic with PowerSource battery (ZCL8 3.2.2.2.8, 0x03),
Identify (served by the core), Power Configuration for two AA cells with the
BatteryVoltageMinThreshold alarm at [`LOW_100MV`] (ZCL8 3.3), Poll Control
(ZCL8 3.16), Temperature Measurement (4.4) and Relative Humidity (4.7), and
the client of OTA Upgrade (ZCL8 11): the feature `thermometer` builds the
stack with `ota-client`, and a sleeping end device downloads with
`OtaPolicy::SLEEPY`, each Image Block Request with the MinimumBlockPeriod
the server last gave in a WAIT_FOR_DATA. Its images are of
[`IMAGE_TYPE`].

Its only deadline of its own is the next measurement, every [`MEASURE_MS`]:
the board (a test) is woken at [`measure_at`](ClimateSensor::measure_at) and
hands the readings to [`measured`](ClimateSensor::measured) through
`Stack::with_app`; a measurement the board skips is dropped at the next step.
A reading is told to the reporting only when it changes the attribute; the
reports by default are those of [`DEFAULT_REPORTS`] (BDB 3.0.1 6.7): the two
measurements, BatteryAlarmState on any change and BatteryPercentageRemaining
([`PERCENTAGE_REPORT`]: hourly at most, twice a day at least, on a change of
1 %). The core keeps the first three in entries of their own; the fourth takes
one of the entries for configured reports from the start, so a
coordinator sees it configured and may change it. The
battery and the Poll Control intervals are kept in NV, so a change of the
cells (a power cycle) keeps them along with the network the core keeps.
