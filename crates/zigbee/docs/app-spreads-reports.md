Whether the periodic reports start at a random point of their maximum
interval after a restart (default: yes), rather than a whole maximum
interval after it.

After a power cut every device of a house starts at the same moment; with
reports a whole interval after the start they would all report at the same
moments for good. When it says yes, the core puts the first periodic report
of each configured or default report on a network at a random time within
its maximum interval from the start (ZCL8 2.5.11.2.1 leaves the time of the
first report open; 2.5.11.2.5 allows a shorter interval), from the HAL's
[`Entropy`](crate::hal::Entropy). The lamp says no and keeps its reports a
whole interval after its start, as its image always did.
