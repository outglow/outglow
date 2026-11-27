The firmware log: what the stack and the firmware do, as compact binary
events for the website's emulator, in the manner of `dmesg`.

The firmware writes no text. An event is a [`Trace`](crate::hal::Trace): its
`kind` is the event's identifier and `detail`, `seq`, `src`, `peer` and `aux`
hold up to five small arguments. [`EVENTS`](crate::fwlog::EVENTS) describes each identifier: its
name, its level (error, warn, info, debug; some events take another level for
some values of `detail`), its subsystem, the words it is printed in and, for
every argument, the field it lies in and how it is shown. [`ENUMS`](crate::fwlog::ENUMS) names the
values of the arguments shown as an enumeration. The tables are constants:
nothing of them reaches an image unless something reads them, and the image
does not. The emulator's page prints the events from a copy of the tables
that `webemu` generates (`site/src/emulator/fwlog.gen.ts`).

The frame fates of [`crate::hal::trace`] keep their kinds and are described
here as well; the events of the diagnostics' event log (`stack::ev`, and the
kinds an application gives `Cx::event`) appear at [`DIAG`](crate::fwlog::DIAG) plus their kind.

Everything that writes an event is behind the feature `fwlog`: the macro
[`fwlog!`](crate::fwlog!) compiles to nothing without it, its arguments
included, and the constructors of [`ev`](crate::fwlog::ev) do not exist. Only the image profile
`bulb-trace` turns it on (through the feature `trace` of `bulb-tc32`, which
keeps the events in the ring `ZB_TRACE` laid out by [`ring`](crate::fwlog::ring)). The log is a
development aid and may change; it is not for a bulb.
