Commissioning by the Base Device Behavior specification (BDB 3.0.1,
document 16-02828-012): the state the core keeps for it and the settings an
application gives.

The core keeps the attributes of BDB 3.0.1 clause 5.3 (Table 3) that a router
or end device uses. They are internal to the node, as the clause says, and
reached only through methods of the [`Core`](crate::stack::Core) (and so of
the [`Stack`](crate::stack::Stack)) and of [`Cx`](crate::stack::Cx):

| Attribute | Here |
|---|---|
| `bdbCommissioningStatus` | [`Core::commissioning_status`](crate::stack::Core::commissioning_status), one value for the node (see below) |
| `bdbNodeCommissioningCapability` | [`NODE_COMMISSIONING_CAPABILITY`]: network steering and touchlink |
| `bdbNodeIsOnANetwork` | [`Core::is_on_a_network`](crate::stack::Core::is_on_a_network): a valid `Network` record in NV, which survives a reset (clause 6.9) |
| `bdbNodeJoinLinkKeyType` | [`Core::join_link_key_type`](crate::stack::Core::join_link_key_type), in RAM only |
| `bdbPrimaryChannelSet`, `bdbSecondaryChannelSet` | [`Commissioning::primary_channels`], [`Commissioning::secondary_channels`] |
| `bdbScanDuration` | fixed: 140 ms of listening per channel, about the 138 ms of the default 3 |
| `bdbTCLinkKeyExchangeAttempts` | [`Core::tclk_attempts`](crate::stack::Core::tclk_attempts) |
| `bdbTCLinkKeyExchangeAttemptsMax` | [`Commissioning::tclk_attempts_max`] |
| `bdbTCLinkKeyExchangeMethod` | always 0, APS Request Key |

Table 3 keeps `bdbCommissioningStatus` per endpoint. Network steering is a
procedure of the node, so the core keeps one value; finding & binding, which
would need one per endpoint, is not in the stack.

The constants of clause 5.1 (Table 1) are [`MAX_SAME_NETWORK_RETRY_ATTEMPTS`],
[`MIN_COMMISSIONING_TIME_S`] (how long the network is opened after a join and
by steering on a network), [`REC_SAME_NETWORK_RETRY_ATTEMPTS`] (the rounds of
[`Commissioning::ON_REQUEST`]) and [`TC_LINK_KEY_EXCHANGE_TIMEOUT_MS`] (the
wait for each answer of the link key exchange of clause 10.2.5).

# Network steering

A node not on a network steers by the procedure of clause 8.2: one **round**
sends a beacon request on each channel of the primary set and then of the
secondary set, associates with the networks found that permit joining and
have room for the node's role, a router or an end device (the best first,
those of the primary channels before the secondary ones are scanned), waits
for the network key and exchanges the Trust Center link key. The
association carries the capability information of the role (step 7): an end
device's has no FFD bit.

After a successful association the node waits for the network key for
`apsSecurityTimeOutPeriod` (steps 9 and 10, R22 4.6.3.2.3), 5 s here: R22
Table 4-28 leaves the value to the stack profile, whose text is not among
the documents this crate was written from. A key that does not come or does
not decrypt in that time is a failed join, and the node goes on with the
next network at once. A sleepy end device polls its parent fast for that
time (BDB 6.8, the polling of the `sleepy` feature), because the key comes
through its parent's indirect queue.
The status is `InProgress` from the start of the procedure. It ends:

- with `Success` once the node has joined, finished the link key exchange
  and opened the network for [`MIN_COMMISSIONING_TIME_S`] (steps 14 to 16);
- with `TclkExFailure` when the link key exchange fails: the node leaves the
  network (step 12);
- with `NoNetwork` after the last round of
  [`Commissioning::scan_rounds`] found no network that let it in
  (step 17). Without a limit, rounds follow each other 3 to 5 s apart until
  the node is in, which is the "manufacturer specific procedure" step 17
  allows.

Steps 8 and 10 allow the same network to be tried again, but not more than
[`MAX_SAME_NETWORK_RETRY_ATTEMPTS`] times in succession, and recommend
[`REC_SAME_NETWORK_RETRY_ATTEMPTS`]. A network can be found under several
parents in one round, so the core counts the failed joins of each extended
PAN identifier in the procedure (a small table of four networks; a fifth
takes the place of the one that failed least) and passes over a network
that reached [`Commissioning::same_network_attempts`]: its beacons are not
kept and its parents already kept are dropped, so the next network is tried.
The count starts anew with each procedure. Without a limit (`None`, the
bulb's [`Commissioning::AUTO`]) a network is tried as often as it is found.

A node that joined broadcasts `Mgmt_Permit_Joining_req` with
[`MIN_COMMISSIONING_TIME_S`] and TC significance (step 14) whatever its
type; only a router opens itself as well (step 15), an end device takes no
children.

A node on a network steers by clause 8.1 instead: it broadcasts
`Mgmt_Permit_Joining_req` for [`MIN_COMMISSIONING_TIME_S`] (step 3), opens
itself if it is a router (step 4), and the status is `Success`. This is what
[`Core::commission`](crate::stack::Core::commission) does when
`bdbNodeIsOnANetwork` is true, the boundary of step 1 of both clauses.

When a procedure ends, the application hears of it through
[`Application::commissioned`](crate::stack::Application::commissioned) at
the start of the next step.

# When it starts

Clause 8 lets steering start by a user's action, over the air or from
software, automatically after initialization for example, and requires a
router or end device to offer a way to start it when it is not on a
network. [`Commissioning::start`] chooses:

- [`Start::Auto`]: the core starts steering by itself whenever the node has
  no network: after a start without one and after leaving. This is the bulb.
- [`Start::OnRequest`]: the core waits for
  [`Core::commission`](crate::stack::Core::commission). Until then the node
  in [`State::Down`](crate::stack::State::Down) sends nothing and has no
  deadline, so a device on a battery can sleep.

[`Core::commission`](crate::stack::Core::commission) works under both: it
starts a procedure, or starts the rounds anew if one is running.

# Initialization

Clause 7.1 is what a node does each time it is given power. The core
restores its persistent data when it is constructed (step 1). A node that is
not on a network goes on with steering as [`Commissioning::start`] says
(steps 2 and 6); a router on its network resumes at once, `Up`, as the
bulb always has (step 3; the clause recommends but does not require a router
to look for its network first).

An end device on its network rejoins it first (step 4): it starts in
[`State::Rejoin`](crate::stack::State::Rejoin), takes in no frame but a
Rejoin Response and sends nothing else, and in its first step sends a
secured Rejoin Request (RejoinNetwork 0x02, SecurityEnable TRUE) with the
capability information of its role to the parent kept in the `Network`
record, on the channel kept there. With no answer within aResponseWaitTime
(2 s here; a sleepy end device polls for it, R22 3.6.1.4.2) or a refusal, it
scans the channels for beacons of its network (the extended PAN identifier
and PAN identifier kept) and asks the parents it heard, the shallowest
first. A Rejoin Response with an address makes it `Up`: it broadcasts
`Device_annce` (step 5, R22 2.5.4.5.5), asks its parent for its timeout,
and only then takes up a Trust Center link key exchange that a restart cut
short; it plans no Link Status and no `Parent_annce`. A new parent is
stored in the `Network` record (R22 3.6.8).

When a session finds no parent, step 5 lets the node retry at a time of the
application's or end; the core retries, as R22 2.5.4.5.5 describes: the
next session starts after [`Commissioning::rejoin_interval_ms`], each later
one after twice the wait before it up to
[`Commissioning::max_rejoin_interval_ms`], each beginning with the parent
kept. In between the end device sends nothing, its only deadline is the next
session and a sleepy one does not listen. The `Network` record stays, so
`bdbNodeIsOnANetwork` is TRUE throughout and after any later start.
[`Event::Rejoined`](crate::stack::Event::Rejoined) and
[`Event::RejoinFailed`](crate::stack::Event::RejoinFailed) tell the
application.

A wake from a sleep is not an initialization: a stack that kept its memory
is not constructed again, and one constructed from the record of
[`Retain::hibernate`](crate::hal::Retain::hibernate) after a wake
([`ResetCause::Wake`](crate::hal::ResetCause::Wake)) goes on where it was,
also in the middle of a rejoin or between its sessions, without a rejoin or
`Device_annce` of its own. Every other start (power-on, watchdog, software
reset) is cold.

# The join link key

`bdbNodeJoinLinkKeyType` (clause 5.3.7, Table 6) is the key under which the
node decrypted the network key when it joined by association: the default
global Trust Center link key, the distributed security global link key, or
the key derived from [`NodeInfo::install_code`](crate::stack::NodeInfo::install_code).
A network given by a touchlink initiator sets [`JoinLinkKey::Touchlink`].
It is `None` before a join, after leaving and after a reset: it is not
stored, because the `Network` record has no field for it.

Clause 6.4 requires a node that is sold to the public and has no switch for
it to join any network, so by default the network key is taken under every
key of the table. [`Commissioning::install_code_only`] is the mode of
clause 6.4 that considers only networks requiring the install code.

[`NODE_COMMISSIONING_CAPABILITY`]: crate::stack::bdb::NODE_COMMISSIONING_CAPABILITY
[`MAX_SAME_NETWORK_RETRY_ATTEMPTS`]: crate::stack::bdb::MAX_SAME_NETWORK_RETRY_ATTEMPTS
[`MIN_COMMISSIONING_TIME_S`]: crate::stack::bdb::MIN_COMMISSIONING_TIME_S
[`REC_SAME_NETWORK_RETRY_ATTEMPTS`]: crate::stack::bdb::REC_SAME_NETWORK_RETRY_ATTEMPTS
[`TC_LINK_KEY_EXCHANGE_TIMEOUT_MS`]: crate::stack::bdb::TC_LINK_KEY_EXCHANGE_TIMEOUT_MS
