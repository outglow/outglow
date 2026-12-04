What a device is, as the stack sees it: its endpoints, attributes and commands.

The stack is split in two. The core ([`Core`](crate::stack::Core)) is the
network: joining, routing, security, APS, ZDO and the ZCL foundation. The
application is a type the device writes that implements this trait; it says
which endpoints the device has, which attributes and commands each cluster
on them has, and what the values are. A
[`Stack<H, A>`](crate::stack::Stack) holds one of each. The lamp of the
Outglow bulbs, `zigbee_light::LightApp`, is one implementation
and the default type parameter; the test `tests/application.rs` of the crate runs the stack with
two others.

# Who does what

The core does, for any application:

- **The ZCL global commands.** Read Attributes, Write Attributes (also
  Undivided and No Response), Configure Reporting, Read Reporting
  Configuration, Discover Attributes (also Extended) and Discover Commands
  Received and Generated are answered by the core. It learns the attributes
  from [`attributes`](Application::attributes), checks the data type and
  whether the attribute is writable itself, and calls
  [`read`](Application::read), [`check`](Application::check) and
  [`write`](Application::write) only for an attribute the application
  listed. A global command the core does not know is answered with
  `UNSUP_COMMAND`.
- **The Default Response**, by the rules below.
- **Attribute reporting.** Configurations are kept, stored in NV and
  checked by the core; it reads the value through
  [`read`](Application::read) and sends the report to the bindings of the
  endpoint and cluster. See [Reporting](#reporting).
- **ZDO.** `Active_EP_rsp`, `Simple_Desc_rsp`, `Match_Desc_rsp` and the check
  of `Bind_req` are built from [`endpoint`](Application::endpoint);
  the first three from the application's endpoints followed by the core's
  Green Power endpoint 242 (with the feature `green-power-proxy`, on a
  router only),
  described the same way. `Match_Desc_req`
  matches an endpoint of its profile (or any, under the wildcard) when one
  of the input clusters it asks for is among the endpoint's input clusters
  or one of the output clusters it asks for among its output clusters.
- **APS delivery**, by the profile of each endpoint. A frame of the
  endpoint's own profile or of the wildcard profile (0xFFFF) goes to that
  endpoint; one to endpoint 0xFF to every endpoint of its profile whose
  input clusters contain the frame's cluster (its output clusters, for a
  frame in the server-to-client direction), or, if none does, to the first
  endpoint of its profile (which answers a unicast with
  `UNSUPPORTED_CLUSTER`); one addressed to a group the node is in to every
  endpoint of its profile whose input clusters contain Groups (0x0004).
  A frame of a profile no endpoint has is dropped. Answers, Default
  Responses and reports go out under the profile of the endpoint they come
  from.
- **Clusters of its own.** Diagnostics (0x0B05) is served by the core on
  every endpoint whose input clusters list it, without asking the
  application. The one exception: under a manufacturer code, a Diagnostics
  attribute the core does not have is the application's. The core asks
  [`attributes`](Application::attributes) for Diagnostics on that endpoint
  with that code (in ascending order of identifier, none the core has),
  lists them among its own in Discover Attributes, reads them with
  [`read`](Application::read) and reports them when `reportable`; they are
  never writable. The Outglow bulb puts the counters of its BLE stack
  there, on endpoint 1 (`zigbee_bulb::BleCounters`).
  The OTA Upgrade client (with the feature `ota-client`), touchlink (with
  `touchlink-target`) and the Green Power proxy (endpoint 242, with the
  feature `green-power-proxy`) are the core's as well.
- **Identify** (0x0003, ZCL8 3.5) is the core's on every endpoint whose
  input clusters list it: IdentifyTime and ClusterRevision (2) in the
  global commands, written as the Identify command does it; Identify,
  Identify Query (answered, also to a broadcast, only while identifying)
  and Trigger Effect; their discovery. The time is kept per endpoint (one
  endpoint identifies at a time, `identify::SLOTS`: one that starts ends
  the other, told 0) and counted from the clock, so IdentifyTime is not
  ticked down every second; its end is a deadline of the stack, the one
  wake a sleeping device makes for it. What the device shows is the
  application's: it is told [`Event::Identify`](crate::stack::Event)
  at every start and stop and once at the end, and `IdentifyEffect` for
  Trigger Effect. Reset to Factory Defaults ends the identification
  before the application's own [`reset_to_defaults`](Application::reset_to_defaults).
  [`Cx::identify`](crate::stack::Cx::identify), `identify_time` and
  `identifying` give the application the same state (Add Group If
  Identifying, finding and binding). Under a manufacturer code, Identify
  is the application's.

The application does everything that is specific to the device: the
clusters it lists, including Basic, Groups and every
cluster-specific command. There is no Basic cluster unless the application
serves one; the [`basic`](crate::stack::basic) module has its attributes
and values for the application to hand it to, from the
[`BasicInfo`](crate::stack::basic::BasicInfo) that
[`basic`](Application::basic) gives, and the core takes Reset to Factory
Defaults on an endpoint with Basic itself (see the hooks below). Groups is served by the application too, over the group table
of the core, which [`Cx`](crate::stack::Cx) exposes; the
[`groups`](crate::stack::groups) module is the whole server for the
application to hand the cluster to, with a hook for the removals.

Everything the application is called with comes through the trait; there
are no callbacks to register. Its methods that may change something get a
[`Cx`](crate::stack::Cx), the part of the core an application may use.

# A minimal application

One manufacturer-specific cluster (0xFC01) on endpoint 5 with one
writable, reportable `u16` attribute (0x0010), and one command (0x00) that
sets it. Only the methods without a default are implemented.

The example runs. Its HAL is the minimal host HAL of the
[`hal`](crate::hal) guide (hidden here) with a receive queue; the stack
starts on a network record written into it, so that it is on a network at
once, and the hidden function `from_coordinator` wraps a ZCL frame in APS,
NWK (secured with the record's network key) and MAC headers and queues it.

```
# use std::collections::{HashMap, VecDeque};
# use zigbee::hal::{
#     BlackBoxStore, Clock, Entropy, HalCounters, NoiseRadio, Nv, NvId, NvItem, OtaStorage, ParentRadio,
#     Platform, Radio, ResetCause, Retain, TimedRadio, ZclObserver,
# };
# use zigbee::aes::Aes128;
# use zigbee::mac::{self, Addr, Role};
# use zigbee::nwk;
# use zigbee::stack::{NodeInfo, State};
# use zigbee::util::Buf;
# use zigbee::{BlackBox, RxMeta, TxStatus};
# #[derive(Default)]
# struct Host { now: u32, seed: u32, frames: u8, rx: VecDeque<Vec<u8>>, sent: Vec<Vec<u8>>, records: HashMap<u8, Vec<u8>> }
# impl Clock for Host { fn now_ms(&mut self) -> u32 { self.now } }
# impl Entropy for Host {
#     fn random(&mut self) -> u32 {
#         self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
#         self.seed
#     }
# }
# impl Radio for Host {
#     fn ieee(&mut self) -> u64 { 0x0011_2233_4455_6677 }
#     fn set_channel(&mut self, _: u8) {}
#     fn set_filter(&mut self, _: u16, _: u16) {}
#     fn transmit(&mut self, mpdu: &[u8]) -> TxStatus { self.sent.push(mpdu.to_vec()); TxStatus::Sent }
#     fn receive(&mut self, buf: &mut [u8; 127]) -> Option<RxMeta> {
#         let f = self.rx.pop_front()?;
#         buf[..f.len()].copy_from_slice(&f);
#         Some(RxMeta { len: f.len(), lqi: 255, rssi: -40, end_us: 0 })
#     }
#     fn tx_attempts(&mut self) -> u8 { 1 }
#     fn energy_detect(&mut self, _: u8) -> u8 { 0 }
# }
# impl zigbee::hal::Hal for Host {
#     type ParentRadio = zigbee::hal::Absent;
#     type TimedRadio = zigbee::hal::Absent;
#     type NoiseRadio = zigbee::hal::Absent;
#     type SleepyRadio = zigbee::hal::Absent;
#     type ExtraPanRadio = zigbee::hal::Absent;
#     type OtaStorage = zigbee::hal::Absent;
#     type Retain = zigbee::hal::Absent;
#     type BlackBoxStore = zigbee::hal::Absent;
#     type ZclObserver = zigbee::hal::Absent;
# }
# impl Nv for Host {
#     fn nv_load(&mut self, item: NvId, buf: &mut [u8]) -> Option<usize> {
#         let data = self.records.get(&item.get())?;
#         buf.get_mut(..data.len())?.copy_from_slice(data);
#         Some(data.len())
#     }
#     fn nv_store(&mut self, item: NvId, data: &[u8]) { self.records.insert(item.get(), data.to_vec()); }
#     fn nv_store_pair(&mut self, a: NvId, a_data: &[u8], b: NvId, b_data: &[u8]) {
#         self.records.insert(a.get(), a_data.to_vec());
#         self.records.insert(b.get(), b_data.to_vec());
#     }
#     fn nv_erase(&mut self) { self.records.clear(); }
# }
# impl Platform for Host {
#     fn reset_cause(&mut self) -> ResetCause { ResetCause::PowerOn }
#     fn counters(&mut self) -> HalCounters { HalCounters::default() }
# }
# #[cfg(feature = "router")]
# const NODE: NodeInfo = NodeInfo {
#     manufacturer: "Example", model: "host-node", sw_build: "0.1.0", manufacturer_code: 0xFFFF,
#     app_version: 1, hw_version: 1, image_type: 0x0001, file_version: 1,
#     touchlink_master_key: None, install_code: None, role: Role::Router, mains_powered: true,
# };
# const PAN: u16 = 0x1A2B;
# const SHORT: u16 = 0x4C21;
# const KEY: [u8; 16] = [0x5A; 16];
# const COORDINATOR: u64 = 0x00AA_0000_0000_0001;
# fn network_record() -> Vec<u8> {
#     let mut r = vec![1, 15];
#     r.extend_from_slice(&PAN.to_le_bytes());
#     r.extend_from_slice(&SHORT.to_le_bytes());
#     r.extend_from_slice(&0xDDDD_0000_0000_0001u64.to_le_bytes());
#     r.extend_from_slice(&[0, 1, 0, 0]);
#     r.extend_from_slice(&KEY);
#     r.extend_from_slice(&[0, 0, 0]);
#     r.extend_from_slice(&[0; 16]);
#     r.extend_from_slice(&COORDINATOR.to_le_bytes());
#     r.extend_from_slice(&[0x11; 16]);
#     r.extend_from_slice(&[0; 16]);
#     r.push(2);
#     r
# }
# fn from_coordinator(hal: &mut Host, ep: u8, cluster: u16, zcl: &[u8]) {
#     hal.frames += 1;
#     let n = hal.frames;
#     let mut aps = vec![0x00, ep];
#     aps.extend_from_slice(&cluster.to_le_bytes());
#     aps.extend_from_slice(&0x0104u16.to_le_bytes());
#     aps.extend_from_slice(&[1, 0x40 + n]);
#     aps.extend_from_slice(zcl);
#     let mut f = Buf::new();
#     mac::Header {
#         frame_type: mac::FRAME_DATA, security: false, pending: false, ack_request: true,
#         seq: n, dst_pan: PAN, dst: Addr::Short(SHORT), src_pan: PAN, src: Addr::Short(0x0000),
#     }
#     .write(&mut f);
#     let at = f.len();
#     nwk::Header::new(nwk::FRAME_DATA, SHORT, 0x0000, 30, 0x60 + n).write(&mut f);
#     nwk::secure(&Aes128::new(&KEY), 0, COORDINATOR, 100 + n as u32, &mut f, at, &aps);
#     hal.rx.push_back(f.as_slice().to_vec());
# }
# fn answers(hal: &mut Host) -> Vec<Vec<u8>> {
#     let mut zcl = Vec::new();
#     for mut f in hal.sent.drain(..) {
#         let Some((m, at)) = mac::Header::parse(&f) else { continue };
#         let n = &mut f[at..];
#         let Some((h, len)) = nwk::Header::parse(n) else { continue };
#         let Some(aux) = nwk::parse_aux(n, len) else { continue };
#         if m.frame_type != mac::FRAME_DATA || h.frame_type != nwk::FRAME_DATA { continue }
#         let Some(plain) = nwk::unsecure(&Aes128::new(&KEY), &aux, n, len) else { continue };
#         let aps = &n[len + nwk::AUX_LEN..][..plain];
#         if aps.len() > 8 && aps[0] & 3 == 0 && aps[2..4] == 0xFC01u16.to_le_bytes() {
#             zcl.push(aps[8..].to_vec());
#         }
#     }
#     zcl
# }
use zigbee::hal::Hal;
use zigbee::stack::{Application, Attr, AttrInfo, Cx, Endpoint, Stack, Status, ZclCommand};
use zigbee::util::{Long, Reader};

const EP: u8 = 5;
const CLUSTER: u16 = 0xFC01;
const SETPOINT: u16 = 0x0010;
const T_U16: u8 = 0x21;
const SET: u8 = 0x00;

const ENDPOINTS: [Endpoint; 1] = [Endpoint {
    id: EP,
    profile: 0x0104,
    device_id: 0x0302,
    device_version: 2,
    in_clusters: &[CLUSTER],
    out_clusters: &[],
}];

struct Setpoint {
    value: u16,
}

impl Application for Setpoint {
    fn endpoint(&self, index: usize) -> Option<Endpoint> {
        ENDPOINTS.get(index).copied()
    }

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo)) {
        if (ep, cluster, mfr) == (EP, CLUSTER, None) {
            each(SETPOINT, AttrInfo { ty: T_U16, writable: true, reportable: true });
        }
    }

    fn read<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, out: &mut Long) {
        out.u16(self.value);
    }

    fn write<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _at: Attr, value: &[u8]) {
        self.value = u16::from_le_bytes([value[0], value[1]]);
    }

    fn command<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, _rsp: &mut Long) -> Option<Status> {
        match c.id {
            SET => self.value = Reader::new(c.payload).u16()?,
            _ => return Some(Status::UNSUP_COMMAND),
        }
        Some(Status::SUCCESS)
    }
}

# #[cfg(not(feature = "router"))]
# fn main() {}
# #[cfg(feature = "router")]
# fn main() {
let mut hal = Host::default();
hal.records.insert(NvItem::Network as u8, network_record());
let mut stack = Stack::with(hal, NODE, |_now| Setpoint { value: 20 });
assert_eq!(stack.state(), State::Up);
stack.hal.sent.clear();

from_coordinator(&mut stack.hal, EP, CLUSTER, &[0x00, 0x01, 0x02, 0x10, 0x00, T_U16, 22, 0]);
stack.step();
assert_eq!(stack.app().value, 22);
assert_eq!(answers(&mut stack.hal), [[0x18, 0x01, 0x04, 0x00]]);

from_coordinator(&mut stack.hal, EP, CLUSTER, &[0x01, 0x02, SET, 25, 0]);
stack.step();
assert_eq!(stack.app().value, 25);
assert_eq!(answers(&mut stack.hal), [[0x18, 0x02, 0x0B, SET, 0x00]]);

from_coordinator(&mut stack.hal, EP, CLUSTER, &[0x01, 0x03, SET, 25]);
from_coordinator(&mut stack.hal, EP, CLUSTER, &[0x00, 0x04, 0x02, 0x11, 0x00, T_U16, 0, 0]);
from_coordinator(&mut stack.hal, 1, CLUSTER, &[0x01, 0x05, SET, 0, 0]);
stack.step();
assert_eq!(stack.app().value, 25);
assert_eq!(answers(&mut stack.hal), [vec![0x18, 0x03, 0x0B, SET, 0x80], vec![0x18, 0x04, 0x04, 0x86, 0x11, 0x00]]);

stack.app_mut().value = 30;
from_coordinator(&mut stack.hal, EP, CLUSTER, &[0x00, 0x06, 0x00, 0x10, 0x00]);
stack.step();
assert_eq!(answers(&mut stack.hal), [[0x18, 0x06, 0x01, 0x10, 0x00, 0x00, T_U16, 30, 0]]);
# }
```

`answers` (hidden as well) decrypts what the stack sent and keeps the ZCL
frames of cluster 0xFC01. The first frame is a Write Attributes (frame
control 0x00: global, client to server) of attribute 0x0010 with the value
22; the core checks it against what `attributes` said, calls `write` and
answers with a Write Attributes Response (0x04) of `SUCCESS`. The second is
the cluster command `SET` (frame control 0x01: cluster-specific), which
`command` takes; the core answers with a Default Response (0x0B) of
`SUCCESS`. Of the next three nothing reaches the value: a `SET` cut short
(`command` returns `None`, the core answers `MALFORMED_COMMAND`, 0x80), a
write of an attribute the application did not list
(`UNSUPPORTED_ATTRIBUTE`, 0x86, without calling `write`), and a frame to
endpoint 1, which this application does not have and which is dropped
without an answer. [`Stack::app`](crate::stack::Stack::app) and
[`Stack::app_mut`](crate::stack::Stack::app_mut) reach the application
between steps; the last Read Attributes shows the value set through
`app_mut`.

# Construction and the main loop

```text
Stack::with(hal, node, |now| app) -> Stack<H, A>
stack.step()
```

[`Stack::with`](crate::stack::Stack::with) takes a closure rather than the
application, and calls it with the clock reading at construction, before
anything is loaded; then it reads the stored records, calls
[`tables_bytes_loaded`](Application::tables_bytes_loaded) if a network and
a readable `Tables` record were stored, then
[`restore`](Application::restore), and resumes the network. The stack is
returned by value; [`Stack::with_in`](crate::stack::Stack::with_in) builds
it in place instead, in an `Option` that is normally a field of a `static`,
with the same closure.

[`Stack::step`](crate::stack::Stack::step) is one turn of the main loop for
any application: it takes up to four received frames from the HAL and
handles each completely, then runs the timers, then calls
[`tick`](Application::tick). It returns nothing; whatever the application
wants the device to do it keeps in its own fields, which the device reads
through [`Stack::app`](crate::stack::Stack::app) and changes through
[`Stack::app_mut`](crate::stack::Stack::app_mut).
(`zigbee_light::LightStackExt::poll` is `step` followed by taking
one command of the lamp.)

```text
stack.with_app(|app, cx| app.button(cx))
```

What the device notices itself (a button, a sensor's reading, its own
timer) reaches the application through
[`Stack::with_app`](crate::stack::Stack::with_app), between steps: the
closure gets the application and a [`Cx`](crate::stack::Cx), and the core
does not need to know why the device woke.

# The methods

The core calls the application only from inside
[`Stack::with`](crate::stack::Stack::with),
[`Stack::step`](crate::stack::Stack::step),
[`Stack::with_app`](crate::stack::Stack::with_app) (only the closure) and the other methods of
[`Stack`](crate::stack::Stack) that run the core (`poll` and the lamp's own
methods). It never holds on to what a method
returns beyond the call, so the answers may change from one call to the
next; the endpoints and attribute lists are asked for again for every
frame, and should be cheap to produce.

## Describing the device

**[`endpoint(index)`](Application::endpoint)** (required) returns the
`index`-th endpoint, counting from 0, or `None` past the last one. The core
asks for 0, 1, 2, … until the first `None`, so the indices must have no
gaps; the endpoint ids need not be consecutive. They are the device's endpoints in `Active_EP_rsp`
(followed by the Green Power endpoint 242, which the core adds with the
feature `green-power-proxy` when the node is a router),
`Simple_Desc_rsp` and `Match_Desc_rsp`; a frame to an endpoint id that is
not among them is dropped, and a `Bind_req` for one is answered
`INVALID_EP`. Within an endpoint, `in_clusters` decides which clusters
the core serves there: a ZCL frame for a cluster that is not in the list
gets `UNSUPPORTED_CLUSTER`. Rules for the ids:

- 0 is ZDO, 242 is Green Power and 255 is the broadcast endpoint; none of
  them may be an application endpoint.
- The binding table stores the source endpoint in six bits as `id - 1`,
  so a binding from an endpoint above 64 does not survive a restart.
- Endpoint 1 is still special in the core, see
  [What still assumes the lamp](#what-still-assumes-the-lamp).

**[`attributes(ep, cluster, mfr, each)`](Application::attributes)**
(required) calls `each(id, info)` once for every attribute of `cluster` on
endpoint `ep` (`mfr`: `None` for the standard attributes, `Some(code)` for
the manufacturer-specific ones under that code), in ascending order of
`id`. The core uses it for the type of an attribute, for whether it exists,
is writable and is reportable, and for the discovery commands, which list
the attributes in the order they are given and expect it ascending. An
attribute that is not listed does not exist for the core: reads answer
`UNSUPPORTED_ATTRIBUTE`, and `read`, `check` and `write` are not called
for it. The cluster revision (0xFFFD) is an attribute like any other; the
core does not add it.

**[`commands(ep, cluster, generated)`](Application::commands)** (default:
none) returns the ids of the cluster-specific commands the cluster
receives (`generated == false`) or generates (`true`), in ascending order,
for Discover Commands Received and Generated. It does not decide which
commands are accepted; that is [`command`](Application::command). The
discovery commands under a manufacturer code always answer an empty list.

**[`manufacturer(ep, cluster, code)`](Application::manufacturer)**
(default: `false`) says whether the application takes manufacturer-specific
frames with this manufacturer code on this endpoint and cluster. A frame
with a code for which it returns `false` is answered with `UNSUP_COMMAND`
and reaches neither the global commands nor
[`command`](Application::command). (The core itself claims its own
manufacturer code, [`NodeInfo::manufacturer_code`](crate::stack::NodeInfo::manufacturer_code), for Diagnostics on
every endpoint that lists it.)

## Values

**[`read(cx, at, out)`](Application::read)** (required) appends the value
of the attribute `at` to `out`, in its ZCL encoding and nothing else: no
identifier, status or type, which the core writes. Little-endian for
numbers; a length octet first for strings. The core calls it only for an
attribute that `attributes` listed for `at.ep`, `at.cluster`, `at.mfr`. It
is called for Read Attributes and for reporting: for a report of an
attribute the application [announces](Application::announces), after each
[`Cx::changed`] and when its maximum interval is up, and once a second for
the reports of the others. Keep values short: Read Attributes adds a record only while 40
octets are left in its response ([`Long`](crate::util::Long): 250 octets
with the feature `fragmentation`, 80 without), so one record (identifier,
status, type and value) should not be longer than that.

**[`check(at, value)`](Application::check)** (default: accept) decides
whether a write of `value` would be accepted, without writing it: return
[`Status::SUCCESS`](crate::stack::Status::SUCCESS), or the status for the Write Attributes Response,
normally [`Status::INVALID_VALUE`](crate::stack::Status::INVALID_VALUE). The core has already checked that the
attribute exists, that the type in the frame is its type and that it is
writable. For Write Attributes Undivided the core checks every record
before it writes any. It gets only `at` and `value` and `&self`, no
[`Cx`]: a rule that needs the clock, the network or NV is kept in the
application's own state.

**[`write(cx, at, value)`](Application::write)** (required) stores the
value. It is called only after the core's checks and `check` passed;
`value` is the encoded value of the type the attribute was listed with
(for strings, with the length octet). An application with no writable
attribute can leave the body empty.

## Commands

**[`command(cx, c, rsp)`](Application::command)** (required) handles a
cluster-specific command: client to server, on a cluster in the input
clusters of `c.ep` that the core does not serve itself, or server to client
([`c.to_client`](crate::stack::ZclCommand::to_client)), on a cluster in
its output clusters, the client side the application has. `c` is a
[`ZclCommand`](crate::stack::ZclCommand): where it came from, where it went, the command id and its
payload. What it returns decides the answer:

| Returned | `rsp` | The core sends |
|---|---|---|
| `Some(status)` | empty | a Default Response with `status`, by the rules below |
| `Some(_)` | a frame | that frame, instead of any Default Response |
| `None` | anything | `rsp` is discarded; a Default Response with `MALFORMED_COMMAND` |

`None` is meant for a payload that is too short, so that a `Reader` and
`?` are enough to parse it. `rsp`, when used, is a complete ZCL frame:
frame control, sequence number (`c.seq`), command id and payload. [`c.respond(rsp, id)`](crate::stack::ZclCommand::respond)
writes the header (0x19 for a server's answer, the manufacturer code
included when the command had one); the numbers are in
[`zcl_codes`](crate::stack::zcl_codes). The
core sends it from `c.ep` back to `c.src` and `c.src_ep` under the profile
of `c.ep`, with APS security if the request had it. It is sent
whether or not the command was unicast: an application that must not
answer a broadcast or a group (most responses) leaves `rsp` empty when
`c.unicast` is false.

A Default Response for a global command or a cluster-specific one is sent
only to a unicast frame, and then if the status is not `SUCCESS` or if the
frame did not set "disable default response" (bit 4 of the frame
control). So an unknown command (`UNSUP_COMMAND`) is answered even when
the sender asked for no Default Response. A Default Response to a command
in the server-to-client direction goes client to server (frame control
0x10, 0x14 with a manufacturer code).

Of the frames in the server-to-client direction (bit 3), those for a
cluster in the output clusters of the endpoint that answer an open
transaction of the application (its transaction number, cluster and
endpoint, and its node; a global one only when it is a response, see
[`Cx::send`](crate::stack::Cx::send)) end it as an [`Event`](crate::stack::Event) (see
[`Cx::send`](crate::stack::Cx::send)) and reach `command` no more; a
Default Response to them is sent only when they ask for one (ZCL8 2.5.12.2:
also to a response), and never to a Default Response. The other
cluster-specific commands for an output cluster reach the application, by
the rules above. A cluster-specific command for a cluster the endpoint has
no client of is answered `UNSUPPORTED_CLUSTER` (ZCL8 2.5.12.2), client to
server, when unicast, and dropped when broadcast.

A global command in the server-to-client direction outside a transaction
is answered by the core, the application is not called:

| Received toward the client side | Answer, client to server, to a unicast only |
|---|---|
| a response a client hears (Read Attributes, Write Attributes, Configure Reporting, Read Reporting Configuration, Discover Attributes, Discover Attributes Extended, Discover Commands Received and Generated and Write Attributes Structured Responses) or Report Attributes, for any cluster, under any manufacturer code | as in a transaction: a Default Response `SUCCESS` when the frame asks for one, nothing when it set "disable default response" as responses do (ZCL8 2.4.1.1.4); never an error |
| a Default Response; Write Attributes No Response | nothing (ZCL8 2.5.12.2, 2.5.6.3) |
| any other global command (a Read, Write or Discover of the client's attributes, Configure Reporting, a number Table 2-3 does not have) under a manufacturer code the application does not take | `UNSUP_COMMAND`, as on the server side |
| the same, for a cluster not among the output clusters of the endpoint | `UNSUPPORTED_CLUSTER` |
| the same, for one of its output clusters | `UNSUP_COMMAND`: the core serves no attribute of a client side, not even its ClusterRevision, and asks no application for one |

Errors are answered whatever "disable default response" says (ZCL8
2.4.1.1.4, 2.5.12.2). The OTA Upgrade cluster is the exception where the
core has a client: its cluster-specific commands go to the core's OTA
client (those under a manufacturer code are dropped without an answer),
and a unicast Read Attributes to the endpoint of that client is
answered with its attributes; every other frame of a server of the
cluster follows the table.

A command whose effect is not complete when `command` returns (the lamp
queues it for the device) can call [`Cx::hold_reply`]: the Default
Response is then kept by the core and sent at the start of a later step,
the first in which [`settled`](Application::settled) returns true. Only
one is kept; holding another sends the previous one at once. A response
frame in `rsp` is never held.

## Hooks

All have defaults that do nothing.

- **[`tick(cx, now)`](Application::tick)**: once per step, after the
  core's timers, with the clock reading of that step. On a network the
  core skips it in a step in which it leaves the network or begins a
  rejoin or a search for the network. Time-driven work of the application
  (transitions, timeouts, storing its own records) belongs here.
- **[`restore(cx, joined)`](Application::restore)**: once, at construction,
  after the stored network and the tables have been read and before the
  network is resumed. `joined` says whether a network was stored. This is
  where the application loads records of its own.
- **[`factory_reset(cx)`](Application::factory_reset)**: when the node
  leaves its network, whoever asked for it (see the
  [`stack`](crate::stack) module, "Leaving and factory reset"), and when a
  touchlink initiator gives it a new network. The core has erased NV
  ([`Nv::nv_erase`](crate::hal::Nv::nv_erase)) just before; the application
  forgets its network-related state (scenes, for the lamp). A record of the
  application that is to survive the reset is written again here from RAM
  (the plug's StartUpOnOff). The core clears
  its own tables after the call.
- **[`reset_to_defaults(cx)`](Application::reset_to_defaults)**: the
  Basic command Reset to Factory Defaults was received on an endpoint with
  Basic. The core has put its default reports back; the application puts
  the attributes of its clusters back to their defaults, and may hold the
  answer with [`Cx::hold_reply`]. Networking, bindings, groups and scenes
  stay (ZCL8 3.2.2.3.1).
- **[`basic(node)`](Application::basic)** (default `None`): the node's
  Basic cluster as a [`BasicInfo`](crate::stack::basic::BasicInfo), the one
  source of its power source for the core too
  ([`Stack::basic`](crate::stack::Stack::basic)).
- **[`settled()`](Application::settled)** (default `true`): whether a held
  Default Response may go out now. Asked at the start of every step.
- **[`ready()`](Application::ready)** (default `true`): whether the
  application can take another received frame. Asked before each frame of
  a step; when it returns false the frames stay in the HAL until a later
  step. The lamp uses it to stop reading while its command queue is
  filling.
- **[`tables_bytes()`](Application::tables_bytes)** (default three zeros)
  and **[`tables_bytes_loaded(bytes)`](Application::tables_bytes_loaded)**:
  three octets the application may keep in the core's `Tables` record (see
  [`NvItem`](crate::hal::NvItem)). The core writes `tables_bytes()` whenever
  it stores that record (after a change of groups, bindings, the
  configuration of a default report, or a call of
  [`Cx::tables_changed`]), and hands them back
  at construction when a network is stored; an octet that a shorter record
  of an older firmware lacks comes back as `None`. The lamp keeps two
  option attributes and its on level there.
- **[`next_deadline(now, joined)`](Application::next_deadline)** (default
  `None`) and **[`wants_poll(joined)`](Application::wants_poll)** (default
  `false`): what the core needs to tell a device that sleeps between steps
  when to call again ([`Stack::next_deadline`](crate::stack::Stack::next_deadline),
  [`Stack::wants_poll`](crate::stack::Stack::wants_poll)): the time at which
  `tick` next has work and whether there is work that does not wait for
  time. With the defaults, `tick` may be called only for the core's own
  timers.
- **[`announces(at)`](Application::announces)** (default `false`): whether
  the application calls [`Cx::changed`] whenever the value of `at`
  changes, so that its reports are made from those calls instead of a
  reading once a second; see "Reporting".
- **[`spreads_reports()`](Application::spreads_reports)** (default `true`):
  whether the periodic reports start at a random point of their interval
  after a restart.
- **[`default_reports()`](Application::default_reports)** (default none):
  the reports the device makes before anyone configures reporting, see
  below.
- **[`event(cx, event)`](Application::event)**: what the core tells the
  application of, an [`Event`](crate::stack::Event); today a change of the
  [`Link`](crate::stack::Link), at the end of the step in which it changed.

# Reporting

The core keeps one table of reporting configurations for the whole node,
for any attribute of any endpoint: 25 entries, of which the first three
are the application's [default reports](Application::default_reports) and
the other 22 are taken by Configure Reporting. The Diagnostics
attributes and the motion sensing attributes are configured into the same
22. They are stored in two records of eleven, `Reports` and `Reports1`; the
second is written only while it is needed (see the NV records of
[`NvItem`](crate::hal::NvItem)).

- **Configure Reporting** is accepted for an attribute that
  [`attributes`](Application::attributes) lists as `reportable` (and for
  the core's own reportable attributes), of the type it was listed with,
  with a maximum interval of 0, of 0xFFFF or not below the minimum. A
  maximum of 0xFFFF, or the minimum 0xFFFF with the maximum 0, removes a
  configured report; for a default report the first switches it off and
  the second puts its default configuration back. When the 22 entries
  are taken, a new configuration gets `INSUFFICIENT_SPACE`.
- **Read Reporting Configuration** answers the configuration of a
  reportable attribute, the default one of a default report nobody
  configured, the intervals 0xFFFF and 0xFFFF when it has none, and
  `UNREPORTABLE_ATTRIBUTE` for one that is not reportable.
- **The value** is the first four octets of [`read`](Application::read),
  little-endian, so strings and longer types are not reportable. A report
  is sent when the minimum interval has passed since the last one and the
  value has moved by at least the reportable change (ZCL8 2.5.11.2.2,
  2.5.11.2.3: any change of a discrete type; either way for an analog one,
  a signed type by its sign-extended value, `semi` and `single` as
  floating point numbers), or when the maximum interval has passed (never
  for a maximum of 0).
- **When the value is looked at.** For an attribute the application
  [announces](Application::announces), at the end of the minimum interval
  after a [`Cx::changed`] (in the next step when it has passed already)
  and when the maximum interval is up; a change the application announces
  within the minimum interval is reported at its end, and none in it. A
  report due takes along, in one Report Attributes frame, the other
  announced attributes of the same endpoint, cluster and manufacturer
  code whose reports would be due within 30 s (ZCL8 2.5.11.2.5). The
  reports of attributes it does not announce, and of the core's
  Diagnostics, are looked at once a second while one of them is bound,
  each in a frame of its own.
- **Only a bound report is made.** A report is looked at, and counted in
  the deadline ([`Stack::next_deadline`](crate::stack::Stack::next_deadline)),
  only while its endpoint has a binding of its cluster: without one the
  destination of a Report Attributes cannot be determined and it "SHALL
  not be generated" (ZCL8 2.5.11.2), and BDB 6.7 asks a default report to
  be sent once "a binding is created". So a default report alone does not
  wake a sleeping device, and one due while unbound is not taken when the
  node steps for another reason: its value, its change and its last report
  stay as they were, and no ZCL sequence number is used. Its first binding
  drops a change it had no destination for and starts from the value at
  that time; a binding made after its maximum interval had passed starts
  that interval again. A further binding of a bound cluster changes
  neither.
- **Where it starts from.** A configured report starts from the value at
  the time it was configured, and, after a restart, from the value at the
  start (and the lamp's first
  `zigbee_light::LightStackExt::set_light`); a default report
  starts from 0 at construction, so a value other than 0 is reported soon
  after a start with its binding kept. With
  [`spreads_reports`](Application::spreads_reports) the first periodic
  report after a restart comes at a random point of its maximum interval.
- **A binding whose address is not known.** A report to the binding of a
  node whose short address the core does not know (not the trust centre,
  not a neighbour, not in the address map) is held for that binding: the
  core asks for the address with a `NWK_addr_req` (at most once every
  10 s), holds fast polling of a sleeping end device for 10 s
  ([`Holder::Transaction`](crate::stack::Holder::Transaction)) and sends
  the report, with the value at that time, in the step in which it learns
  the address. A newer report to the binding takes its place; removing the
  binding drops it.
- **A report is made only for a cluster in the input clusters of its
  endpoint.** A default report for a cluster an endpoint does not have is
  kept and stored, but never looked at and not counted in the deadline; the
  lamp lists the colour temperature for every bulb and so serves the dimmable
  ones and the tunable ones with one list.
- **Storage.** The configured reports are in the `Reports` record, the
  configurations of the three default entries in the `Tables` record
  (see [`NvItem`](crate::hal::NvItem)); both formats are those of the
  firmware before the table was one, so a node keeps its reporting across
  an update in either direction. Leaving the network removes the
  configured reports and puts the default ones back, as
  [`Cx::reset_reporting`] does for the default ones alone.
- A manufacturer-specific attribute is reported, and read for its report,
  under [`NodeInfo::manufacturer_code`](crate::stack::NodeInfo::manufacturer_code),
  whatever code configured it.

# What still assumes the lamp

The core no longer names the lamp's clusters for delivery, ZDO or the
global commands, nor the lamp's endpoint 1, and it does not depend on the
lamp's crates (`zigbee-light`, `bulb-core`); one thing still assumes a
single application endpoint like the lamp's:

- **Groups.** The group table has no endpoint: a node in a group has every
  endpoint with the Groups cluster in it, whichever endpoint added it.

# The endpoints the core picks

Where the core needs one endpoint of the application, it picks it from the
list [`endpoint`](Application::endpoint) gives:

- **The first endpoint** (index 0) is the one touchlink reports in its scan
  and device information responses (its id, profile, device id and
  version; endpoint 1, profile 0x0104, device 0xFFFF, version 1 for an
  application without endpoints), and the one whose received frames
  [`ZclObserver::zcl_received`](crate::hal::ZclObserver::zcl_received) is
  told of.
- **The OTA client** is the first endpoint whose output clusters list OTA
  Upgrade (0x0019), as the core found it at construction: the client looks
  for the server with a `Match_Desc_req` of that endpoint's profile and
  sends its requests from that endpoint under that profile. An application
  without such an endpoint, or a stack built without the feature
  `ota-client`, has no OTA client: it never asks for an image.
- **Diagnostics** is served, its manufacturer-specific attributes and its
  command included, and reported on every endpoint whose input clusters
  list it.
