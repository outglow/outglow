Drives pin `p` as a GPIO output at `high` and gives it the matching analog
pull: the 10 kΩ pull-up while high, none while low. In deep sleep with
retention the TLSR8258's digital pads are not driven, while the analog pull
resistors (analog registers 0x0e..0x15) keep their setting, so a pin set
high here stays weakly high through the sleep: an LED behind it glows
dimmer (about 0.1 mA through 10 kΩ and its 1 kΩ series resistor, against
1 to 2 mA driven) but stays lit without a wake. After a wake from
retention the digital pad is back at its reset state; the caller sets it
again.
