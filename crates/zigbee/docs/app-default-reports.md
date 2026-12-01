The reports the device makes from the start, before anyone configures
reporting (default: none). The core asks once, at construction, keeps the
slice, and puts its entries in the reporting table as they are;
[`Cx::reset_reporting`], Reset to Factory Defaults and leaving the network
put them back. Each
must name an attribute that [`attributes`](Application::attributes) lists
as reportable, or nothing is reported for it. The lamp lists On/Off,
Level Control and, with Color Control, the colour temperature on its
endpoint 1.

The first three have entries of their own: such a default report is kept
in the table for good (switching it off keeps its entry, so it never takes
the room of a configured one) and its configuration is stored in the
`Tables` record. With the feature `extra-default-reports` a fourth and any further one (up
to [`DEFAULT_REPORTS_MAX`](crate::stack::DEFAULT_REPORTS_MAX)) takes an entry
of the eleven for configured reports, as if a coordinator had configured
it at the start: it is stored with them in the `Reports` record, a
coordinator may change it or switch it off for good (until the defaults
are put back), and it leaves one entry fewer for the coordinator's own
configurations; a stored `Reports` record then replaces them as a whole at
a start. When they are all taken, an extra default is not made. Without the
feature the core has none of this code (the bulb), and a fourth default
stops the construction;
the three entries of their own, and so the layout of the `Tables` record,
stay the same for every application.

A default report is looked at as any report: after [`Cx::changed`] for an attribute the application
[announces](Application::announces), once a second otherwise. Each entry
is made with [`ReportDefault::new`], which holds its intervals to BDB 6.7.
The configuration of the first three is stored in the
`Tables` record, two octets each for the intervals and the reportable
change, so a default report of an attribute wider than 16 bits keeps only
the low two octets of a reportable change across a restart.
