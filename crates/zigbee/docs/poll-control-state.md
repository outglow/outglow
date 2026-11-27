The state of a Poll Control server on one endpoint: the
[`Intervals`](Intervals), the device's [`PollLimits`], the time of the next
check-in, whether the cluster has a binding, the wait for the Check-in
Responses and the fast polling each client asked for. The application owns
it and serves the cluster through it, as it serves
[Power Configuration](crate::stack::power_config) through its battery; see
the [module](crate::stack::poll_control).

The fast polling of up to [`CLIENTS`](CLIENTS) clients is kept, one entry
each: the short address, whether it answered the last Check-in and the end
of the fast polling it asked for.
