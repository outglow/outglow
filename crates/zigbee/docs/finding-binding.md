Finding & binding as an initiator (BDB 3.0.1 clause 8.5), with the feature
`finding-binding`: the node looks for endpoints that identify themselves and
binds the matching clusters of one of its endpoints to them, without the
coordinator.

The application starts it with
[`Cx::commission`](crate::stack::Cx::commission) (or
[`Core::commission`](crate::stack::Core::commission)) and
[`Mode::FindingBinding { ep }`](crate::stack::Mode::FindingBinding) for
unicast bindings, or, with the feature `groups` as well,
`Mode::FindingBindingGroup { ep, group }` for bindings to a group the
application names. One procedure runs at a time on the node; a request
while one runs changes nothing. Its end is
[`bdbCommissioningStatus`](crate::stack::Core::commissioning_status) and
[`Application::commissioned`](crate::stack::Application::commissioned):

1. Off a network (`bdbNodeIsOnANetwork` false): `NotOnANetwork` at once, no
   frame (step 1). Otherwise `InProgress` (step 2).
2. One Identify Query from `ep` to every node (0xFFFF, endpoint 0xFF;
   step 3), and [`QUERY_WINDOW_MS`] to collect the Identify Query Responses
   that carry its transaction number. Each respondent's network address
   and endpoint is noted, at most [`RESPONDENTS`] of them; more are
   dropped. None: `NoIdentifyQueryResponse` (step 4).
3. For each respondent in turn, a unicast `Simple_Desc_req` (step 5). No
   `Simple_Desc_rsp` within [`ZDO_WAIT_MS`], or one that is not
   `SUCCESS`: the next respondent (step 6).
4. The respondent's input clusters that `ep` lists among its output
   clusters, and its output clusters that `ep` lists among its input
   clusters, but none of [`NOT_BOUND`] (Basic, Identify, Groups, Scenes,
   OTA Upgrade, touchlink: clusters of commissioning and management, not of
   the device's function), are the matching clusters (step 7).
5. For a unicast binding the respondent's IEEE address is needed; when the
   node does not know it (the Trust Center's, a neighbour's, one in its
   address map), an `IEEE_addr_req` asks it, and no answer within
   [`ZDO_WAIT_MS`] skips the respondent (step 8). Each matching cluster then
   gets an entry of the binding table, made by the same function as a
   `Bind_req`: an entry already there is kept and not doubled, and a full
   table ends the procedure with `BindingTableFull` (step 8). A new entry
   is told as [`Event::Bound`](crate::stack::Event::Bound) and stored in NV
   with the tables, so [`Mgmt_Bind_req`] shows it and it survives a
   restart.
6. With a group, after the bindings of a respondent, a unicast Add Group of
   that group to the respondent's endpoint (step 10).
7. After the last respondent: `Success` (step 11). The targets are not told
   to stop identifying (the step's MAY).

A sleeping end device polls at its short period from the start to the end
(BDB 6.8: the procedure is one of the waits that keep the polls fast) and
asks an early poll 100 ms after each request. The node must be `Up` for the
procedure to go on; while it rejoins the procedure waits, and a node that
leaves its network forgets it.

BDB 6.6 asks a binding table at least as long as the clusters that an
initiator could bind; [`fits`] tells whether an endpoint's bindable
clusters fit in the stack's table, for an application's compile-time
assertion.

[`Mgmt_Bind_req`]: crate::stack::Core
[`NOT_BOUND`]: crate::stack::finding_binding::NOT_BOUND
[`QUERY_WINDOW_MS`]: crate::stack::finding_binding::QUERY_WINDOW_MS
[`RESPONDENTS`]: crate::stack::finding_binding::RESPONDENTS
[`ZDO_WAIT_MS`]: crate::stack::finding_binding::ZDO_WAIT_MS
[`fits`]: crate::stack::finding_binding::fits
