Whether a call of [`step`](Stack::step) (for the lamp, `zigbee_light::LightStackExt::poll`)
right now would do work without any time passing: a Default Response the
application held back, tables, scenes or reporting configurations not yet
stored, the network to open after joining once the device was announced,
a change of the list of sleepy children not yet given to the radio, or
work the application asks for through
[`Application::wants_poll`](crate::stack::Application::wants_poll) (the
lamp: a queued command). Only a stack on a network stores and publishes;
a held reply and the application's own work count in any state.

A device that waits for a frame or for [`next_deadline`](Stack::next_deadline)
calls again at once while this is true.
