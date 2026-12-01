For the application's [`tick`](crate::stack::Application::tick): at the
time of the check-in, the next is scheduled one Check-inInterval after it,
not after now (3.16.6.1: the interval does not depend on when the Check-in
Responses come; a tick late by more than an interval skips the check-ins it
missed). Then, on a network and with a binding, a Check-in (command 0x00,
no payload, 3.16.4.4) goes to every binding of the cluster at once (3.16.3,
3.16.6.2) from the server side with Disable Default Response set (the
Check-in Response answers it), and the wait for the responses begins: fast
polling for [`CHECK_IN_WAIT_MS`](CHECK_IN_WAIT_MS) (7.68 s, 3.16.4.4),
shorter when every node checked in with has answered. Off a network the
check-in is skipped and the time advances (the device is not woken to
look for a parent).
