The Poll Control cluster (0x0020, ZCL8 3.16) for a sleepy end device,
behind the feature `poll-control` (which takes `sleepy`, the polling it
manages, and `zcl-client`, the sending of its Check-in): the server that
lets a client find the device awake at a known time, ask it to poll its
parent fast for a while, and change how often it polls.

The state is one [`PollControl`](crate::stack::poll_control::PollControl)
that the application owns and serves, as it serves
[Power Configuration](crate::stack::power_config), by handing the cluster to
it. The cluster keeps no rate of its own: it sets the core's, the long and
the short interval of [`PollRate`](crate::stack::PollRate) through
[`Cx::set_poll`](crate::stack::Cx::set_poll), and holds
[`Holder::PollControl`](crate::stack::Holder::PollControl) while it wants
the device to poll fast ([`Cx::stay_awake`](crate::stack::Cx::stay_awake)
and [`Cx::release`](crate::stack::Cx::release)); the core polls at the
short interval while any holder holds (ED-08, ZCL-01).

```text
fn endpoint(..)                      { in_clusters: &[.., poll_control::CLUSTER] }
fn attributes(.., cluster, .., each) { if cluster == poll_control::CLUSTER { poll_control::attributes(each) } .. }
fn read(&mut self, cx, at, out)      { if at.cluster == poll_control::CLUSTER { self.poll.read(at.id, out); } .. }
fn check(&self, at, value)           { if at.cluster == poll_control::CLUSTER { return self.poll.check(at.id, value) } .. }
fn write(&mut self, cx, at, value)   { if at.cluster == poll_control::CLUSTER { self.poll.write(cx, at.id, value); /* store record() */ } .. }
fn command(&mut self, cx, c, rsp)    { if c.cluster == poll_control::CLUSTER { return self.poll.command(cx, c) /* store record() if it changed */ } .. }
fn tick(&mut self, cx, now)          { self.poll.tick(cx, now); .. }
fn next_deadline(&self, now, joined) { soonest of self.poll.next_deadline(joined) and the rest }
fn event(&mut self, cx, event)       { self.poll.event(cx, &event); .. }
fn restore(&mut self, cx, joined)    { self.poll.restore(&record); self.poll.start(cx); .. }
fn factory_reset(&mut self, cx)      { self.poll.reset(cx); .. }
```

# Check-in

Every Check-inInterval the server sends a Check-in (0x00, without payload)
to each binding of the cluster, from any endpoint's bindings of it in the
core's table (3.16.3: the clients bind it; no binding, no check-in, and the
device is not woken for one). The Check-in is a command of the server side,
so it is sent by [`Cx::send`](crate::stack::Cx::send) with
[`SendOptions::server`](crate::stack::SendOptions::server): direction server
to client, from an endpoint that lists the cluster among its input
clusters. The check-ins follow each other at the interval, whenever the
responses come (3.16.6.1), and a write of Check-inInterval restarts the
count from the write (3.16.6.3); 0 turns them off (3.16.4.1.1). Off a
network a check-in is skipped. After a restart (a battery change) the first
one comes one interval after the start.

After a check-in the device polls fast and waits for the Check-in
Responses, at most 7.68 s (3.16.4.4: it may go back to the long interval
then), less when each node it checked in with has answered (3.16.6.2). A
client that answers Start Fast Polling gets fast polling for the time it
names or for FastPollTimeout; with several, the device polls fast until the
longest request ends (3.16.6.2, shall), and stops as soon as each request
ended or was stopped by its Fast Poll Stop (may). A request outlives the
next check-in. Who answered is told apart by the short address of the
sender; with a group binding, or a node whose address is not known, every
answer is taken but the wait lasts its full 7.68 s, as who else might
answer is not known.

# Limits

The device keeps its own bounds ([`PollLimits`](crate::stack::poll_control::PollLimits):
Check-inIntervalMin, LongPollIntervalMin, FastPollTimeoutMax, 3.16.4.2),
and every change of a setting, by a write or a command, is checked against
them and against Check-in ≥ Long ≥ Short in one function,
[`Intervals::valid`](crate::stack::poll_control::Intervals::valid). A client
cannot keep the device polling fast beyond FastPollTimeoutMax per request.

# What is left out

A next check-in named by the Fast Poll Stop, which 3.16.4.4 still mentions
but 3.16.5.4 gives no payload for, and
Check-in Responses of more than [`CLIENTS`](crate::stack::poll_control::CLIENTS)
nodes at once (the one beyond is answered FAILURE). The record of the
settings is the application's to keep
([`PollControl::record`](crate::stack::poll_control::PollControl::record));
the time of the next check-in and the fast polling are not kept across a
restart or a deep sleep that loses the memory (they are in neither the
record nor the hibernation record).
