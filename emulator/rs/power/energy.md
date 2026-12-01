# The sensor's energy budget (PWR-12)

Measured on the emulator, not on hardware: the sensor image (`cargo xtask build --profile sensor`)
in the scenario `sensor_day` (`cargo sims -- sensor_day`, an hour of each setting) and
`sensor_day_full` (`cargo sims -- --weekly sensor_day_full`, a whole day of each, about a minute).
The times come from the emulator's activity counters (`Machine::activity`, `Radio154::activity`).
The currents come from `currents.toml`, where every figure has its source. `power::budget`
multiplies the two (`Q = Σ t_state × I_state`) as an interval, from the lowest figure a source gives
to the highest. A state with no figure is left out of the sum, named, and marked **no source**
below. The tables are the scenario's output for the whole day (`sensor_day_full`), measured on
2026-11-28 at d3669af, after the fix of the receiver during the early wake (ef01e02, below).

Each setting starts after the join and the three minutes of fast polling. The coordinator binds
Temperature Measurement, Power Configuration and Poll Control. In the two settings of the ticket it
also configures the report (Configure Reporting, 300 s to 300 s, change 1) and the long poll (Set
Long Poll Interval). Check-in stays hourly, as by default, and the coordinator does not answer it,
so after each Check-in the sensor polls every 0.5 s for 7.68 s.

## Times per day

| | as built: poll 5 s, report 30 s | poll 7.5 s, report 5 min | poll 1 h, report 5 min |
|---|---:|---:|---:|
| reports (Temperature) | 2 880 | 288 | 288 |
| Check-ins | 24 | 24 | 24 |
| MAC Data Requests | 17 612 | 11 855 | 384 (24 periodic) |
| wakes (all by the 32 k timer) | 23 391 | 17 611 | 6 142 |
| CPU awake | 119.7 s | 76.2 s | 17.4 s |
| receiver on | 35.2 s | 22.6 s | 0.93 s |
| TX mode / air time | 18.2 s / 15.6 s | 8.93 s / 7.42 s | 0.90 s / 0.81 s |
| suspend (the ADC's 20 ms) | 54.5 s | 63.1 s | 52.7 s |
| deep sleep, 32 kB kept, 32 k RC on | 23.95 h | 23.96 h | 23.98 h |
| flash programs / erases | 0 / 0 | 0 / 0 | 0 / 0 |

The 11 855 Data Requests of the 7.5 s setting are 11 520 periodic ones plus 15 for each Check-in.
A report brings no poll of its own. The receiver is on 24 times less with the hourly poll
(`sensor_day` asserts at least ten times). No NV write happens in a day. With a step of 4096 for
the bounds of the frame counters (PWR-08), one write falls about every 13 days in the ticket's
settings. They send 314 secured frames a day: the reports, the Check-ins and a Power Configuration
report every 12 hours (the default maximum interval of BatteryPercentageRemaining). PWR-08
estimated 13 to 14 days from 300 frames. As built, with about 2 910 secured frames a day, one write
falls every 1.4 days.

## Charge per day

The interval is the lowest to the highest figure of each source. "CPU beside the radio" is the CPU
time while the receiver or the transmitter is on. It runs from 0, in case the datasheet's
whole-chip RX and TX figures already include the CPU, to the CPU's own 7 mA on top.

As built (poll 5 s, report 30 s):

| state | time per day | share of time | current | charge per day | share of the highest charge |
|---|---:|---:|---|---:|---:|
| Receiving | 35.21 s | 0.0408 % | 5.30 mA | 51.8 µAh | 13.6 % |
| Transmitting, level 0x3f | 18.16 s | 0.0210 % | **no source** | **?** | – |
| CPU running, radio idle | 66.32 s | 0.0768 % | 3.00 mA – 7.00 mA | 55.3 µAh – 129.0 µAh | 33.8 % |
| CPU running beside the radio | 53.38 s | 0.0618 % | 0 – 7.00 mA | 0 – 103.8 µAh | 27.2 % |
| Suspend, 32 k clock running | 54.54 s | 0.0631 % | 30.00 µA – 70.00 µA | 454.5 nAh – 1.1 µAh | 0.3 % |
| Deep sleep, 32 kB kept, 32 k clock running | 23.95 h | 99.80 % | **no source** (at least 1.40 µA [I]) | **?** | – |
| Regulator U4 (TLSR8258), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 12.6 % |
| Regulator U6 (ESP32-C3), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 12.6 % |
| The rest of the board | 24.00 h | 100.00 % | **no source** | **?** | – |

Poll 7.5 s, report 5 min:

| state | time per day | share of time | current | charge per day | share of the highest charge |
|---|---:|---:|---|---:|---:|
| Receiving | 22.62 s | 0.0262 % | 5.30 mA | 33.3 µAh | 11.9 % |
| Transmitting, level 0x3f | 8.93 s | 0.0103 % | **no source** | **?** | – |
| CPU running, radio idle | 44.68 s | 0.0517 % | 3.00 mA – 7.00 mA | 37.2 µAh – 86.9 µAh | 31.2 % |
| CPU running beside the radio | 31.55 s | 0.0365 % | 0 – 7.00 mA | 0 – 61.3 µAh | 22.0 % |
| Suspend, 32 k clock running | 63.10 s | 0.0730 % | 30.00 µA – 70.00 µA | 525.8 nAh – 1.2 µAh | 0.4 % |
| Deep sleep, 32 kB kept, 32 k clock running | 23.96 h | 99.84 % | **no source** (at least 1.40 µA [I]) | **?** | – |
| Regulator U4 (TLSR8258), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 17.2 % |
| Regulator U6 (ESP32-C3), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 17.2 % |
| The rest of the board | 24.00 h | 100.00 % | **no source** | **?** | – |

Poll 1 h, report 5 min:

| state | time per day | share of time | current | charge per day | share of the highest charge |
|---|---:|---:|---|---:|---:|
| Receiving | 925.35 ms | 0.0011 % | 5.30 mA | 1.4 µAh | 1.0 % |
| Transmitting, level 0x3f | 896.91 ms | 0.0010 % | **no source** | **?** | – |
| CPU running, radio idle | 15.55 s | 0.0180 % | 3.00 mA – 7.00 mA | 13.0 µAh – 30.2 µAh | 22.9 % |
| CPU running beside the radio | 1.82 s | 0.0021 % | 0 – 7.00 mA | 0 – 3.5 µAh | 2.7 % |
| Suspend, 32 k clock running | 52.73 s | 0.0610 % | 30.00 µA – 70.00 µA | 439.5 nAh – 1.0 µAh | 0.8 % |
| Deep sleep, 32 kB kept, 32 k clock running | 23.98 h | 99.92 % | **no source** (at least 1.40 µA [I]) | **?** | – |
| Regulator U4 (TLSR8258), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 36.3 % |
| Regulator U6 (ESP32-C3), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 36.3 % |
| The rest of the board | 24.00 h | 100.00 % | **no source** | **?** | – |

Mean current of the sourced states:

| | as built | poll 7.5 s | poll 1 h |
|---|---:|---:|---:|
| chip | 4.48 – 11.90 µA | 2.96 – 7.61 µA | 0.62 – 1.51 µA |
| chip, with the floor [I] | ≥ 5.88 µA | ≥ 4.36 µA | ≥ 2.01 µA |
| two regulators | 4.00 µA | 4.00 µA | 4.00 µA |
| at the battery | 8.48 – 15.90 µA | 6.96 – 11.61 µA | 4.62 – 5.51 µA |
| at the battery, with the floor [I] | ≥ 9.88 µA | ≥ 8.36 µA | ≥ 6.01 µA |

The floor [I] is an inference, not a source. It assumes that deep sleep with the 32 k RC running
draws at least what the datasheet gives for the same sleep with pad wake only (1.4 µA typ, 32 kB
kept, DS Table 15-3), because a running oscillator adds current and removes none. Nothing in
`currents.toml` carries it. It only raises the low end.

## Battery life

The capacity of the target battery is not known. The board takes "a 4.2 V lithium battery"
(vendor, board reference 2.2) with no capacity named. The life is therefore given per mAh of
usable capacity: multiply by the capacity. Each unknown state can only add current, so the sourced
figures bound the life from above. They give no lower bound.

| days per mAh of usable capacity | as built | poll 7.5 s | poll 1 h |
|---|---:|---:|---:|
| the sourced states alone, highest to lowest figure | 2.62 – 4.91 | 3.59 – 5.99 | 7.57 – 9.03 |
| ceiling by the sourced figures | 4.91 | 5.99 | 9.03 |
| ceiling with the floor [I] | 4.22 | 4.99 | 6.93 |
| the chip alone (a cell on the `VDD` net, no regulators), ceiling | 9.30 | 14.1 | 67.7 |
| shortest life | not bounded | not bounded | not bounded |

For example, 1000 mAh lasts at most 4 910 days as built, at most 9 030 days with the hourly poll.
These ceilings include neither the ESP32-C3 nor the TX current, so the real life will be shorter.

How much each unknown would add to the mean current, from the measured times (current × share of
time):

| unknown | as built | poll 7.5 s | poll 1 h |
|---|---:|---:|---:|
| TX at level 0x3f (+10.46 dBm), per mA | 0.210 µA | 0.103 µA | 0.0104 µA |
| deep sleep, 32 kB, 32 k RC on, per µA | 0.998 µA | 0.998 µA | 0.999 µA |
| the rest of the board, per µA | 1 µA | 1 µA | 1 µA |

## Unknowns

Left empty in `currents.toml`, with no source found:

- TX current at +10.46 dBm (level 0x3f, the default): the datasheet gives 4.8 mA at 0 dBm only.
- Every sleep with the 32 k RC running, which is how a sleepy end device sleeps (99.8 % of its
  day). The datasheet gives pad wake only. The handbook's "between 2 and 3 uA" for retention names
  no size or condition.
- The board beside the chip: the ESP32-C3 and its flash, which must stay powered to hold the
  TLSR's regulator enabled; the AP5054's leakage; any pull-up or UART line that leaks. Only the two
  RT9080 ground currents have a figure (2 µA typ at no load, Richtek product page).
- The LEDs' forward drop. The scenario does not count pin drive, and the sensor drives no LED in
  its steady state.
- The CPU stalled (no time was spent in it here).
- The CPU's active current per clock: the handbook's "about 3 to 7 mA" is the whole interval used.
- The battery's capacity, its cut-off voltage and its self-discharge.

Not in the emulator's times at all:

- The time a wake takes before the first instruction (analog delays 0x1f and 0x20, the 24 MHz
  crystal start; the library wakes 1.1 to 1.24 ms early, PM reference 6) and the radio's settle
  after a wake. Every one of the 6 142 to 23 391 wakes a day pays it, so the awake times above are
  lower bounds.
- The flash in power-down (0xB9) and its standby current.
- The RC's drift, which moves the wakes but not their number.

## Where to optimise

From the measured times, largest first:

1. **The CPU awake per wake.** It is the largest sourced item in every setting: 2.8 ms per wake
   with the hourly poll, 5.1 ms as built. The cost of the wake itself (the crystal start, the
   early wake) comes on top and is not yet measured.
2. **Wakes that serve nothing reported.** With a report every 5 minutes, the sensor still samples
   every 30 s (2 wakes each: the start and the end of the conversion). That is 240 of its 256
   wakes an hour with the hourly poll. (The black box's row every 2 minutes added 30 more until the
   box went behind the feature `blackbox`, which the sensor's profile does not name, CFG-10.)
   Sampling with the report would cut the wakes about fivefold.
3. **The two regulators.** At 4 µA they are 73 % of the sourced charge with the hourly poll. They
   are a property of the T-Zigbee board, not of the firmware; a product would feed the chip
   directly.
4. **The receiver per poll.** About 1.9 ms of RX for each Data Request with the 7.5 s poll: the
   CSMA backoff and CCA with the receiver on, and the wait for the ACK.
5. **The Check-in's wait.** An unanswered Check-in costs 15 fast polls (7.68 s at 0.5 s). With the
   hourly poll these are 15 of the 16 polls an hour.

The receiver during the early wake. A wake from deep sleep comes `RETENTION.early_us` (1.1 ms)
before its deadline, less the part of a millisecond at which the sleep began, and the sensor waits
the rest in `Tc32Hal::wait_until`. `radio::init` now leaves the receiver as the stack left it
before the sleep: off, since the stack sleeps deep only with the receiver off. Until then it
switched the receiver on and `Stack::woke` switched it off, so each timed wake cost between 0 and
about 0.75 ms of RX, by a phase that any change of the code's timing moves. With the hourly poll
that was 52 ms of RX an hour at PWR-12, 102 ms after the merge of SEC-10/11 (8aaf171), with the
same frames and wakes, and it is 41 ms with the fix. The tables above are measured with the fix.
Those of PWR-12 (96a5208) had a day's RX at 44.2 s as built, 28.1 s with the 7.5 s poll and 1.61 s
with the hourly poll, now 35.2 s, 22.6 s and 0.93 s. Their wakes and CPU awake were also higher by
the black box's row (CFG-10, above), and their Power Configuration reports hourly.

## The limits

`sensor_day` holds each setting, per hour, to the measured figures plus about 10 %:

- wakes, CPU awake, receiver on, TX mode and air time;
- the chip's sourced mean current, both ends.

Re-derived on 2026-11-28 at d3669af from the larger of the hour's and the day's figure per hour:

| per hour | as built | poll 7.5 s | poll 1 h |
|---|---:|---:|---:|
| wakes, measured / limit | 975 / 1 000 (was 1 030) | 734 / 760 (was 790) | 256 / 270 (was 300) |
| receiver on, measured / limit | 1 467 / 1 620 ms (was 2 050) | 942 / 1 040 ms (was 1 270) | 41.0 / 46 ms (was 75) |

The wakes keep the margin PWR-12 gave them (2.5 to 5 %, the count moves by a wake or two only);
they fell by the black box's 30 wakes an hour. The receiver no longer depends on the phase of the
early wake. TX mode and air time did not change, nor did their limits. The CPU awake (now 4 987,
3 176 and 727 ms an hour) and the chip's mean current keep the limits of PWR-12, which leave 14 %,
13 % and 29 % over the CPU's time: the CPU still spins through the rest of each early wake in
`Tc32Hal::wait_until`, 0.1 to 1.1 ms by the same phase that moved the receiver by about 0.72 ms on
each of the 120 sample wakes an hour (8aaf171), about 90 ms an hour, more than 10 % of the hourly
poll's 727 ms. The receiver ten times less with the hourly poll is the ticket's bound, not a
measurement (24 times measured).

It also holds:

- the frame counts: reports and Check-ins exact to ±1, polls between the periodic count and the
  periodic count plus 16 per Check-in;
- no flash write or erase;
- the list of states without a source.

`sensor_day_full` checks the same over a day.
