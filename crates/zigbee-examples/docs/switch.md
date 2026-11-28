A battery one-button dimmer switch on one endpoint (HA Dimmer Switch 0x0104):
Basic with PowerSource battery, Identify (served by the core) and Power
Configuration as a server; On/Off (ZCL8 3.8.3) and Level Control (3.10.3) as
a client, and the client of OTA Upgrade (ZCL8 11, the feature `switch`
builds the stack with `ota-client`) for images of [`IMAGE_TYPE`].

The button is its only source of work, as the inputs [`PRESS`], [`HOLD`] and
[`RELEASE`] of `Application::woke`: a press sends Toggle to the bindings of
On/Off, a hold Move with On/Off (ZCL8 3.10.2.3.2, 0x05) at [`MOVE_RATE`], down
and up in turn, the release Stop with On/Off (0x07). With
[`await_ms`](Switch::await_ms) 0 (the default) the commands go with the
Default Response disabled and nothing is waited for; otherwise the
Default Response is asked for and waited for that long. What the stack tells
of the last command is in [`told`](Switch::told): refused at the send, its
outcome at the MAC, the status a Default Response gave, or no answer in time.

It has no Poll Control and no deadline of its own: between presses it polls
only at [`POLLS`], once a day, so that the stack's keep-alive of its parent's
entry is all it sends.
