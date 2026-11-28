What the board shows while the node identifies itself (ZCL8 3.5, the
Identify cluster that the core serves on the sensor's endpoint): told on at
every [`Event::Identify`](zigbee::stack::Event::Identify) with a time and
off with 0, the end of the time included. The default shows nothing, which
meets the letter of ZCL8 3.5.2.2.1 (IdentifyTime still counts down) but
not its purpose.

The LILYGO T-Zigbee lights its green LED (PA0, active high through 1 kΩ,
the lab's `reference/boards/lilygo-t-zigbee-v1.2.md`) for the whole time,
steady rather than blinking: a blink would wake the sleeping device every
half second. Between wakes the LED is held by the pad's pull-up only
([`held_output`](crate::sleep::held_output)), and at each wake while
identifying it is driven again.
