The supply gate of the sensor's flash: whether the TLSR8258 may write or
erase its flash now ([`Nv::nv_ready`](zigbee::hal::Nv::nv_ready) of the
sensor's HAL, which the stack asks before every write and the HAL before the
compaction of its log).

The chip's supply (VDD, read by [`adc`](crate::adc) as the sensor reads its
battery, see [`TZigbee`](crate::sensor::TZigbee)) is compared with the
vendor's limits: no flash write or erase below 2.0 V, and none again until
the supply is back above 2.2 V (the TLSR8258 handbook, section 5.1; the
Zigbee SDK's `BATTERY_SAFETY_THRESHOLD` of 2200 mV; the lab's power
management reference, "Supply and flash"). The flash itself is specified
from 1.65 V, and the chip runs from 1.8 V, so the gate keeps the margin the
vendor keeps; the drop of a Li-ion cell under the load of the transmitter is
not measured here (the reading is taken with the radio off) and is left to
the board (`PWR-12`).

A reading the ADC cannot make (`None`) leaves the gate as it was, open at
the start: a sensor whose ADC fails writes as a device on mains does rather
than never again. On the T-Zigbee the regulator holds VDD at 3.3 V while
the cell is above it, so the gate closes only for a cell nearly spent.
