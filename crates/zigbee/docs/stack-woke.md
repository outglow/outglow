Resumes after a sleep: sets the radio again where a sleep may have lost it
and tells the application why the device woke
([`Application::woke`](crate::stack::Application::woke)), with a
[`Cx`](crate::stack::Cx). The work the wake brings is done by the next
[`step`](Stack::step).

For a sleepy end device that is neither joining nor exchanging the Trust
Center link key (the device whose receiver the loop switches off), the radio is tuned to the channel of the network, given
the PAN and short address of its filter and switched on; for any other
device the radio was left on and is not touched. Nothing is stored in NV,
nothing is sent and no deadline is moved.

The loop calls it after every [`Sleep::sleep`](crate::hal::Sleep::sleep). A
firmware whose deep sleep restarts the processor but keeps the stack in
memory calls it in place of the return from that sleep, before it goes on
with the loop.
