# The sensor's energy budget (PWR-12)

Measured on the emulator, not on hardware: the sensor image (`cargo xtask build --profile sensor`)
in the scenario `sensor_day` (`cargo sims -- sensor_day`, an hour of each setting) and
`sensor_day_full` (`cargo sims -- --weekly sensor_day_full`, a whole day of each, about a minute).
The times come from the emulator's activity counters (`Machine::activity`, `Radio154::activity`).
The currents come from `currents.toml`, where every figure has its source. `power::budget`
multiplies the two (`Q = Σ t_state × I_state`) as an interval, from the lowest figure a source gives
to the highest. A state with no figure is left out of the sum, named, and marked **no source**
below. The tables are the scenario's output for the whole day, at commit time.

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
| MAC Data Requests | 17 615 | 11 855 | 384 (24 periodic) |
| wakes (all by the 32 k timer) | 24 096 | 18 336 | 6 864 |
| CPU awake | 123.5 s | 78.0 s | 20.4 s |
| receiver on | 44.2 s | 28.1 s | 1.61 s |
| TX mode / air time | 18.2 s / 15.6 s | 8.92 s / 7.42 s | 0.90 s / 0.81 s |
| suspend (the ADC's 20 ms) | 53.4 s | 63.8 s | 52.1 s |
| deep sleep, 32 kB kept, 32 k RC on | 23.95 h | 23.96 h | 23.98 h |
| flash programs / erases | 0 / 0 | 0 / 0 | 0 / 0 |

The 11 855 Data Requests of the 7.5 s setting are 11 520 periodic ones plus 15 for each Check-in.
A report brings no poll of its own. The receiver is on 17 times less with the hourly poll
(`sensor_day` asserts at least ten times). No NV write happens in a day. With a step of 4096 for
the bounds of the frame counters (PWR-08), one write falls about every 12 days in the ticket's
settings. They send 336 secured frames a day: the reports, the Check-ins and an hourly Power
Configuration report. PWR-08 estimated 13 to 14 days from 300 frames. As built, with about 2 930
secured frames a day, one write falls every 1.4 days.

## Charge per day

The interval is the lowest to the highest figure of each source. "CPU beside the radio" is the CPU
time while the receiver or the transmitter is on. It runs from 0, in case the datasheet's
whole-chip RX and TX figures already include the CPU, to the CPU's own 7 mA on top.

As built (poll 5 s, report 30 s):

| state | time per day | share of time | current | charge per day | share of the highest charge |
|---|---:|---:|---|---:|---:|
| Receiving | 44.20 s | 0.0512 % | 5.30 mA | 65.1 µAh | 16.2 % |
| Transmitting, level 0x3f | 18.17 s | 0.0210 % | **no source** | **?** | – |
| CPU running, radio idle | 61.14 s | 0.0708 % | 3.00 mA – 7.00 mA | 50.9 µAh – 118.9 µAh | 29.6 % |
| CPU running beside the radio | 62.36 s | 0.0722 % | 0 – 7.00 mA | 0 – 121.3 µAh | 30.1 % |
| Suspend, 32 k clock running | 53.38 s | 0.0618 % | 30.00 µA – 70.00 µA | 444.8 nAh – 1.0 µAh | 0.3 % |
| Deep sleep, 32 kB kept, 32 k clock running | 23.95 h | 99.80 % | **no source** (at least 1.40 µA [I]) | **?** | – |
| Regulator U4 (TLSR8258), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 11.9 % |
| Regulator U6 (ESP32-C3), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 11.9 % |
| The rest of the board | 24.00 h | 100.00 % | **no source** | **?** | – |

Poll 7.5 s, report 5 min:

| state | time per day | share of time | current | charge per day | share of the highest charge |
|---|---:|---:|---|---:|---:|
| Receiving | 28.08 s | 0.0325 % | 5.30 mA | 41.3 µAh | 14.2 % |
| Transmitting, level 0x3f | 8.92 s | 0.0103 % | **no source** | **?** | – |
| CPU running, radio idle | 40.99 s | 0.0474 % | 3.00 mA – 7.00 mA | 34.2 µAh – 79.7 µAh | 27.5 % |
| CPU running beside the radio | 37.00 s | 0.0428 % | 0 – 7.00 mA | 0 – 71.9 µAh | 24.8 % |
| Suspend, 32 k clock running | 63.79 s | 0.0738 % | 30.00 µA – 70.00 µA | 531.6 nAh – 1.2 µAh | 0.4 % |
| Deep sleep, 32 kB kept, 32 k clock running | 23.96 h | 99.84 % | **no source** (at least 1.40 µA [I]) | **?** | – |
| Regulator U4 (TLSR8258), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 16.5 % |
| Regulator U6 (ESP32-C3), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 16.5 % |
| The rest of the board | 24.00 h | 100.00 % | **no source** | **?** | – |

Poll 1 h, report 5 min:

| state | time per day | share of time | current | charge per day | share of the highest charge |
|---|---:|---:|---|---:|---:|
| Receiving | 1.61 s | 0.0019 % | 5.30 mA | 2.4 µAh | 1.7 % |
| Transmitting, level 0x3f | 896.65 ms | 0.0010 % | **no source** | **?** | – |
| CPU running, radio idle | 17.90 s | 0.0207 % | 3.00 mA – 7.00 mA | 14.9 µAh – 34.8 µAh | 25.0 % |
| CPU running beside the radio | 2.51 s | 0.0029 % | 0 – 7.00 mA | 0 – 4.9 µAh | 3.5 % |
| Suspend, 32 k clock running | 52.05 s | 0.0602 % | 30.00 µA – 70.00 µA | 433.8 nAh – 1.0 µAh | 0.7 % |
| Deep sleep, 32 kB kept, 32 k clock running | 23.98 h | 99.92 % | **no source** (at least 1.40 µA [I]) | **?** | – |
| Regulator U4 (TLSR8258), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 34.5 % |
| Regulator U6 (ESP32-C3), ground current | 24.00 h | 100.00 % | 2.00 µA | 48.0 µAh | 34.5 % |
| The rest of the board | 24.00 h | 100.00 % | **no source** | **?** | – |

Mean current of the sourced states:

| | as built | poll 7.5 s | poll 1 h |
|---|---:|---:|---:|
| chip | 4.85 – 12.76 µA | 3.17 – 8.09 µA | 0.74 – 1.79 µA |
| chip, with the floor [I] | ≥ 6.25 µA | ≥ 4.57 µA | ≥ 2.14 µA |
| two regulators | 4.00 µA | 4.00 µA | 4.00 µA |
| at the battery | 8.85 – 16.76 µA | 7.17 – 12.09 µA | 4.74 – 5.79 µA |
| at the battery, with the floor [I] | ≥ 10.25 µA | ≥ 8.57 µA | ≥ 6.14 µA |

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
| the sourced states alone, highest to lowest figure | 2.49 – 4.71 | 3.45 – 5.81 | 7.20 – 8.79 |
| ceiling by the sourced figures | 4.71 | 5.81 | 8.79 |
| ceiling with the floor [I] | 4.07 | 4.86 | 6.79 |
| the chip alone (a cell on the `VDD` net, no regulators), ceiling | 8.59 | 13.1 | 56.3 |
| shortest life | not bounded | not bounded | not bounded |

For example, 1000 mAh lasts at most 4 710 days as built, at most 8 790 days with the hourly poll.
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
  after a wake. Every one of the 6 864 to 24 096 wakes a day pays it, so the awake times above are
  lower bounds.
- The flash in power-down (0xB9) and its standby current.
- The RC's drift, which moves the wakes but not their number.

## Where to optimise

From the measured times, largest first:

1. **The CPU awake per wake.** It is the largest sourced item in every setting: 3.0 ms per wake
   with the hourly poll, 5.1 ms as built. The cost of the wake itself (the crystal start, the
   early wake) comes on top and is not yet measured.
2. **Wakes that serve nothing reported.** With a report every 5 minutes, the sensor still samples
   every 30 s (2 wakes each: the start and the end of the conversion). That is 240 of its 286
   wakes an hour with the hourly poll. The black box's row every 2 minutes adds 30 more. Sampling
   with the report would cut the wakes about fivefold.
3. **The two regulators.** At 4 µA they are 69 % of the sourced charge with the hourly poll. They
   are a property of the T-Zigbee board, not of the firmware; a product would feed the chip
   directly.
4. **The receiver per poll.** About 2.4 ms of RX for each Data Request with the 7.5 s poll: the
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
same frames and wakes, and it is 41 ms with the fix. The day tables above predate the fix.

## The limits

`sensor_day` holds each setting, per hour, to the measured figures plus about 10 %:

- wakes, CPU awake, receiver on, TX mode and air time;
- the chip's sourced mean current, both ends.

It also holds:

- the frame counts: reports and Check-ins exact to ±1, polls between the periodic count and the
  periodic count plus 16 per Check-in;
- no flash write or erase;
- the list of states without a source.

`sensor_day_full` checks the same over a day.
