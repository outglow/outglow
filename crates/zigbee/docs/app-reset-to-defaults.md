Reset to Factory Defaults (Basic, ZCL8 3.2.2.3.1) was received: put the
attributes of the application's clusters back to their defaults (default:
nothing). The core has put back its own (the default reports) just before;
networking, bindings, groups and the application's persistent data such as
scenes stay. Called once per command, from inside the step that received
it; see the [`basic`](crate::stack::basic) module. Not
[`factory_reset`](Application::factory_reset), which is called when the
node leaves its network.
