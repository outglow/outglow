The server of the Groups cluster (0x0004, ZCL8 3.6) for any application,
over the group table of the core.

The table itself (its size [`GROUP_TABLE`](crate::stack::limits::GROUP_TABLE),
the APS filter of group frames, storing it in NV) is the core's, reached
through the group functions of [`Cx`](crate::stack::Cx). What is left for a
Groups server is the same in every device: decode the six commands, answer
them, list the two attributes. This module does that, the way
[`basic`](crate::stack::basic) serves Basic: the application still lists
the cluster in the input clusters of its endpoint and hands it over,

```text
fn attributes(.., cluster, .., each) { if cluster == groups::CLUSTER { groups::attributes(each) } .. }
fn read(&mut self, cx, at, out)      { if at.cluster == groups::CLUSTER { groups::read(at.id, out); } .. }
fn commands(&self, _, cluster, gen)  { if cluster == groups::CLUSTER { groups::commands(gen) } .. }
fn command(&mut self, cx, c, rsp)    { if c.cluster == groups::CLUSTER { return groups::command(cx, c, rsp, |_| {}); } .. }
```

and keeps the cluster its own to leave out (a node built without the
feature `groups` has a table of size 0, and the lamp drops the cluster from
its endpoint then).

A device with data tied to groups learns of every removal through the hook
of [`command`](crate::stack::groups::command): the lamp forgets the scenes of a removed group there
(ZCL8 3.6.2.3.5: when a group is removed, the scenes associated with it
should be removed).

# Attributes

| Id | Attribute | Type | Value |
|---|---|---|---|
| 0x0000 | NameSupport | map8 | 0: no group names (3.6.2.2.1) |
| 0xFFFD | ClusterRevision | uint16 | [`REVISION`](crate::stack::groups::REVISION), 3 |

Both are read-only and not reportable ([`ATTRIBUTES`](crate::stack::groups::ATTRIBUTES)).
