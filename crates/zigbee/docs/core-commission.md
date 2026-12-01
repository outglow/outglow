Starts network steering (BDB 3.0.1 clause 8), from a button for example.

On a network ([`is_on_a_network`](Core::is_on_a_network)) the node opens it
for [`MIN_COMMISSIONING_TIME_S`](crate::stack::bdb::MIN_COMMISSIONING_TIME_S)
by clause 8.1 once it is [`State::Up`]. Otherwise it steers by clause 8.2:
at once when it is [`State::Down`], and with the rounds counted anew when it
is scanning or joining already. The status is `InProgress` until the
procedure ends; see the [`bdb`](crate::stack::bdb) module.
