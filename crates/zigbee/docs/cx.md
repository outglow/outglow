The part of the core an [`Application`] may use, handed to its methods.

A `Cx` borrows the core for the length of one call of a trait method
([`read`](Application::read), [`write`](Application::write),
[`command`](Application::command) and the hooks). It cannot be made or kept
by the application; whatever it changes takes effect in the core at once.

# The node

- [`now`](Cx::now): the HAL's clock in milliseconds
  ([`Clock::now_ms`](crate::hal::Clock::now_ms)), read at the call.
- [`joined`](Cx::joined): whether the node is on its network
  ([`State::Up`](crate::stack::State::Up)).
- [`node`](Cx::node): the [`NodeInfo`](crate::stack::NodeInfo) the stack
  was constructed with, for the fields of a Basic cluster for example
  ([`BasicInfo::new`](crate::stack::basic::BasicInfo::new)).
- [`link`](Cx::link): the [`Link`](crate::stack::Link), `joined` with the
  states of searching told apart from being down.
- [`short`](Cx::short) and [`pan`](Cx::pan): the node's short address and
  its PAN identifier on the network (0xFFFF for both before it joined).
- [`ota_state`](Cx::ota_state): where the OTA client is
  ([`OtaState`](crate::stack::OtaState)), for an application that keeps
  the air free while an image comes in.
- [`random`](Cx::random): a number from the HAL's
  [`Entropy`](crate::hal::Entropy), for jitter of the application's own.

# Sending

- [`send`](Cx::send): a cluster command of the application's client side
  to its bindings, a group or a node, with the core's ZCL header and
  transaction number; the payloads of the usual ones are built by
  [`client`](crate::stack::client). The result comes as an
  [`Event`](crate::stack::Event).
- [`aps_data`](Cx::aps_data): an APS data frame with the payload as it is
  (a ZCL frame the application built: frame control, sequence number,
  command), from endpoint `src_ep` to `dst_ep` of the short address `dst`
  under `profile`, through the core's APS and NWK (a payload too long for
  one frame is fragmented, to a unicast address only), as the core's own
  reports go. It is not a reply: [`hold_reply`](Cx::hold_reply) does not
  hold it back.
- [`next_zcl_seq`](Cx::next_zcl_seq): the next ZCL sequence number of the
  frames the node sends on its own (reports, the core's and the
  application's), for a frame given to `aps_data`.

# Commissioning

The same as the methods of the core of these names, for an application that
starts network steering itself (a button, say) or shows its result; see the
[`bdb`](crate::stack::bdb) module.

- [`commission`](Cx::commission): start a procedure
  ([`Core::commission`](crate::stack::Core::commission)).
- [`commissioning_status`](Cx::commissioning_status): `bdbCommissioningStatus`.
- [`is_on_a_network`](Cx::is_on_a_network): `bdbNodeIsOnANetwork`, from the
  `Network` record in NV.
- [`join_link_key_type`](Cx::join_link_key_type): `bdbNodeJoinLinkKeyType`
  of the last join, `None` when not known.

# The answer to a command

- [`hold_reply`](Cx::hold_reply): from inside
  [`command`](Application::command), keep the Default Response to this
  command until [`settled`](Application::settled) returns true at the
  start of a later step. It changes nothing when the core sends no Default
  Response (a broadcast, a response frame in `rsp`, or `SUCCESS` with the
  Default Response disabled). See the [`Application`] page, "Commands".

# Polling fast

For a sleeping end device (the `sleepy` feature; without it these change
nothing), see [`Holder`](crate::stack::Holder):

- [`stay_awake(who, ms)`](Cx::stay_awake): poll the parent fast for `ms`
  from now on behalf of `who`; the later end wins when `who` asks again.
- [`release(who)`](Cx::release): `who` no longer needs it; the others keep
  their times.
- [`set_poll(rate)`](Cx::set_poll): the long and short intervals, a
  [`PollRate`](crate::stack::PollRate).

# Bindings

The binding table is the core's (`Bind_req`, `Unbind_req`):

- [`has_binding(ep, cluster)`](Cx::has_binding): whether the endpoint has a
  binding of the cluster, to a node or to a group.
- [`bound_to(ep, cluster, src)`](Cx::bound_to): whether one of them is to
  the node with the short address `src`, as far as the core knows the
  node's short address (its address map); never for a group.
- [`bound_nodes(ep, cluster)`](Cx::bound_nodes): one item per binding,
  the short address of its node, or `None` for a group or a node whose
  address is not known; who a frame to the bindings can be answered by.

# Storage

- [`nv_load`](Cx::nv_load) and [`nv_store`](Cx::nv_store): a record of the
  application, [`AppItem`](crate::hal::AppItem), through the HAL. `nv_store`
  also counts a persistent write in the Diagnostics counters. An `AppItem`
  never has the number of a record of the core's register
  [`NvItem`](crate::hal::NvItem), so neither reaches the core's records.
  The lamp's records are 5 (scenes) and 18 (BLE settings).
- [`tables_changed`](Cx::tables_changed): the core is to store its `Tables`
  record, which includes the application's
  [`tables_bytes`](Application::tables_bytes). It is written in the next
  step on a network.

# Diagnostics

- [`event`](Cx::event): writes an event to the core's event log (the
  manufacturer-specific Diagnostics attributes 0x5058 to 0x505D and
  [`Core::event`](crate::stack::Core::event)), of a kind the application
  chooses, with two arguments, timed by the core. The kinds of the core are
  in [`ev`](crate::stack::ev); the lamp's BLE events are 15 to 17
  ([`ble_ev`](crate::stack::ble_ev)), and an application keeps clear of
  the core's.
- [`count`](Cx::count): adds to one of the two application counters among
  the core's Diagnostics counters ([`DiagCounter`](crate::stack::DiagCounter)),
  kept over restarts with the core's.

# Reporting

- [`changed(at)`](Cx::changed): the value of the attribute `at` has
  changed. Every report of `at` in the table (default or configured) is
  looked at again: in the next step if its minimum interval has passed
  since its last report, at the end of that interval otherwise, and the
  node's deadline says so. The value is read then, not at the call, so
  several calls before it make one look; a value back where it was by
  then makes no report. It means something only for an attribute the
  application [announces](Application::announces); an attribute without a
  report changes nothing. A call off the network is kept until the node
  is on it again.
- [`reset_reporting`](Cx::reset_reporting): the
  [default reports](Application::default_reports) go back to the
  configuration the application gave, also those switched off, and
  `Tables` is stored. The configured reports are not touched. The core
  does this itself for the Basic command Reset to Factory Defaults, before
  [`reset_to_defaults`](Application::reset_to_defaults).

# Groups

The group table is the core's: eight entries, kept in `Tables`, used for the
delivery of group-addressed frames (to every endpoint whose input clusters
list Groups, of the frame's profile; the table has no endpoint) and cleared
when the node leaves its network. The application serves the Groups cluster over these:

- [`groups`](Cx::groups): the group addresses in the table.
- [`groups_free`](Cx::groups_free): how many entries are free.
- [`in_group`](Cx::in_group): whether the node is in a group (never for 0).
- [`group_status`](Cx::group_status): `INVALID_VALUE` for an address
  outside 0x0001 to 0xFFF7, `SUCCESS` if the node is in the group,
  `NOT_FOUND` otherwise.
- [`group_add`](Cx::group_add): adds a group and returns `SUCCESS`; also
  `SUCCESS` if the node is in it already, `INVALID_VALUE` for an address
  outside 0x0001 to 0xFFF7, `INSUFFICIENT_SPACE` when the table is full.
- [`group_remove`](Cx::group_remove) and
  [`groups_clear`](Cx::groups_clear): remove one group or all; no status.

Every change marks `Tables` to be stored.

# The router

Values of the core for an application that shows them as attributes (the
lamp does, on its endpoints 2 to 8):

- [`relays_lost`](Cx::relays_lost): frames the node failed to relay (queue
  full, no route, or the MAC gave up), from the Diagnostics counters.
- [`mac_retries_x100`](Cx::mac_retries_x100): the average number of MAC
  retries per APS frame sent, times 100.
- [`uptime_s`](Cx::uptime_s): the seconds since the stack started (the
  lamp divides the radio time lent to BLE by it).
- [`neighbors`](Cx::neighbors): the entries of the neighbour table that
  have not aged out.
- [`children`](Cx::children): the end-device children that completed
  joining.
- [`allows_children`](Cx::allows_children) and
  [`allow_children`](Cx::allow_children): whether end devices may join
  through this node; the setting is kept in `Tables`.

# The radio before the MAC

For an application that takes frames in
[`raw_frame`](Application::raw_frame), as the motion sensing of the
Outglow bulb does:

- [`transmit_raw`](Cx::transmit_raw): one MPDU as it is, through
  [`Radio::transmit`](crate::hal::Radio::transmit) (CSMA-CA, and an
  acknowledgement if its frame control asks for one), outside the core's
  queues, sequence numbers and security; the core keeps no trace of it.
  The application builds the whole frame; it is sent at the call, so it
  goes between two frames of the core.
- [`rx_drained`](Cx::rx_drained): whether the receive queue was empty in
  this step, i.e. the core's last
  [`Radio::receive`](crate::hal::Radio::receive) of the step returned
  nothing (rather than stopping after its four frames or because
  [`ready`](Application::ready) said no). It is the moment to transmit
  with the least chance of a frame of the core waiting behind.
- [`extra_pan`](Cx::extra_pan): broadcasts under one more PAN identifier
  come through the receive filter
  ([`ExtraPanRadio`](crate::hal::ExtraPanRadio); 0xFFFF for none). They
  reach `raw_frame` as any other frame.
