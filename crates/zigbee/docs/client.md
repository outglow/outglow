The client role of an application: payloads of the commands a switch or a
remote sends, built without state, for
[`Cx::send`](crate::stack::Cx::send).

Each function returns a [`Command`](crate::stack::client::Command): the cluster, the command identifier and
the payload, as ZCL8 lays them out for the server that receives them. Only
serialization: no state, no check of the values.

| Function | Cluster, command | Payload (ZCL8) |
|---|---|---|
| [`off`](crate::stack::client::off), [`on`](crate::stack::client::on), [`toggle`](crate::stack::client::toggle) | On/Off 0x0006, 0x00, 0x01, 0x02 | none (3.8.2.3) |
| [`move_to_level(level, tenths, on_off)`](crate::stack::client::move_to_level) | Level Control 0x0008, 0x00 (0x04 with On/Off) | Level, Transition time, OptionsMask 0, OptionsOverride 0 (3.10.2.3.1, Figure 3-40) |
| [`move_level(direction, rate, on_off)`](crate::stack::client::move_level) | 0x01 (0x05) | Move mode, Rate, OptionsMask 0, OptionsOverride 0 (3.10.2.3.2, Figure 3-41) |
| [`step_level(direction, size, tenths, on_off)`](crate::stack::client::step_level) | 0x02 (0x06) | Step mode, Step size, Transition time, OptionsMask 0, OptionsOverride 0 (3.10.2.3.3, Figure 3-42) |
| [`stop_level(on_off)`](crate::stack::client::stop_level) | 0x03 (0x07) | OptionsMask 0, OptionsOverride 0 (3.10.2.3.4) |
| [`recall_scene(group, scene, tenths)`](crate::stack::client::recall_scene) | Scenes 0x0005, 0x05 | Group ID, Scene ID, the optional Transition Time (3.7.2.4.7, Figure 3-24) |
| [`identify(seconds)`](crate::stack::client::identify) | Identify 0x0003, 0x00 | Identify Time (3.5.2.3.1) |

The "with On/Off" variants have the payloads of the others (ZCL8
3.10.2.3.6); `on_off` picks the identifier. The options fields are always
present, as ZCL8 3.10.2.3.1.2 asks of a sender, and zero: the server then
uses its own Options attribute. Times are in tenths of a second.

Sending one:

```ignore
let c = client::toggle();
cx.send(1, Dest::Bindings, c.cluster, c.id, c.payload(), SendOptions::default())?;
```

# For a battery device

A command that only controls something (a press of a button) is best sent
with `disable_default_response: true` and `await_ms: 0`: the server answers
only an error (ZCL8 2.4.1.1.4), and the device holds no receive window open
for it, so the press costs one frame and no poll of the parent beyond the
next one it makes anyway. `await_ms` is for a command whose answer changes
what the device does next (a query, a request of a procedure); see
[`SendOptions`](crate::stack::SendOptions).

# The core's part

The transactions (the feature `zcl-client`) are kept by the core in a table
of [`TRANSACTIONS`](crate::stack::limits::TRANSACTIONS) entries, 4 with the
feature and none without, so the bulb, built without it, keeps no table and
refuses every send with [`SendError::Busy`](crate::stack::SendError::Busy).
The endpoints a node sends from are read once, when the stack is built:
the first [`CLIENT_ENDPOINTS`](crate::stack::limits::CLIENT_ENDPOINTS) (4)
endpoints that list output clusters, as the OTA client is (a later change of
the endpoints is not seen). An entry is taken by every send until its `Sent` is told and, when it
waits, until its answer or its time; see
[`Cx::send`](crate::stack::Cx::send). The table is not kept in the hibernation record:
a wake from a deep sleep that lost the memory forgets the open transactions
and tells nothing of them.
