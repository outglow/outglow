use super::{SessionDef, Test};
use crate::air::NodeId;
use crate::coord::Coord;
use crate::frames::{ext_bytes, APS_DATA, BCAST_ALL, BCAST_RXON, NWK_CMD, NWK_DATA};
use crate::image::Image;
use crate::session::{expect, is_mac_cmd, is_nwk_cmd, is_zcl, is_zdo, CapFrame, Session, Stop, R};
use crate::station::{nx, Sent, SrcIeee, Tx};

const SA: &str = "end-device";
const SK: &str = "end-device-keepalive";

const PARENT: u16 = 0x0000;
const POLL_MS: f64 = 5_000.0;
const ANSWER_MS: f64 = POLL_MS + 3_000.0;
const REJOIN_MS: f64 = 60_000.0;
const GONE_MS: f64 = 25_000.0;
const SOON_AFTER_MS: f64 = 1_000.0;
const QUIET_AFTER_MS: f64 = 300_000.0;
const QUIET_MAX_MS: f64 = 4.0 * 3_600_000.0;
const KEEPALIVES_PER_TIMEOUT: f64 = 3.0;

const ASSOCIATION_REQUEST: u8 = 0x01;
const ASSOCIATION_RESPONSE: u8 = 0x02;
const DATA_REQUEST: u8 = 0x04;
const BEACON_REQUEST: u8 = 0x07;
const NETWORK_STATUS: u8 = 0x03;
const ADDRESS_CONFLICT: u8 = 0x0D;
const NO_ROUTE: u8 = 0x00;
const LEAVE: u8 = 0x04;
const REJOIN_REQUEST: u8 = 0x06;
const REJOIN_RESPONSE: u8 = 0x07;
const TIMEOUT_REQUEST: u8 = 0x0B;
const TIMEOUT_RESPONSE: u8 = 0x0C;
const TRANSPORT_KEY: u8 = 0x05;
const LEAVE_REQUEST: u8 = 0x40;
const LEAVE_REJOIN: u8 = 0x20;
const LEAVE_REMOVE_CHILDREN: u8 = 0x80;
const MGMT_LEAVE_REJOIN: u8 = 0x80;
const DEVICE_ANNCE: u16 = 0x0013;
const MGMT_LEAVE: u16 = 0x0034;
const NWK_ADDR_REQ: u16 = 0x0000;
const NWK_ADDR_RSP: u16 = 0x8000;
const BASIC: u16 = 0x0000;
const READ_RSP: u8 = 0x01;
const APS_BROADCAST: u8 = 0x08;
const APS_UNICAST: u8 = 0x00;
const ZDO_PROFILE: u16 = 0x0000;
const SUCCESS: u8 = 0x00;
const KEEPALIVE_POLL: u8 = 0x01;
const KEEPALIVE_TIMEOUT_REQUEST: u8 = 0x02;
const TIMEOUT_ENUM_MAX: u8 = 14;
const CAP_MUST_BE_ZERO: u8 = 0x7B;
const CAP_ALLOCATE_ADDRESS: u8 = 0x80;
const NEW_SHORT: u16 = 0x3A5C;
const OTHER_EXT: u64 = 0x00124B00EE00D00D;

const REJOINED: &str = "rejoined";

fn parent(c: &mut Coord) {
    c.holds_for_sleepy = true;
    c.answers_rejoin = true;
    c.timeout_rsp = Some((SUCCESS, KEEPALIVE_POLL));
}

fn old_parent(c: &mut Coord) {
    c.holds_for_sleepy = true;
    c.answers_rejoin = true;
}

fn timeout_request_parent(c: &mut Coord) {
    parent(c);
    c.timeout_rsp = Some((SUCCESS, KEEPALIVE_TIMEOUT_REQUEST));
}

fn refusing_parent(c: &mut Coord) {
    parent(c);
    c.refuse_associations = 1;
}

const ED: SessionDef = SessionDef { baseline: false, alive_check: false, end_device: true, tc: Some(parent), ..SessionDef::D };
const ED_OLD: SessionDef = SessionDef { tc: Some(old_parent), ..ED };
const ED_KEEP: SessionDef = SessionDef { tc: Some(timeout_request_parent), ..ED };
const ED_REFUSED: SessionDef = SessionDef { join: false, tc: Some(refusing_parent), ..ED };

macro_rules! t {
    ($id:expr, $clause:expr, $req:expr, $sess:expr, $setup:expr, $run:expr) => {
        Test { id: $id, doc: "R22", clause: $clause, req: $req, session: $sess, run: $run, setup: $setup, ..Test::D }
    };
    ($id:expr, $clause:expr, $req:expr, $sess:expr, $setup:expr, $run:expr, $($k:ident: $v:expr),+) => {
        Test { id: $id, doc: "R22", clause: $clause, req: $req, session: $sess, run: $run, setup: $setup, $($k: $v),+, ..Test::D }
    };
}

fn optional(t: Test, why: &'static str) -> Test {
    Test { mandatory: false, ambiguous: Some(why), ..t }
}

pub fn tests() -> Vec<Test> {
    vec![
        t!("ED-JOIN-01", "3.6.1.4.1 (child procedure), Table 3-62", "A sleeping end device associates with \
           capability information device type 0, receiver on when idle 0, alternate PAN coordinator, reserved and \
           security capability bits 0 and allocate address 1; the request goes to the parent's network address with \
           the device's IEEE address as source and acknowledgement requested, and the response is fetched by a data \
           poll from the IEEE address.", SA, ED, join_capability),
        optional(t!("ED-JOIN-02", "3.6.1.4.1 (child procedure)", "After an association refused with PAN at capacity, \
           the end device does not ask the same parent again before a new network discovery (the potential parent bit \
           is set to 0 and back to 1 with each scan).", "", ED_REFUSED, join_refused),
           "the text says the device should set the potential parent bit to 0, which then ensures the NWK layer \
           shall not ask that neighbour again; with a single parent the test only requires a Beacon Request between \
           the refusal and the next Association Request"),
        t!("ED-ADDR-01", "3.6.1.9.2, 2.4.3.1.11", "After joining, the end device sends Device_annce, to 0xFFFD, with its \
           network address, its IEEE address and the capability it associated with, before any other APS data frame.",
           SA, ED, device_annce),
        t!("ED-BCAST-01", "3.6.5", "A broadcast of an end device (its Device_annce) goes as a MAC unicast to the \
           network address of its parent in the network's PAN.", SA, ED, broadcast_to_parent,
           ambiguous: Some("3.6.5 also says broadcast transmissions shall not use the MAC acknowledgement, in the \
           sentence about routers' MAC broadcasts; for the unicast to the parent the test reports the bit and does \
           not judge it")),
        t!("ED-TMO-01", "3.6.10.2, 3.6.10.5, 3.4.11", "After joining and receiving the network key the end device sends \
           its parent an End Device Timeout Request: MAC unicast to the parent with acknowledgement requested, NWK \
           destination the parent, radius 1, source and destination IEEE addresses present, timeout enumeration \
           0-14 and End Device Configuration 0.", SA, ED, timeout_request),
        t!("ED-TMO-02", "3.6.10.2 (end device), 3.3.1.1.9, 3.6.1.4.1", "With nwkParentInformation 0 (set before the \
           association) the end device's NWK frames have End Device Initiator 0; once a SUCCESS End Device Timeout \
           Response gives Parent Information 0x01, its frames have End Device Initiator 1.", SA, ED, initiator_bit),
        t!("ED-POLL-01", "2.5.4.5.5, 3.6.10.4", "A joined sleeping end device polls its parent periodically with MAC Data \
           Request commands: destination the parent's network address, source its own network address, \
           acknowledgement requested.", SA, ED, polls),
        t!("ED-POLL-02", "3.6.10.4 (end device), Figure 3-56", "An end device follows the frame pending bit: after an \
           acknowledgement with frame pending it receives the frame its parent holds, and when that frame says more is \
           pending it polls again at once rather than at its next period.", SA, ED, pending_frames),
        t!("ED-BCAST-02", "3.6.5", "A broadcast its parent hands a sleeping end device (0xFFFF as MAC unicast) is \
           processed (a NWK_addr_req for its IEEE address is answered) but not relayed.", SA, ED, broadcast_not_relayed),
        t!("ED-ADDR-02", "3.6.1.9.3, 3.6.1.4.2, 3.6.1.9.2", "An unsolicited Rejoin Response from the parent, with the \
           end device's IEEE address as destination and the parent's as source, gives the end device a new network \
           address: it polls from it and announces it with Device_annce.", SA, ED, new_address),
        t!("ED-ADDR-03", "3.6.1.4.2", "An unsolicited Rejoin Response with the end device's IEEE address as \
           destination but a source IEEE address that is not its parent's is discarded: the address stays (one with \
           another destination IEEE address is an address conflict, ED-ADDR-04).", SA, ED,
           foreign_rejoin_response),
        t!("ED-LEAVE-01", "3.6.1.10.3 step 1", "A leave request handed by the parent with a broadcast NWK destination \
           is dropped: the end device neither leaves nor rejoins.", SA, ED, broadcast_leave),
        t!("ED-KEEP-01", "3.6.10.3", "With Parent Information 0x01 (MAC data poll keepalive) the end device keeps \
           its entry with data polls: for a third of its timeout and more it sends no End Device Timeout Request as \
           keepalive, and its polls go on.", SA, ED, keepalive_by_poll),
        t!("ED-REJOIN-01", "3.6.1.4.2 (child procedure), 3.3.1.1.9", "An end device whose parent no longer \
           acknowledges rejoins with a secured Rejoin Request to the parent it finds: NWK and MAC destination the \
           parent, radius 1, source and destination IEEE addresses present, End Device Initiator 0 \
           (nwkParentInformation set to 0 before the rejoin), and the capability information of its association \
           with allocate address 0 (stochastic addressing, nwkAddrAlloc 0x02).", SA, ED, rejoin_after_loss),
        t!("ED-REJOIN-02", "3.6.10.2, 3.6.10.5, 3.6.1.9.2", "After the Rejoin Response the end device announces itself \
           with Device_annce and sends an End Device Timeout Request again, also to the same parent.", SA, ED,
           after_rejoin),
        t!("ED-LEAVE-02", "3.6.10.4.1 item 1, 3.6.1.10.3 step 3, 3.6.1.10.1, 3.4.4", "A NWK Leave from the parent with \
           request 1, rejoin 1 and no destination IEEE address makes the end device send a Leave to its parent: MAC \
           unicast to the parent with acknowledgement requested, NWK destination 0xFFFD, radius 1, source IEEE \
           address, request 0, remove children 0, rejoin 1; then it rejoins.", SA, ED, nwk_leave),
        t!("ED-LEAVE-03", "3.6.10.4.1 item 2, 3.6.1.10.3 step 3, 3.6.1.10.1", "A Mgmt_Leave_req from the parent with \
           the null device address, rejoin 1 and no APS acknowledgement makes the end device leave the same way, with \
           rejoin 1, and rejoin.", SA, ED, mgmt_leave),
        t!("ED-ADDR-04", "3.6.1.9.2, 3.6.1.9.3", "A frame for the end device's network address with another device's \
           destination IEEE address is a local address conflict; an end device resolves it by a rejoin.", SA, ED,
           address_conflict),
        t!("ED-TMO-03", "3.6.10.2 (end device), 3.3.1.1.9", "With a parent that never answers the End Device Timeout \
           Request (a legacy parent) the end device keeps nwkParentInformation 0: its frames have End Device \
           Initiator 0, and it keeps working through the parent.", "", ED_OLD, legacy_parent),
        optional(t!("ED-KEEP-02", "3.6.10.3", "With Parent Information 0x02 (End Device Timeout Request keepalive \
           only) the end device keeps its entry with End Device Timeout Requests to its parent, the next within a third \
           of its timeout (the recommended three keepalives per timeout).", SK, ED_KEEP, keepalive_by_request),
           "the keepalive period is the manufacturer's choice; the test waits for the recommended third of the \
           timeout and five minutes more"),
    ]
}

pub fn subject(image: &Image) -> Result<Image, String> {
    if !crate::sims::util::is_outglow(image) {
        return Err(match image.path.to_string_lossy().contains("open-eglo") {
            true => "the C firmware on the Telink SDK has no end device image built here (it needs the Telink SDK in \
                     Docker); the end device of these tests is the Outglow sensor image"
                .into(),
            false => "the stock AwoX firmware is a bulb, a router, and has no end device image; the end device of \
                      these tests is the Outglow sensor image"
                .into(),
        });
    }
    if image.path.parent().is_some_and(|d| d.to_string_lossy().contains("-sensor")) {
        return Ok(image.clone());
    }
    let path = crate::sims::image_path(crate::sims::sleepy_sensor::IMAGE);
    if !path.exists() {
        return Err(format!("no sensor image at {} (cargo xtask build --profile sensor)", path.display()));
    }
    Ok(Image { label: image.label.clone(), path, link_shift: None })
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn nwk_pl(f: &CapFrame) -> Vec<u8> {
    f.nwk.as_ref().and_then(|n| n.payload.clone()).unwrap_or_default()
}

fn mac_of(f: &CapFrame) -> String {
    let m = f.mac.as_ref().unwrap();
    format!("MAC dst {:?} pan {:?} ack {}", m.dst.map(|d| format!("{d:#06x}")), m.dpan.map(|p| format!("{p:#06x}")), m.ar)
}

fn nwk_of(f: &CapFrame) -> String {
    let Some(n) = &f.nwk else { return "no NWK header".into() };
    format!("NWK {:#06x}->{:#06x} radius {} src IEEE {:?} dst IEEE {:?} initiator {} secured {}", n.src, n.dst, n.radius,
            n.src_ieee.map(|e| format!("{e:016x}")), n.dst_ieee.map(|e| format!("{e:016x}")), n.ed_initiator, n.secured)
}

fn association_cap(s: &mut Session) -> R<u8> {
    let req = s.dut_frames(0, is_mac_cmd(ASSOCIATION_REQUEST));
    req.last().and_then(|f| f.mac.as_ref()?.payload.get(1).copied()).ok_or_else(|| Stop::Inconclusive("no Association Request in the capture".into()))
}

fn originated(s: &mut Session, since: usize) -> Vec<CapFrame> {
    let me = s.dut_short;
    s.dut_frames(since, |f| f.nwk.as_ref().is_some_and(|n| n.src == me))
}

fn read_basic(s: &mut Session) -> R<Option<CapFrame>> {
    let mark = s.mark();
    let dst = s.dut_short;
    let w = &mut s.w;
    let seq = w.coord.read_attrs(&mut w.air, dst, 1, BASIC, &[0x0000]);
    s.wait(is_zcl(Some(BASIC), Some(READ_RSP), Some(seq), Some(false), Some(true)), ANSWER_MS, Some(mark), Some(NodeId::Dut), 5.0)
}

fn reachable(s: &mut Session) -> R<()> {
    match read_basic(s)? {
        Some(_) => Ok(()),
        None => Err(Stop::Inconclusive(format!("the end device does not answer a read at {:#06x} through its parent", s.dut_short))),
    }
}

fn hold(s: &mut Session, ftype: u8, dst: u16, payload: &[u8], o: Tx) -> Sent {
    let o = Tx { mac_dst: Some(o.mac_dst.unwrap_or(s.dut_short)), ..o };
    let w = &mut s.w;
    w.coord.hold_nwk(&mut w.air, ftype, dst, payload, &o)
}

fn zdo_aps(s: &mut Session, delivery: u8, cluster: u16, zdo: &[u8]) -> Vec<u8> {
    let mut a = vec![delivery, 0x00];
    a.extend_from_slice(&cluster.to_le_bytes());
    a.extend_from_slice(&ZDO_PROFILE.to_le_bytes());
    a.push(0x00);
    a.push(nx(&mut s.w.coord.st.aps_ctr));
    a.push(nx(&mut s.w.coord.st.zdo_seq));
    a.extend_from_slice(zdo);
    a
}

fn first_after(s: &mut Session, since: usize, who: NodeId, pred: impl Fn(&CapFrame) -> bool) -> Option<CapFrame> {
    s.frames(since, Some(who), pred).into_iter().next()
}

fn join_capability(s: &mut Session) -> R<String> {
    let reqs = s.dut_frames(0, is_mac_cmd(ASSOCIATION_REQUEST));
    let Some(f) = reqs.last().cloned() else { return Err(Stop::Inconclusive("no Association Request in the capture".into())) };
    let m = f.mac.clone().unwrap();
    let cap = m.payload.get(1).copied().unwrap_or(0xFF);
    let ext = s.dut_ext;
    let fetch = s.dut_frames(f.i, |g| g.mac_cmd() == Some(DATA_REQUEST) && g.mac.as_ref().is_some_and(|m| m.smode == 3 && m.src == Some(ext)));
    let obs = format!("{} Association Requests, the last: capability {cap:#04x}, MAC dst {:?} (mode {}), src {:?} (mode {}), \
                       ack {}; polls from the IEEE address after it: {}", reqs.len(), m.dst.map(|d| format!("{d:#06x}")),
                      m.dmode, m.src.map(|e| format!("{e:016x}")), m.smode, m.ar, fetch.len());
    expect(cap & CAP_MUST_BE_ZERO == 0 && cap & CAP_ALLOCATE_ADDRESS != 0, obs.clone())?;
    expect(m.dmode == 2 && m.dst == Some(PARENT as u64) && m.smode == 3 && m.src == Some(ext) && m.ar, obs.clone())?;
    expect(!fetch.is_empty(), obs.clone())?;
    Ok(obs)
}

fn join_refused(s: &mut Session) -> R<String> {
    let refused = s.run_until(REJOIN_MS, 20.0, |s| s.w.coord.has_event("association-response"))?;
    if !refused {
        return Err(Stop::Inconclusive("the end device did not associate within 60 s".into()));
    }
    s.run_until(2.0 * REJOIN_MS, 20.0, |s| s.w.coord.devices.iter().any(|d| d.announced))?;
    let Some(no) = first_after(s, 0, NodeId::Coord, |f| f.mac_cmd() == Some(ASSOCIATION_RESPONSE) && f.mac.as_ref().is_some_and(|m| m.payload.get(3) == Some(&0x01))) else {
        return Err(Stop::Inconclusive("the parent's refusal is not in the capture".into()));
    };
    let again = s.dut_frames(no.i, is_mac_cmd(ASSOCIATION_REQUEST)).first().cloned();
    let scans = match &again {
        Some(a) => s.dut_frames(no.i, |f| f.i < a.i && f.mac_cmd() == Some(BEACON_REQUEST)).len(),
        None => s.dut_frames(no.i, is_mac_cmd(BEACON_REQUEST)).len(),
    };
    let joined = s.w.coord.devices.iter().any(|d| d.announced);
    let obs = format!("refused at {:.1} ms; the next Association Request {:?}, {scans} Beacon Requests before it; joined after: {joined}",
                      no.t0, again.as_ref().map(|a| (a.t0 * 10.0).round() / 10.0));
    expect(again.is_none() || scans > 0, obs.clone())?;
    Ok(obs)
}

fn device_annce(s: &mut Session) -> R<String> {
    let cap = association_cap(s)?;
    let Some(a) = s.dut_frames(0, is_zdo(DEVICE_ANNCE, None)).first().cloned() else {
        return Err(Stop::Fail("no Device_annce after joining".into()));
    };
    let p = a.zdo().unwrap().payload;
    let (short, ext, acap) = (u16::from_le_bytes([p[0], p[1]]), u64::from_le_bytes(p[2..10].try_into().unwrap()), p.get(10).copied());
    let before: Vec<String> = s.dut_frames(0, |f| f.i < a.i && f.aps.as_ref().is_some_and(|x| x.ty == APS_DATA)).iter().map(|f| f.brief()).collect();
    let dst = a.nwk.as_ref().unwrap().dst;
    let obs = format!("Device_annce to {dst:#06x}: {short:#06x} {ext:016x} capability {acap:?} (associated {cap:#04x}); APS data before it {before:?}");
    expect(dst == BCAST_RXON && short == s.dut_short && ext == s.dut_ext && acap == Some(cap) && before.is_empty(), obs.clone())?;
    Ok(obs)
}

fn broadcast_to_parent(s: &mut Session) -> R<String> {
    let Some(a) = s.dut_frames(0, is_zdo(DEVICE_ANNCE, None)).first().cloned() else {
        return Err(Stop::Inconclusive("no Device_annce to look at".into()));
    };
    let m = a.mac.as_ref().unwrap();
    let pan = s.w.coord.st.pan;
    let obs = format!("Device_annce: {}, {}", mac_of(&a), nwk_of(&a));
    expect(m.dmode == 2 && m.dst == Some(PARENT as u64) && m.dpan == Some(pan) && a.nwk.as_ref().is_some_and(|n| n.dst >= 0xFFF8), obs.clone())?;
    Ok(obs)
}

fn timeout_request(s: &mut Session) -> R<String> {
    let Some(key) = first_after(s, 0, NodeId::Coord, |f| f.aps_cmd() == Some(TRANSPORT_KEY)) else {
        return Err(Stop::Inconclusive("the parent's Transport Key is not in the capture".into()));
    };
    let Some(t) = s.dut_frames(0, is_nwk_cmd(TIMEOUT_REQUEST)).first().cloned() else {
        return Err(Stop::Fail("no End Device Timeout Request after joining".into()));
    };
    let (m, n, p) = (t.mac.clone().unwrap(), t.nwk.clone().unwrap(), nwk_pl(&t));
    let obs = format!("{:.1} ms after the network key: {}, {}, payload {}", t.t0 - key.t1, mac_of(&t), nwk_of(&t), hex(&p));
    expect(t.i > key.i, obs.clone())?;
    expect(m.dst == Some(PARENT as u64) && m.ar && n.dst == PARENT && n.radius == 1, obs.clone())?;
    expect(n.src_ieee == Some(s.dut_ext) && n.dst_ieee == Some(s.w.coord.ext), obs.clone())?;
    expect(p.len() == 3 && p[1] <= TIMEOUT_ENUM_MAX && p[2] == 0, obs.clone())?;
    Ok(obs)
}

fn initiator_bit(s: &mut Session) -> R<String> {
    let me = s.dut_short;
    let Some(rsp) = first_after(s, 0, NodeId::Coord, |f| f.nwk_cmd() == Some(TIMEOUT_RESPONSE) && f.nwk.as_ref().is_some_and(|n| n.dst == me)) else {
        return Err(Stop::Inconclusive("the parent's End Device Timeout Response is not in the capture".into()));
    };
    reachable(s)?;
    let mine = originated(s, 0);
    let wrong_before: Vec<String> = mine.iter().filter(|f| f.i < rsp.i && f.nwk.as_ref().unwrap().ed_initiator).map(|f| f.brief()).collect();
    let after: Vec<&CapFrame> = mine.iter().filter(|f| f.t0 > rsp.t1).collect();
    let wrong_after: Vec<String> = after.iter().filter(|f| !f.nwk.as_ref().unwrap().ed_initiator).map(|f| f.brief()).collect();
    let obs = format!("{} NWK frames before the response ({} with the bit), {} after ({} without): {wrong_before:?} {wrong_after:?}",
                      mine.len() - after.len(), wrong_before.len(), after.len(), wrong_after.len());
    expect(wrong_before.is_empty() && !after.is_empty() && wrong_after.is_empty(), obs.clone())?;
    Ok(obs)
}

fn polls(s: &mut Session) -> R<String> {
    let mark = s.mark();
    s.run(3.0 * POLL_MS + 500.0)?;
    let me = s.dut_short as u64;
    let pan = s.w.coord.st.pan;
    let polls = s.dut_frames(mark, is_mac_cmd(DATA_REQUEST));
    let gaps: Vec<f64> = polls.windows(2).map(|w| ((w[1].t0 - w[0].t0) * 10.0).round() / 10.0).collect();
    let bad: Vec<String> = polls.iter().filter(|f| {
        let m = f.mac.as_ref().unwrap();
        !(m.dmode == 2 && m.dst == Some(PARENT as u64) && m.smode == 2 && m.src == Some(me) && m.dpan == Some(pan) && m.ar)
    }).map(mac_of).collect();
    let obs = format!("{} polls in {:.1} s, gaps {gaps:?} ms; not to the parent from {me:#06x} with ack: {bad:?}", polls.len(), (3.0 * POLL_MS + 500.0) / 1000.0);
    expect(polls.len() >= 3 && bad.is_empty(), obs.clone())?;
    Ok(obs)
}

fn pending_frames(s: &mut Session) -> R<String> {
    let mark = s.mark();
    let dst = s.dut_short;
    let w = &mut s.w;
    let a = w.coord.read_attrs(&mut w.air, dst, 1, BASIC, &[0x0000]);
    let b = w.coord.read_attrs(&mut w.air, dst, 1, BASIC, &[0x0001]);
    let first_rsp = s.wait(is_zcl(Some(BASIC), Some(READ_RSP), Some(a), Some(false), Some(true)), ANSWER_MS, Some(mark), Some(NodeId::Dut), 5.0)?;
    let second_rsp = s.wait(is_zcl(Some(BASIC), Some(READ_RSP), Some(b), Some(false), Some(true)), ANSWER_MS, Some(mark), Some(NodeId::Dut), 5.0)?;
    let got = first_rsp.is_some() && second_rsp.is_some();
    let polls = s.dut_frames(mark, is_mac_cmd(DATA_REQUEST));
    let acks = s.frames(mark, Some(NodeId::Coord), |f| f.mac.as_ref().is_some_and(|m| m.ty == 2));
    let pending: Vec<bool> = polls.iter().map(|p| acks.iter().find(|k| k.i > p.i && k.mac.as_ref().unwrap().seq == p.mac.as_ref().unwrap().seq).is_some_and(|k| k.mac.as_ref().unwrap().pending)).collect();
    let me = dst as u64;
    let handed = s.frames(mark, Some(NodeId::Coord), |f| f.mac.as_ref().is_some_and(|m| m.ty == 1 && m.dst == Some(me)));
    let first = handed.first().cloned();
    let again = first.as_ref().and_then(|h| polls.iter().find(|p| p.i > h.i).map(|p| p.t0 - h.t1));
    let obs = format!("both reads answered: {got}; polls {:?} ms, ACK pending {pending:?}; frames handed {}, the first with more pending {:?}, polled again {:?} ms after it",
                      polls.iter().map(|p| (p.t0 * 10.0).round() / 10.0).collect::<Vec<_>>(), handed.len(),
                      first.as_ref().map(|h| h.mac.as_ref().unwrap().pending), again.map(|g| (g * 10.0).round() / 10.0));
    expect(got && pending.first() == Some(&true), obs.clone())?;
    expect(first.is_some_and(|h| h.mac.as_ref().unwrap().pending) && again.is_some_and(|g| g < SOON_AFTER_MS), obs.clone())?;
    Ok(obs)
}

fn broadcast_not_relayed(s: &mut Session) -> R<String> {
    let mark = s.mark();
    let mut zdo = ext_bytes(s.dut_ext).to_vec();
    zdo.extend_from_slice(&[0x00, 0x00]);
    let aps = zdo_aps(s, APS_BROADCAST, NWK_ADDR_REQ, &zdo);
    let sent = hold(s, NWK_DATA, BCAST_ALL, &aps, Tx::new());
    let answer = s.wait(is_zdo(NWK_ADDR_RSP, None), ANSWER_MS, Some(mark), Some(NodeId::Dut), 5.0)?;
    s.run(1_000.0)?;
    let seq = sent.nwk_seq;
    let relayed: Vec<String> = s.dut_frames(mark, |f| f.mac.as_ref().is_some_and(|m| m.dst == Some(0xFFFF)) || f.nwk.as_ref().is_some_and(|n| n.src == PARENT && n.seq == seq)).iter().map(|f| f.brief()).collect();
    let Some(answer) = answer else {
        return Err(Stop::Inconclusive("the broadcast NWK_addr_req for the end device's IEEE address was not answered".into()));
    };
    let obs = format!("answered {}; relayed or MAC broadcasts of the end device: {relayed:?}", answer.brief());
    expect(relayed.is_empty(), obs.clone())?;
    Ok(obs)
}

fn unsolicited(s: &mut Session, short: u16, o: Tx) -> Sent {
    let mut p = vec![REJOIN_RESPONSE];
    p.extend_from_slice(&short.to_le_bytes());
    p.push(SUCCESS);
    let dst = s.dut_short;
    hold(s, NWK_CMD, dst, &p, o.radius(1))
}

fn new_address(s: &mut Session) -> R<String> {
    reachable(s)?;
    let mark = s.mark();
    let (old, ext) = (s.dut_short, s.dut_ext);
    unsolicited(s, NEW_SHORT, Tx::new().dst_ieee(ext));
    s.w.coord.readdress(ext, NEW_SHORT);
    s.w.air.keys.learn(Some(NEW_SHORT), Some(ext));
    s.dut_short = NEW_SHORT;
    let annce = s.wait(|f| is_zdo(DEVICE_ANNCE, None)(f) && f.zdo().unwrap().payload.get(..2) == Some(&NEW_SHORT.to_le_bytes()[..]), ANSWER_MS, Some(mark), Some(NodeId::Dut), 5.0)?;
    s.run(POLL_MS + 500.0)?;
    let polls: Vec<u64> = s.dut_frames(mark, is_mac_cmd(DATA_REQUEST)).iter().filter_map(|f| f.mac.as_ref()?.src).collect();
    let answered = read_basic(s)?.is_some();
    let obs = format!("{old:#06x} -> {NEW_SHORT:#06x}: Device_annce {:?}, polls from {:x?}, a read at the new address answered: {answered}",
                      annce.as_ref().map(nwk_of), polls);
    expect(annce.is_some() && polls.last() == Some(&(NEW_SHORT as u64)) && answered, obs.clone())?;
    Ok(obs)
}

fn foreign_rejoin_response(s: &mut Session) -> R<String> {
    reachable(s)?;
    let mark = s.mark();
    let (me, ext) = (s.dut_short, s.dut_ext);
    let other = me ^ 0x0101;
    unsolicited(s, other, Tx::new().dst_ieee(ext).src_ieee(SrcIeee::Is(OTHER_EXT)));
    s.run(2.0 * POLL_MS + 500.0)?;
    let handed = s.frames(mark, Some(NodeId::Coord), is_nwk_cmd(REJOIN_RESPONSE)).len();
    let annce: Vec<String> = s.dut_frames(mark, is_zdo(DEVICE_ANNCE, None)).iter().map(|f| f.brief()).collect();
    let polls: Vec<u64> = s.dut_frames(mark, is_mac_cmd(DATA_REQUEST)).iter().filter_map(|f| f.mac.as_ref()?.src).collect();
    let rejoins = s.dut_frames(mark, is_nwk_cmd(REJOIN_REQUEST)).len();
    let answered = read_basic(s)?.is_some();
    let obs = format!("{rejoins} Rejoin Requests; {handed} Rejoin Responses handed over; Device_annce {annce:?}, polls from {polls:x?}, a read at {me:#06x} answered: {answered}");
    if handed == 0 {
        return Err(Stop::Inconclusive(obs));
    }
    expect(handed == 1 && rejoins == 0 && annce.is_empty() && polls.iter().all(|p| *p == me as u64) && answered, obs.clone())?;
    Ok(obs)
}

fn broadcast_leave(s: &mut Session) -> R<String> {
    reachable(s)?;
    let mark = s.mark();
    let sent = hold(s, NWK_CMD, BCAST_ALL, &[LEAVE, LEAVE_REQUEST | LEAVE_REJOIN], Tx::new().radius(1));
    s.run(2.0 * POLL_MS + 500.0)?;
    let seq = sent.nwk_seq;
    let handed = s.frames(mark, Some(NodeId::Coord), |f| f.nwk.as_ref().is_some_and(|n| n.seq == seq && n.src == PARENT)).len();
    let reaction: Vec<String> = s.dut_frames(mark, |f| f.nwk_cmd() == Some(LEAVE) || f.nwk_cmd() == Some(REJOIN_REQUEST) || f.mac_cmd() == Some(BEACON_REQUEST)).iter().map(|f| f.brief()).collect();
    let answered = read_basic(s)?.is_some();
    let obs = format!("handed over {handed}; Leave, Rejoin Request or Beacon Request after it {reaction:?}; still answers a read: {answered}");
    if handed == 0 {
        return Err(Stop::Inconclusive(obs));
    }
    expect(reaction.is_empty() && answered, obs.clone())?;
    Ok(obs)
}

fn keepalive_by_poll(s: &mut Session) -> R<String> {
    let Some(asked) = s.dut_frames(0, is_nwk_cmd(TIMEOUT_REQUEST)).first().map(nwk_pl) else {
        return Err(Stop::Inconclusive("no End Device Timeout Request to take the timeout from".into()));
    };
    let timeout = timeout_ms(asked.get(1).copied().unwrap_or(0));
    let quiet = timeout / KEEPALIVES_PER_TIMEOUT + QUIET_AFTER_MS;
    if quiet > QUIET_MAX_MS {
        return Err(Stop::Inconclusive(format!("a timeout of {:.0} min is too long to wait a third of", timeout / 60_000.0)));
    }
    let mark = s.mark();
    s.run(quiet)?;
    let asked = s.dut_frames(mark, is_nwk_cmd(TIMEOUT_REQUEST)).len();
    let polls = s.dut_frames(mark, is_mac_cmd(DATA_REQUEST)).len();
    let answered = read_basic(s)?.is_some();
    let obs = format!("timeout {:.0} min; in {:.1} min: {asked} End Device Timeout Requests, {polls} polls; a read answered after: {answered}",
                      timeout / 60_000.0, quiet / 60_000.0);
    expect(asked == 0 && polls as f64 >= quiet / POLL_MS / 2.0 && answered, obs.clone())?;
    Ok(obs)
}

fn timeout_ms(value: u8) -> f64 {
    match value {
        0 => 10_000.0,
        n => (1u64 << n.min(14)) as f64 * 60_000.0,
    }
}

fn rejoin_after_loss(s: &mut Session) -> R<String> {
    reachable(s)?;
    let cap = association_cap(s)?;
    s.w.air.block(NodeId::Dut, NodeId::Coord, true);
    s.run(GONE_MS)?;
    s.w.air.block(NodeId::Dut, NodeId::Coord, false);
    let mark = s.mark();
    let me = s.dut_short;
    let rsp = s.wait(|f| f.nwk_cmd() == Some(REJOIN_RESPONSE) && f.nwk.as_ref().is_some_and(|n| n.dst == me), REJOIN_MS, Some(mark), Some(NodeId::Coord), 5.0)?;
    let Some(rsp) = rsp else {
        let asked = s.dut_frames(mark, is_nwk_cmd(REJOIN_REQUEST)).len();
        return Err(Stop::Fail(format!("no rejoin answered within {:.0} s of the parent's return ({asked} Rejoin Requests)", REJOIN_MS / 1000.0)));
    };
    s.set_note(REJOINED, rsp.i);
    let Some(req) = s.dut_frames(mark, |f| f.i < rsp.i && f.nwk_cmd() == Some(REJOIN_REQUEST)).last().cloned() else {
        return Err(Stop::Inconclusive("the Rejoin Request is not in the capture".into()));
    };
    let (m, n, p) = (req.mac.clone().unwrap(), req.nwk.clone().unwrap(), nwk_pl(&req));
    let obs = format!("{}, {}, payload {} (associated with {cap:#04x})", mac_of(&req), nwk_of(&req), hex(&p));
    expect(n.secured && n.dst == PARENT && m.dst == Some(PARENT as u64) && n.radius == 1 && p.get(1) == Some(&(cap & !CAP_ALLOCATE_ADDRESS)) && !n.ed_initiator, obs.clone())?;
    expect(n.src_ieee == Some(s.dut_ext) && n.dst_ieee == Some(s.w.coord.ext), obs.clone())?;
    Ok(obs)
}

fn after_rejoin(s: &mut Session) -> R<String> {
    let Some(at) = s.note::<usize>(REJOINED) else {
        return Err(Stop::Inconclusive("no rejoin in ED-REJOIN-01 to look at".into()));
    };
    s.run(ANSWER_MS)?;
    let (me, ext) = (s.dut_short, s.dut_ext);
    let annce = s.dut_frames(at, |f| is_zdo(DEVICE_ANNCE, None)(f) && f.zdo().unwrap().payload.get(..10) == Some(&[&me.to_le_bytes()[..], &ext_bytes(ext)[..]].concat()[..])).first().cloned();
    let asked = s.dut_frames(at, is_nwk_cmd(TIMEOUT_REQUEST)).first().cloned();
    let answered = read_basic(s)?.is_some();
    let obs = format!("Device_annce {:?}, End Device Timeout Request {:?}; a read answered: {answered}",
                      annce.as_ref().map(nwk_of), asked.as_ref().map(|f| format!("{} {}", nwk_of(f), hex(&nwk_pl(f)))));
    expect(annce.is_some() && asked.is_some_and(|f| f.nwk.as_ref().is_some_and(|n| n.dst == PARENT)), obs.clone())?;
    Ok(obs)
}

fn left_and_back(s: &mut Session, mark: usize, what: &str) -> R<String> {
    let me = s.dut_short;
    let leave = s.wait(is_nwk_cmd(LEAVE), ANSWER_MS, Some(mark), Some(NodeId::Dut), 5.0)?;
    let Some(leave) = leave else {
        return Err(Stop::Fail(format!("no Leave from the end device after the {what}")));
    };
    let back = s.wait(|f| f.nwk_cmd() == Some(REJOIN_RESPONSE) && f.nwk.as_ref().is_some_and(|n| n.dst == me), REJOIN_MS, Some(leave.i), Some(NodeId::Coord), 5.0)?;
    let rejoins = s.dut_frames(leave.i, is_nwk_cmd(REJOIN_REQUEST)).len();
    let (m, n, p) = (leave.mac.clone().unwrap(), leave.nwk.clone().unwrap(), nwk_pl(&leave));
    let obs = format!("Leave: {}, {}, options {:#04x}; then {rejoins} Rejoin Requests, rejoined: {}", mac_of(&leave), nwk_of(&leave),
                      p.get(1).copied().unwrap_or(0xFF), back.is_some());
    expect(m.dmode == 2 && m.dst == Some(PARENT as u64) && m.ar && n.dst == BCAST_RXON && n.radius == 1 && n.src_ieee == Some(s.dut_ext), obs.clone())?;
    expect(p.get(1).is_some_and(|o| o & (LEAVE_REQUEST | LEAVE_REMOVE_CHILDREN) == 0 && o & LEAVE_REJOIN != 0), obs.clone())?;
    expect(back.is_some(), obs.clone())?;
    s.run(ANSWER_MS)?;
    Ok(obs)
}

fn nwk_leave(s: &mut Session) -> R<String> {
    reachable(s)?;
    let mark = s.mark();
    let dst = s.dut_short;
    hold(s, NWK_CMD, dst, &[LEAVE, LEAVE_REQUEST | LEAVE_REJOIN], Tx::new().radius(1));
    left_and_back(s, mark, "NWK Leave of the parent")
}

fn mgmt_leave(s: &mut Session) -> R<String> {
    reachable(s)?;
    let mark = s.mark();
    let mut zdo = [0u8; 8].to_vec();
    zdo.push(MGMT_LEAVE_REJOIN);
    let aps = zdo_aps(s, APS_UNICAST, MGMT_LEAVE, &zdo);
    let dst = s.dut_short;
    hold(s, NWK_DATA, dst, &aps, Tx::new());
    left_and_back(s, mark, "Mgmt_Leave_req of the parent")
}

fn address_conflict(s: &mut Session) -> R<String> {
    reachable(s)?;
    let mark = s.mark();
    let me = s.dut_short;
    hold(s, NWK_CMD, me, &[NETWORK_STATUS, NO_ROUTE, 0xFE, 0xFF], Tx::new().dst_ieee(OTHER_EXT));
    let rsp = s.wait(|f| f.nwk_cmd() == Some(REJOIN_RESPONSE), REJOIN_MS, Some(mark), Some(NodeId::Coord), 5.0)?;
    let rejoins: Vec<String> = s.dut_frames(mark, is_nwk_cmd(REJOIN_REQUEST)).iter().map(nwk_of).collect();
    let status: Vec<String> = s.dut_frames(mark, |f| f.nwk_cmd() == Some(NETWORK_STATUS) && nwk_pl(f).get(1) == Some(&ADDRESS_CONFLICT)).iter().map(|f| format!("{} {}", nwk_of(f), hex(&nwk_pl(f)))).collect();
    s.run(ANSWER_MS)?;
    let obs = format!("Rejoin Requests {rejoins:?}, answered {}; Network Status address conflict {status:?}", rsp.is_some());
    expect(!rejoins.is_empty() && rsp.is_some(), obs.clone())?;
    Ok(obs)
}

fn legacy_parent(s: &mut Session) -> R<String> {
    let asked = s.dut_frames(0, is_nwk_cmd(TIMEOUT_REQUEST));
    let Some(first) = asked.first().cloned() else {
        return Err(Stop::Inconclusive("no End Device Timeout Request to leave unanswered".into()));
    };
    s.run(2.0 * POLL_MS)?;
    let answered = read_basic(s)?;
    let flagged: Vec<String> = originated(s, first.i).iter().filter(|f| f.nwk.as_ref().unwrap().ed_initiator).map(|f| f.brief()).collect();
    let after = originated(s, first.i).len();
    let obs = format!("{} End Device Timeout Requests unanswered; {after} NWK frames since the first, End Device Initiator set in {flagged:?}; a read answered: {}",
                      s.dut_frames(0, is_nwk_cmd(TIMEOUT_REQUEST)).len(), answered.is_some());
    if answered.is_none() {
        return Err(Stop::Fail(obs));
    }
    expect(flagged.is_empty(), obs.clone())?;
    Ok(obs)
}

fn keepalive_by_request(s: &mut Session) -> R<String> {
    let me = s.dut_short;
    let Some(rsp) = first_after(s, 0, NodeId::Coord, |f| f.nwk_cmd() == Some(TIMEOUT_RESPONSE) && f.nwk.as_ref().is_some_and(|n| n.dst == me)) else {
        return Err(Stop::Inconclusive("the parent's End Device Timeout Response is not in the capture".into()));
    };
    let asked = s.dut_frames(0, is_nwk_cmd(TIMEOUT_REQUEST)).first().map(nwk_pl).unwrap_or_default();
    let timeout = timeout_ms(asked.get(1).copied().unwrap_or(0));
    let wait = timeout / KEEPALIVES_PER_TIMEOUT + QUIET_AFTER_MS;
    if wait > QUIET_MAX_MS {
        return Err(Stop::Inconclusive(format!("a timeout of {:.0} min is too long to wait a third of", timeout / 60_000.0)));
    }
    let left = rsp.t1 + wait - s.now();
    let keep = s.wait(is_nwk_cmd(TIMEOUT_REQUEST), left.max(0.0), Some(rsp.i), Some(NodeId::Dut), 50.0)?;
    let Some(keep) = keep else {
        return Err(Stop::Fail(format!("timeout {:.0} min: no End Device Timeout Request in the {:.1} min after the first response", timeout / 60_000.0, wait / 60_000.0)));
    };
    s.run(ANSWER_MS)?;
    let answered = s.frames(keep.i, Some(NodeId::Coord), |f| f.nwk_cmd() == Some(TIMEOUT_RESPONSE)).len();
    let n = keep.nwk.clone().unwrap();
    let obs = format!("timeout {:.0} min: the keepalive {:.1} min after the first response ({:.1} min is a third), {}, payload {}; answered {answered}",
                      timeout / 60_000.0, (keep.t0 - rsp.t1) / 60_000.0, timeout / KEEPALIVES_PER_TIMEOUT / 60_000.0, nwk_of(&keep), hex(&nwk_pl(&keep)));
    expect(n.dst == PARENT && n.radius == 1 && keep.mac.as_ref().is_some_and(|m| m.dst == Some(PARENT as u64) && m.ar) && answered > 0, obs.clone())?;
    Ok(obs)
}
