The TLSR8258's SAR ADC, used for one thing: the chip's own supply voltage
(VDD), read the way the vendor wants it, from an ADC pin the firmware drives
high.

## Why a pin and not the VBAT input

The Misc channel's positive input can select VBAT (code 0xf), but the vendor's
handbook says not to measure the supply through it on the 8258: drive a free
ADC-capable pin high as a GPIO output ("the internal circuit ensures that the
voltage of a GPIO output high equals the supply voltage") and sample that pin
in differential mode against ground (Telink B85m BLE Single Connection SDK
Developer Handbook AN-21112300-E2, 5.2.1.1 and 5.2.1.2). This is what the
SDK's `adc_vbat_init(pin)` does (`tl_zigbee_sdk/platform/chip_8258/adc.c`,
`adc_vbat_pin_init`). The inputs are PB0..PB7 (codes 1..8), PC4 (9) and PC5
(10) (`adc.c`, `ADC_GPIO_tab`); `Sense::new` refuses any other pin at compile
time. A pin with nothing attached costs nothing driven high; it is an output
only during the measurement and an input with its input buffer off (no leak
from a floating level) the rest of the time.

## The set-up

Values and order from the SDK's `adc_init` and `adc_vbat_init`
(`platform/chip_8258/adc.c`, register names and fields in `adc.h`; Telink
Zigbee SDK V4.0.2.0, commit 7cf1d6db, Apache-2.0; the same writes appear in
the vendor library's `rng_init`, read in `tlsr8258-radio-spec.md` section 9 of
the lab), with the 96 kHz state lengths of the SDK's `ADC_SAMPLE_RATE_96K`
instead of its default 23 kHz, so that a reading takes a quarter of the time:

| step | register | value | SDK |
|---|---|---|---|
| SAR off, both PGAs off, their gain bias 100 %, normal mode | A[0xfc] | 0xe5 | `adc_power_on_sar_adc(0)`, `pga_*_power_on(0)`, `adc_set_*_gain_bias`, `adc_set_mode` |
| reset of the ADC block | R8[0x61] | 0x20, 0x00 | `adc_reset_adc_module` |
| 24 MHz clock to the SAR | A[0x82] bit 6 | 1 | `adc_enable_clk_24m_to_sar_adc` |
| ADC clock 24 MHz / 6 = 4 MHz | A[0xf4] | 5 | `adc_set_sample_clk(5)` |
| DFIFO2 off (the result is polled) | R8[0xb10] bit 2 | 0 | `dfifo_disable_dfifo2` |
| capture 240, set 10 states of 24 MHz: 96 kHz | A[0xef], A[0xf0], A[0xf1] | 240, 0, 10 | `adc_set_state_length(240, 0, 10)` |
| Misc channel only, max state 2 | A[0xf2] | 0x24 | `adc_set_chn_enable_and_max_state_cnt` |
| VBAT divider off | A[0xf9] bits 3..2 | 0 | `adc_set_vref_vbat_divider` |
| the pin: GPIO, input off, high, output on | 0x58e/0x58b/0x58a, A[0xbd] (PB) or A[0xc0] (PC) | | `adc_vbat_pin_init` |
| positive input the pin, negative ground | A[0xe8] | input << 4 \| 0xf | `adc_set_ain_chn_misc` |
| differential, 14 bits | A[0xec] bits 6, 1..0 | 1, 3 | `adc_set_input_mode`, `adc_set_resolution` |
| reference 1.2 V for every channel | A[0xe7] | 0x2a | `adc_set_ref_voltage` |
| sampling 6 ADC clocks | A[0xee] | 1 | `adc_set_tsample_cycle` |
| trims 0x3d, pre-scaling 1/8 | A[0xfa] | 0xfd | `adc_set_ref_voltage`, `adc_set_ain_pre_scaler` |
| pre-scaling on | A[0xf9] bit 4 | 1 | `adc_set_ain_pre_scaler` |
| SAR on | A[0xfc] | 0xc5 | `adc_power_on_sar_adc(1)` |

The SDK sets the pin's output before writing it high; here the level is
written first, so the pin never drives low on its way.

## The reading

Eight results, each after a wait of 25 us, the SDK's two sampling periods at
96 kHz: the "manual mode" read of `adc_sample_and_get_result_manual_mode`,
A[0xf3] bit 0 set to hold the result, A[0xf7] and A[0xf8] read, the bit
cleared. A result with bit 13 set (negative in differential mode) counts as
0, the rest keeps bits 12..0. As `adc_sample_and_get_result` does, the eight
are sorted and the middle four averaged, and
`mV = code * 8 * 1175 >> 13`: the pre-scaling 8 and 1175 mV, the SDK's default
reference ("closer to most chips than 1200", `adc.c`). The per-chip
calibration (efuse, or the flash bytes the SDK's `drv_calibration` reads) is
not applied: BatteryVoltage counts in 100 mV, and how far an uncalibrated chip
is off has not been measured. A result of 0 is no reading (`None`). Then
A[0xfc] = 0xe5 powers the SAR down and the pin is an input again and low. A
sleep keeps the analog registers through a suspend and loses them in deep
sleep, so every reading sets everything up again.

## Time

About 70 analog register accesses (the set-up, a hold, two reads and a
release per result) and eight waits of 25 us: in the emulator the whole of
`millivolts`, from its entry to its return, takes 0.286 ms at 48 MHz
(`sleepy_sensor` measures it at each reading), once per 30 s sample of the
sensor: about 10 ppm of the time awake for it. How long the SAR needs to settle
after power-up is not stated by any source; the eight readings and the median
of four are the guard until it is measured on a board.
