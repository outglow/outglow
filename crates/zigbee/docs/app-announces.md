Whether the application calls [`Cx::changed`] for `at` every time its
value changes (default: for no attribute).

A report of an attribute the application announces is made from these
calls and its own deadlines: [`read`](Application::read) is asked for the
value only after `changed` (once the minimum interval of the report has
passed since the last one, at once if it has) and when its maximum interval
is up, and between them the node has no deadline of the report and need not
wake. The value is compared with the last one reported, by the class of its
type (ZCL8 2.5.11.2.2, 2.5.11.2.3): any change of a discrete type, a change
of at least the reportable change either way of an unsigned, a signed (its
sign extended from the length of the type) or a floating point one. A
report due of an announced attribute takes along every other announced
attribute of the same endpoint, cluster and manufacturer code whose own
report would be due within 30 s, in the same Report Attributes frame
(ZCL8 2.5.11.2.5: a maximum interval may be shortened).

An attribute it does not announce may change at any time as far as the core
knows: the core reads it once a second while it has a report configured
and bound, and reports it alone in its frame. The core's own Diagnostics attributes
are always read so.

The lamp announces On/Off, the level and the colour temperature of its
endpoint 1, the attributes it reports by default, from the light state
([`Stack::set_light`](crate::stack::Stack::set_light)) and the commands it
predicts; the other attributes of the lamp (the colour of a moving hue, the
values of its endpoints 2 to 8) change by themselves and stay read once a
second.
