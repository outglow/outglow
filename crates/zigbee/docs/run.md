The main loop of a battery device: [`run_once`] for ever. A device's
`main` builds the stack and calls this; everything the device does from
then on comes through [`Application`](crate::stack::Application) and its
[`woke`](crate::stack::Application::woke).

The mains-powered bulb does not use it: it polls the stack from its own
loop and never sleeps.
