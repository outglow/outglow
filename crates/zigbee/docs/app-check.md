Whether a Write Attributes of `value` to `at` would be accepted, without
writing it (default: accept). Returns
[`Status::SUCCESS`](crate::stack::Status::SUCCESS) or the status of the
record, normally [`Status::INVALID_VALUE`](crate::stack::Status::INVALID_VALUE).

It gets only the attribute and the encoded value, and the application by
shared reference: no [`Cx`], so no clock, no network state, no NV and no
sender. The core has checked already that the attribute was listed, that
the frame's type is its type and that it is writable; for Write Attributes
Undivided it calls `check` for every record before it calls
[`write`](Application::write) for any, so every `check` sees the application as
it was before the frame. A rule that depends on state outside
the application (a write allowed only on a network, say) has no place
here; the application keeps what its rules need in itself, as the lamp
does, and updates it from [`event`](Application::event) or
[`tick`](Application::tick), which have a `Cx`.

The lamp keeps everything `check` needs in itself (its range of colour
temperatures, its BLE switch); the plug checks the values of
StartUpOnOff.
