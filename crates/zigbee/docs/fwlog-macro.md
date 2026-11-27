Writes an event of the firmware log through
[`Platform::trace`](crate::hal::Platform::trace):
`fwlog!(self.hal, state(from, to, why))` calls the constructor
`fwlog::ev::state` with the arguments and hands the event to the HAL;
`fwlog!(if cond, self.hal, ota_progress(…))` writes it only when `cond` holds. Without
the feature `fwlog` it expands to nothing and its arguments are not evaluated.
