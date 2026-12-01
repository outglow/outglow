The battery of the LILYGO T-Zigbee, as the sensor image can see it: the
TLSR8258's own supply (VDD), read by the ADC from PB6 driven high
([`adc`](crate::adc), the vendor's way of measuring the supply).

## What the board allows

There is no divider from BAT+ to any pin of the TLSR8258: the chip is fed by
its own RT9080-33 regulator (U4) from BAT+, a single Li-ion cell ("a 4.2V
lithium battery", the vendor) charged by the AP5054 (the lab's
`reference/boards/lilygo-t-zigbee-v1.2.md`, sections 1 and 2, from the V1.0
schematic). PB6 (pin 16) is bonded but connected to nothing on the board and
reaches no header, so driving it high loads nothing and no one can wire
something to it; it is one of the ADC's inputs (code 7).

So VDD is the regulator's 3.3 V while the cell is above 3.3 V plus the
regulator's dropout (0.31 V at 600 mA, far less at the sensor's currents), and
follows the cell only below that, until the chip stops at about 1.8 V (power
down at 1.55 V, datasheet Table 2-5). BatteryVoltage (ZCL 8 3.3.2.2.3.1, "the
current actual (measured) battery voltage") is therefore the battery's voltage
only once the cell is that low; above it the attribute says 3.3 V, which
means "at least 3.3 V". No divider is assumed or invented; a battery reading
over the whole range needs one added from BAT+ to a free ADC pin (PB4, PB5 or
PC4 on the headers) and a board entry that reads it.

## The profile

[`LI_ION_BEHIND_LDO`](crate::sensor::LI_ION_BEHIND_LDO): BatterySize other
(ZCL 3.3.2.2.4.2 has no Li-ion size), one cell, BatteryRatedVoltage 3.7 V
(the cell's nominal voltage, which VDD never reaches), and the percentage
from 3.0 V (0 %, where a Li-ion cell under load is spent) to 3.3 V (100 %,
the regulator's output). BatteryPercentageRemaining is thus 100 % for most of
the cell's charge and falls over its last part only, the part in which the
chip sees the cell; that is what the board can tell, not the cell's state of
charge.

A product fed straight from its cells, two AA without a regulator, reads the
cells with the same driver: its board's [`BatteryVoltage`](crate::sensor::BatteryVoltage)
gives its own ADC pin and [`TWO_AA`](crate::sensor::TWO_AA) (2.0 to 3.0 V),
the profile the stand-in of the first sensor image had. The sensor image
refuses to build for any board other than `LILYGO_T_ZigBee-1.00`, since only
its battery is known.

## When

At the end of each conversion of the temperature, every 30 s, before the
report of that sample is sent, and at the start (restore) and on a reset to
defaults: a consistent moment as ZCL 3.3.2.2.3 asks ("e.g., the moment of
radio transmission"): the chip just woke, the radio is off. Measuring during
a transmission would need a hook in the stack for little: the regulator holds
VDD at 3.3 V whatever the load while the cell is above dropout. The stack's
hysteresis (`Battery::measured`: 20 mV of jitter ignored, a rise taken from
100 mV) smooths the readings. One reading keeps the chip awake 0.29 ms
in the emulator (the `sleepy_sensor` scenario measures it), against the 30 s
between samples.

## The power descriptor

Power_Desc_req is answered from the same battery
([`Application::power_descriptor`](zigbee::stack::Application::power_descriptor),
Zigbee R22 2.3.2.4): the only source and the current one is the board's
[`BatteryVoltage::SOURCE`](crate::sensor::BatteryVoltage::SOURCE), a
rechargeable battery for the T-Zigbee's Li-ion cell (disposable by default,
as for two AA), at the level of the last BatteryPercentageRemaining reduced
to R22's four steps, and the receiver synchronized with the node
descriptor's receiver-on-when-idle bit, which is clear for the sleepy
sensor.
