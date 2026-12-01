Takes a [`record`](PollControl::record) back; `false`, and nothing
changed, for a record of another length or version or with settings that
are not [`valid`](Intervals::valid) under the limits. Then
[`start`](PollControl::start) takes them into the core.
