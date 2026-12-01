For the application's [`event`](crate::stack::Application::event): an
[`Event::Bound`](crate::stack::Event::Bound) of this cluster on this
endpoint looks at the bindings again, so that the check-ins start with the
first binding and stop with the last. Other events change nothing.
