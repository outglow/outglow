The application's next deadline: the clock reading at which its
[`tick`](Application::tick) has work to do, or `None` (the default) when
it has none. `joined` says whether the core is on a network; the core
asks it in every state, as it calls `tick` in every state.

[`Stack::next_deadline`](crate::stack::Stack::next_deadline) is the
soonest of this and the core's own timers, so a device that sleeps until
then calls `tick` only when this says. A `tick` called before the time
given here must change nothing; one at or after it does its work. A time
already gone by may be returned as is: the core counts it as `now`. It
cannot read the clock (there is no [`Cx`](crate::stack::Cx)); an
application that times something from an event keeps the reading it got
then.

The lamp returns the end of a level or colour transition in any state and,
on a network, its 100 ms on/off timer. The end of an identification is
the core's deadline, in every state.
