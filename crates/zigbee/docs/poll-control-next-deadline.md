The time of the next check-in, for the application's
[`next_deadline`](crate::stack::Application::next_deadline): only on a
network, with a binding of the cluster and Check-inInterval other than 0.
A device that nobody bound Poll Control to (3.16.3: no binding, no
check-in) is not woken for it; its next check-in still advances by the
interval when the application ticks for another reason.
