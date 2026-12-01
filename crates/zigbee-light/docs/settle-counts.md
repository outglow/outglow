Brings the On Time and Off Wait Time of On/Off (ZCL8 3.8.2.2.2, 3.8.2.2.3)
up to `now`: each counts down in tenths of a second while the light is on
(On Time) or off (Off Wait Time), and the lamp settles them before it
handles a write or a command, so that a count that ran in one state is not
taken from the other's after the light changed.

Settling more often changes nothing: the counts at a later moment are the
same. A product that serves attributes of its own beside the lamp's and
hands the lamp every other write calls it before its own writes, as the
lamp does before each of its own (`zigbee_bulb::ProductApp`).
