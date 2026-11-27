The reports the device makes from the start, before anyone configures
reporting (default: none). The core asks once, at construction, keeps the
slice, and puts the first three entries in the reporting table as they
are; [`Cx::reset_reporting`] and leaving the network put them back. Each
must name an attribute that [`attributes`](Application::attributes) lists
as reportable, or nothing is reported for it. The lamp lists On/Off,
Level Control and, with Color Control, the colour temperature on its
endpoint 1.

A default report is kept in the table for good: switching it off keeps
its entry, so it never takes the room of a configured one. It is looked at
as any report: after [`Cx::changed`] for an attribute the application
[announces](Application::announces), once a second otherwise. Each entry
is made with [`ReportDefault::new`], which holds its intervals to BDB 6.7.
Its configuration is stored in the
`Tables` record, two octets each for the intervals and the reportable
change, so a default report of an attribute wider than 16 bits keeps only
the low two octets of a reportable change across a restart.
