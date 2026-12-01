use super::aps::{PROFILE_WILDCARD, PROFILE_ZDO};
use super::app::endpoints;
use super::{Application, Binding, Core, Cx, Endpoint, Event, NodeInfo};
use crate::hal::Hal;
use crate::mac;
use crate::nwk;
use crate::util::{pack, Buf, Reader};

fn node_endpoints(app: &impl Application, proxy: bool) -> impl Iterator<Item = Endpoint> + '_ {
    let after_the_last = |index: usize| index.checked_sub(1).is_none_or(|last| app.endpoint(last).is_some());
    (0..).map_while(move |index| app.endpoint(index).or_else(|| super::gp::GP_DESCRIPTOR.filter(|_| proxy && after_the_last(index))))
}

pub(crate) const SUCCESS: u8 = 0x00;
const INVALID_REQUEST: u8 = 0x80;
const DEVICE_NOT_FOUND: u8 = 0x81;
const INVALID_EP: u8 = 0x82;
const NOT_ACTIVE: u8 = 0x83;
pub(crate) const NOT_SUPPORTED: u8 = 0x84;
const NO_ENTRY: u8 = 0x88;
const TABLE_FULL: u8 = 0x8C;
const NOT_AUTHORIZED: u8 = 0x8D;
const UNKNOWN_DEVICE: u8 = 0xC8;

const NWK_ADDR_REQ: u16 = 0x0000;
const IEEE_ADDR_REQ: u16 = 0x0001;
const NODE_DESC_REQ: u16 = 0x0002;
const POWER_DESC_REQ: u16 = 0x0003;
const SIMPLE_DESC_REQ: u16 = 0x0004;
const ACTIVE_EP_REQ: u16 = 0x0005;
const MATCH_DESC_REQ: u16 = 0x0006;
const DEVICE_ANNCE: u16 = 0x0013;
pub(crate) const PARENT_ANNCE: u16 = 0x001F;
const BIND_REQ: u16 = 0x0021;
const UNBIND_REQ: u16 = 0x0022;
const MGMT_LQI_REQ: u16 = 0x0031;
const UNKNOWN_DEPTH: u8 = 0x0F;
const MGMT_RTG_REQ: u16 = 0x0032;
const MGMT_BIND_REQ: u16 = 0x0033;
const MGMT_LEAVE_REQ: u16 = 0x0034;
const MGMT_PERMIT_JOINING_REQ: u16 = 0x0036;
const MGMT_NWK_UPDATE_REQ: u16 = 0x0038;
const RESPONSE: u16 = 0x8000;
const PARENT_ANNCE_RSP: u16 = 0x801F;
const PARENT_ANNCE_RSP_CHILDREN: usize = (super::aps::SINGLE_MAX - 3) / 8;

const STACK_REVISION: u16 = 22;
const MAX_FRAME: u16 = 82;

#[doc = include_str!("../../docs/power-descriptor.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerDescriptor {
    pub mode: u8,
    pub sources: u8,
    pub current: u8,
    pub level: u8,
}

impl PowerDescriptor {
    pub const SYNCHRONIZED: u8 = 0b0000;
    pub const PERIODIC: u8 = 0b0001;
    pub const STIMULATED: u8 = 0b0010;
    pub const MAINS: u8 = 0b0001;
    pub const RECHARGEABLE: u8 = 0b0010;
    pub const DISPOSABLE: u8 = 0b0100;
    pub const CRITICAL: u8 = 0b0000;
    pub const THIRD: u8 = 0b0100;
    pub const TWO_THIRDS: u8 = 0b1000;
    pub const FULL: u8 = 0b1100;
    pub const UNKNOWN_PERCENTAGE: u8 = 0xFF;
    pub const LEVELS: [(u8, u8); 3] = [(33, PowerDescriptor::CRITICAL), (100, PowerDescriptor::THIRD), (166, PowerDescriptor::TWO_THIRDS)];
    pub const MAINS_POWERED: PowerDescriptor =
        PowerDescriptor { mode: PowerDescriptor::SYNCHRONIZED, sources: PowerDescriptor::MAINS, current: PowerDescriptor::MAINS, level: PowerDescriptor::FULL };
    #[doc = include_str!("../../docs/power-descriptor-level.md")]
    pub const fn level(percentage_x2: u8) -> u8 {
        let mut i = 0;
        while i < PowerDescriptor::LEVELS.len() {
            if percentage_x2 < PowerDescriptor::LEVELS[i].0 {
                return PowerDescriptor::LEVELS[i].1;
            }
            i += 1;
        }
        PowerDescriptor::FULL
    }
    #[doc = include_str!("../../docs/power-descriptor-battery.md")]
    pub const fn battery(source: u8, percentage_x2: u8) -> PowerDescriptor {
        PowerDescriptor { mode: PowerDescriptor::SYNCHRONIZED, sources: source, current: source, level: PowerDescriptor::level(percentage_x2) }
    }
    #[doc = include_str!("../../docs/power-descriptor-of.md")]
    pub const fn of(node: &NodeInfo) -> PowerDescriptor {
        match node.mains_powered {
            true => PowerDescriptor::MAINS_POWERED,
            false => PowerDescriptor::battery(PowerDescriptor::DISPOSABLE, PowerDescriptor::UNKNOWN_PERCENTAGE),
        }
    }

    pub const fn encode(self) -> u16 {
        (self.mode & 0x0F) as u16 | ((self.sources & 0x0F) as u16) << 4 | ((self.current & 0x0F) as u16) << 8 | ((self.level & 0x0F) as u16) << 12
    }
}

fn logical_type(role: mac::Role) -> u8 {
    match role.routes() {
        true => 0x01,
        false => 0x02,
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn on_zdo(&mut self, app: &mut impl Application, src: u16, mac_src: u16, cluster: u16, p: &[u8], unicast: bool) {
        let mut r = Reader::new(p);
        let Some(seq) = r.u8() else {
            return;
        };
        if cluster & RESPONSE != 0 {
            #[cfg(feature = "finding-binding")]
            let _ = self.fb_zdo_response(src, cluster, seq, r);
            let _ = self.on_zdo_response(src, cluster, r);
            return;
        }
        if cluster == DEVICE_ANNCE {
            if let (Some(short), Some(ext)) = (r.u16(), r.u64()) {
                self.address_seen(short, ext);
                self.learn_address(ext, short);
                self.gp_device_announced(short, ext);
                self.child_announced(short, ext);
            }
            return;
        }
        if cluster == PARENT_ANNCE {
            if self.routes() {
                let _ = self.on_parent_announce(src, seq, r);
            }
            return;
        }
        self.window_extend();
        let mut rsp = Buf::new();
        rsp.u8(seq);
        #[cfg(feature = "sender-check")]
        if matches!(cluster, BIND_REQ | UNBIND_REQ) && unicast && !self.bind_accepted(app, src, cluster, r) {
            rsp.u8(NOT_AUTHORIZED);
            self.aps_data(src, 0, pack(&[(cluster, 0), (RESPONSE, 0)]), PROFILE_ZDO, 0, rsp.as_slice());
            return;
        }
        let before = matches!(cluster, BIND_REQ | UNBIND_REQ).then_some(self.bindings);
        if self.zdo_request(app, mac_src, cluster, r, unicast, &mut rsp).is_some() {
            self.aps_data(src, 0, pack(&[(cluster, 0), (RESPONSE, 0)]), PROFILE_ZDO, 0, rsp.as_slice());
        }
        let changed = before.and_then(|before| before.into_iter().zip(self.bindings).find(|(was, b)| was != b));
        if let Some((was, b)) = changed {
            let b = if b.used { b } else { was };
            app.event(&mut Cx::new(self), Event::Bound { ep: b.src_ep, cluster: b.cluster });
        }
    }

    #[cfg(feature = "sender-check")]
    fn bind_accepted(&self, app: &impl Application, src: u16, cluster: u16, mut r: Reader) -> bool {
        let (Some(_), Some(ep), Some(subject)) = (r.u64(), r.u8(), r.u16()) else {
            return true;
        };
        let request = if cluster == BIND_REQ { super::Request::Bind } else { super::Request::Unbind };
        self.accepted(app, ep, subject, request, src, 0)
    }

    fn zdo_request(&mut self, app: &mut impl Application, mac_src: u16, cluster: u16, mut r: Reader, unicast: bool, rsp: &mut Buf) -> Option<()> {
        let me = self.nib.short;
        let proxy = self.routes();
        match cluster {
            NWK_ADDR_REQ | IEEE_ADDR_REQ => {
                let by_ext = cluster == NWK_ADDR_REQ;
                let (ext, short) = if by_ext { (r.u64()?, 0xFFFF) } else { (u64::MAX, r.u16()?) };
                let request_type = r.u8()?;
                let start = r.u8()? as usize;
                let child = self.end_devices().find(|c| if by_ext { c.ext() == ext } else { c.short() == short });
                let found = match child {
                    Some(c) => Some((c.ext(), c.short())),
                    None if (by_ext && ext == self.ext) || (!by_ext && short == me) => Some((self.ext, me)),
                    None => None,
                };
                let (status, ext, short) = match (found, request_type) {
                    (None, _) => (DEVICE_NOT_FOUND, ext, short),
                    (Some((ext, short)), 0) => (SUCCESS, ext, short),
                    (Some(_), 1) => (SUCCESS, self.ext, me),
                    (Some(found), _) if by_ext => (INVALID_REQUEST, found.0, found.1),
                    (Some(_), _) => (INVALID_REQUEST, self.ext, me),
                };
                if status != SUCCESS && !unicast {
                    return None;
                }
                rsp.u8(status);
                rsp.u64(ext);
                rsp.u16(short);
                if status == SUCCESS && request_type == 1 {
                    let count_at = rsp.len();
                    rsp.u8(0);
                    if self.end_devices().next().is_some() {
                        rsp.u8(start as u8);
                        let mut count = 0;
                        for c in self.end_devices().skip(start) {
                            rsp.u16(c.short());
                            count += 1;
                        }
                        rsp.set(count_at, count);
                    }
                }
            }
            NODE_DESC_REQ | POWER_DESC_REQ | ACTIVE_EP_REQ | SIMPLE_DESC_REQ => {
                let about = r.u16()?;
                if about != me {
                    if !unicast {
                        return None;
                    }
                    rsp.u8(DEVICE_NOT_FOUND);
                    rsp.u16(about);
                    if cluster != NODE_DESC_REQ && cluster != POWER_DESC_REQ {
                        rsp.u8(0);
                    }
                    return Some(());
                }
                match cluster {
                    NODE_DESC_REQ => {
                        rsp.u8(SUCCESS);
                        rsp.u16(me);
                        rsp.u8(logical_type(self.role()));
                        rsp.u8(0x40);
                        rsp.u8(self.capability());
                        rsp.u16(self.node.manufacturer_code);
                        rsp.u8(MAX_FRAME as u8);
                        rsp.u16(super::frag::MAX_ASDU as u16);
                        rsp.u16(STACK_REVISION << 9);
                        rsp.u16(super::frag::MAX_ASDU as u16);
                        rsp.u8(0);
                    }
                    POWER_DESC_REQ => {
                        rsp.u8(SUCCESS);
                        rsp.u16(me);
                        rsp.u16(app.power_descriptor(&self.node).encode());
                    }
                    ACTIVE_EP_REQ => {
                        rsp.u8(SUCCESS);
                        rsp.u16(me);
                        rsp.u8(node_endpoints(app, proxy).count() as u8);
                        for e in node_endpoints(app, proxy) {
                            rsp.u8(e.id);
                        }
                    }
                    _ => {
                        let endpoint = r.u8()?;
                        let Some(e) = node_endpoints(app, proxy).find(|e| e.id == endpoint) else {
                            if !unicast {
                                return None;
                            }
                            rsp.u8(if matches!(endpoint, 0x00 | 0xFF) { INVALID_EP } else { NOT_ACTIVE });
                            rsp.u16(me);
                            rsp.u8(0);
                            return Some(());
                        };
                        rsp.u8(SUCCESS);
                        rsp.u16(me);
                        rsp.u8(8 + 2 * (e.in_clusters.len() + e.out_clusters.len()) as u8);
                        rsp.u8(e.id);
                        rsp.u16(e.profile);
                        rsp.u16(e.device_id);
                        rsp.u8(e.device_version);
                        for clusters in [e.in_clusters, e.out_clusters] {
                            rsp.u8(clusters.len() as u8);
                            for c in clusters {
                                rsp.u16(*c);
                            }
                        }
                    }
                }
            }
            MATCH_DESC_REQ => {
                let about = r.u16()?;
                let profile = r.u16()?;
                let count = r.u8()?;
                let asked = r.take(2 * count as usize)?;
                let out_count = r.u8().unwrap_or(0);
                let asked_out = r.take(2 * out_count as usize)?;
                let ours = about == me || nwk::is_broadcast(about);
                let any_of = |asked: &[u8], clusters: &[u16]| asked.as_chunks::<2>().0.iter().any(|c| clusters.contains(&u16::from_le_bytes(*c)));
                let matches = |e: &Endpoint| {
                    ours && (profile == e.profile || profile == PROFILE_WILDCARD) && (any_of(asked, e.in_clusters) || any_of(asked_out, e.out_clusters))
                };
                let matched = node_endpoints(app, proxy).filter(matches).count();
                if matched == 0 && !unicast {
                    return None;
                }
                rsp.u8(SUCCESS);
                rsp.u16(me);
                rsp.u8(matched as u8);
                for e in node_endpoints(app, proxy).filter(matches) {
                    rsp.u8(e.id);
                }
            }
            BIND_REQ | UNBIND_REQ => {
                if !unicast {
                    return None;
                }
                let src_ext = r.u64()?;
                let src_ep = r.u8()?;
                let cluster_id = r.u16()?;
                let entry = match r.u8()? {
                    1 => Binding { used: true, src_ep, cluster: cluster_id, group: true, dst: r.u16()? as u64, dst_ep: 0 },
                    3 => Binding { used: true, src_ep, cluster: cluster_id, group: false, dst: r.u64()?, dst_ep: r.u8()? },
                    _ => {
                        rsp.u8(NOT_SUPPORTED);
                        return Some(());
                    }
                };
                let status = if src_ext != self.ext {
                    NOT_SUPPORTED
                } else if !endpoints(app).any(|e| e.id == src_ep) {
                    INVALID_EP
                } else if cluster == BIND_REQ {
                    match self.binding_add(app, entry) {
                        Some(_) => SUCCESS,
                        None => TABLE_FULL,
                    }
                } else {
                    match self.bindings.iter().position(|b| *b == entry) {
                        Some(i) => {
                            self.bindings[i].used = false;
                            self.tables_dirty = true;
                            self.reports_rebound(app, i);
                            SUCCESS
                        }
                        None => NO_ENTRY,
                    }
                };
                rsp.u8(status);
            }
            MGMT_LQI_REQ => {
                let start = r.u8()? as usize;
                let routers = || self.neighbors.iter().filter(|n| n.used).map(|n| (n.ext, n.short, n.lqi)).chain(self.upstream.routers());
                let neighbors = routers().count();
                let children = self.end_devices().count();
                rsp.u8(SUCCESS);
                rsp.u8((neighbors + children) as u8);
                rsp.u8(start as u8);
                let count_at = rsp.len();
                rsp.u8(0);
                let mut count = 0;
                for index in start..(start + 3).min(neighbors + children) {
                    let (ext, short, device, rx_on, relation, depth, lqi) = if index < neighbors {
                        let (ext, short, lqi) = routers().nth(index)?;
                        let relation = if short == self.nib.parent { 0 } else { 2 };
                        let depth = match (short == 0, short == self.nib.parent) {
                            (true, _) => 0,
                            (false, true) => self.nib.depth.saturating_sub(1),
                            (false, false) => UNKNOWN_DEPTH,
                        };
                        (ext, short, if short == 0 { 0 } else { 1 }, 1, relation, depth, lqi)
                    } else {
                        let c = self.end_devices().nth(index - neighbors)?;
                        (c.ext(), c.short(), 2, if c.sleepy() { 0 } else { 1 }, 1, self.nib.depth + 1, 255)
                    };
                    rsp.u64(self.nib.ext_pan);
                    rsp.u64(ext);
                    rsp.u16(short);
                    rsp.u8(pack(&[(device as u16, 0), (rx_on as u16, 2), (relation as u16, 4)]) as u8);
                    rsp.u8(2);
                    rsp.u8(depth);
                    rsp.u8(lqi);
                    count += 1;
                }
                rsp.set(count_at, count);
            }
            MGMT_RTG_REQ if self.routes() => {
                let start = r.u8()? as usize;
                self.mgmt_rtg(start, rsp);
            }
            MGMT_BIND_REQ => {
                let start = r.u8()? as usize;
                let total = self.bindings.iter().filter(|b| b.used).count();
                rsp.u8(SUCCESS);
                rsp.u8(total as u8);
                rsp.u8(start as u8);
                let count_at = rsp.len();
                rsp.u8(0);
                let mut count = 0;
                for b in self.bindings.iter().filter(|b| b.used).skip(start).take(3) {
                    rsp.u64(self.ext);
                    rsp.u8(b.src_ep);
                    rsp.u16(b.cluster);
                    if b.group {
                        rsp.u8(1);
                        rsp.u16(b.dst as u16);
                    } else {
                        rsp.u8(3);
                        rsp.u64(b.dst);
                        rsp.u8(b.dst_ep);
                    }
                    count += 1;
                }
                rsp.set(count_at, count);
            }
            MGMT_LEAVE_REQ => {
                if !unicast {
                    return None;
                }
                let who = r.u64()?;
                let flags = r.u8().unwrap_or(0);
                if who == 0 || who == self.ext {
                    match self.obeys_leave_from(mac_src) {
                        true => {
                            rsp.u8(SUCCESS);
                            self.leave_after(500, flags & 0x80 != 0);
                        }
                        false => rsp.u8(NOT_AUTHORIZED),
                    }
                } else if let Some(i) = self.child_by_ext(who) {
                    self.dismiss_child(i, pack(&[((flags & 0x80 != 0) as u16, 5), ((flags & 0x40 != 0) as u16, 7)]) as u8);
                    rsp.u8(SUCCESS);
                } else {
                    rsp.u8(UNKNOWN_DEVICE);
                }
            }
            MGMT_PERMIT_JOINING_REQ if !self.routes() => {
                if !unicast {
                    return None;
                }
                rsp.u8(INVALID_REQUEST);
            }
            MGMT_PERMIT_JOINING_REQ => {
                let seconds = r.u8()?.min(0xFE);
                let now = self.hal.now_ms();
                self.permit_join_until(match seconds {
                    0 => None,
                    s => Some(now.wrapping_add(s as u32 * 1000)),
                });
                if !unicast {
                    return None;
                }
                rsp.u8(SUCCESS);
            }
            MGMT_NWK_UPDATE_REQ => {
                let channels = r.u32()?;
                let duration = r.u8()?;
                match duration {
                    0xFE => {
                        let update_id = r.u8()?;
                        let channel = channels.trailing_zeros() as u8;
                        if (11..=26).contains(&channel) {
                            self.nib.update_id = update_id;
                            let now = self.hal.now_ms();
                            self.channel_at = Some((now.wrapping_add(9_000), channel));
                        }
                        return None;
                    }
                    0xFF => {
                        self.nib.update_id = r.u8()?;
                        self.manager = r.u16()?;
                        return None;
                    }
                    _ => {
                        if !unicast {
                            return None;
                        }
                        if !self.routes() {
                            rsp.u8(NOT_SUPPORTED);
                            return Some(());
                        }
                        let (status, mask) = if duration <= 5 { (SUCCESS, 0x07FF_F800) } else { (INVALID_REQUEST, 0) };
                        let channels = channels & mask;
                        rsp.u8(status);
                        rsp.u32(channels);
                        rsp.u16(self.stats.tx as u16);
                        rsp.u16(self.stats.tx_failed as u16);
                        rsp.u8(channels.count_ones() as u8);
                        for channel in 11..=26u8 {
                            if channels & (1 << channel) != 0 {
                                let energy = self.hal.energy_detect(channel);
                                rsp.u8(energy);
                            }
                        }
                        self.hal.set_channel(self.nib.channel);
                    }
                }
            }
            _ => {
                if !unicast {
                    return None;
                }
                rsp.u8(NOT_SUPPORTED);
            }
        }
        Some(())
    }

    fn on_zdo_response(&mut self, src: u16, cluster: u16, mut r: Reader) -> Option<()> {
        let status = r.u8()?;
        match cluster & !RESPONSE {
            MATCH_DESC_REQ if status == SUCCESS => {
                r.skip(2)?;
                if r.u8()? >= 1 {
                    let endpoint = r.u8()?;
                    self.ota_server_found(src, endpoint);
                }
            }
            NODE_DESC_REQ if self.tclk_step == 2 => {
                if status != SUCCESS || r.u16()? != 0x0000 {
                    return None;
                }
                r.skip(8)?;
                let revision = r.u16()? >> 9;
                if revision >= 21 {
                    self.tclk_advance(3);
                } else {
                    self.nib.tclk_state = 3;
                    self.store_network();
                    self.tclk_step = 0;
                    self.steering_done();
                }
            }
            NWK_ADDR_REQ if status == SUCCESS => {
                let ext = r.u64()?;
                let short = r.u16()?;
                self.learn_address(ext, short);
            }
            PARENT_ANNCE if status == SUCCESS => {
                for _ in 0..r.u8()? {
                    let ext = r.u64()?;
                    if let Some(i) = self.child_by_ext(ext) {
                        if !self.child_alive(i) {
                            self.remove_child(i);
                        }
                    }
                }
            }
            _ => {}
        }
        Some(())
    }

    fn on_parent_announce(&mut self, src: u16, seq: u8, mut r: Reader) -> Option<()> {
        let mut rsp = Buf::new();
        let mut count = 0;
        let n = r.u8()?;
        if r.remaining() < n as usize * 8 {
            return None;
        }
        for k in 0..n {
            let ext = r.u64()?;
            if let Some(i) = self.child_by_ext(ext) {
                if self.child_alive(i) {
                    if count == 0 {
                        rsp = Buf::new();
                        rsp.u8(seq);
                        rsp.u8(SUCCESS);
                        rsp.u8(0);
                    }
                    rsp.u64(ext);
                    count += 1;
                }
            }
            if count != 0 && (count == PARENT_ANNCE_RSP_CHILDREN || k + 1 == n) {
                rsp.set(2, count as u8);
                self.aps_data(src, 0, PARENT_ANNCE_RSP, PROFILE_ZDO, 0, rsp.as_slice());
                count = 0;
            }
        }
        Some(())
    }

    pub(crate) fn next_zdo_seq(&mut self) -> u8 {
        self.zdo_seq = self.zdo_seq.wrapping_add(1);
        self.zdo_seq
    }

    pub(crate) fn device_announce(&mut self) {
        let mut p = Buf::new();
        p.u8(self.next_zdo_seq());
        p.u16(self.nib.short);
        p.u64(self.ext);
        p.u8(self.capability());
        self.aps_data(nwk::BROADCAST_RX_ON, 0, DEVICE_ANNCE, PROFILE_ZDO, 0, p.as_slice());
    }

    pub(crate) fn zdo_permit_joining_request(&mut self, seconds: u8) {
        let seq = self.next_zdo_seq();
        self.aps_data(nwk::BROADCAST_ROUTERS, 0, MGMT_PERMIT_JOINING_REQ, PROFILE_ZDO, 0, &[seq, seconds, 0x01]);
    }

    pub(crate) fn zdo_node_desc_request(&mut self) {
        let seq = self.next_zdo_seq();
        self.aps_data(0x0000, 0, NODE_DESC_REQ, PROFILE_ZDO, 0, &[seq, 0x00, 0x00]);
    }

    pub(crate) fn zdo_nwk_addr_request(&mut self, ext: u64) {
        let mut p = Buf::new();
        p.u8(self.next_zdo_seq());
        p.u64(ext);
        p.u8(0);
        p.u8(0);
        self.aps_data(nwk::BROADCAST_RX_ON, 0, NWK_ADDR_REQ, PROFILE_ZDO, 0, p.as_slice());
    }

    pub(crate) fn binding_add(&mut self, app: &mut impl Application, entry: Binding) -> Option<bool> {
        if self.bindings.contains(&entry) {
            return Some(false);
        }
        let i = self.bindings.iter().position(|b| !b.used)?;
        self.bindings[i] = entry;
        self.tables_dirty = true;
        self.reports_rebound(app, i);
        Some(true)
    }

    pub(crate) fn learn_address(&mut self, ext: u64, short: u16) {
        if let Some(e) = self.addr_map.iter_mut().find(|e| e.0 == ext) {
            e.1 = short;
            return;
        }
        let i = self.addr_next as usize % self.addr_map.len();
        self.addr_map[i] = (ext, short);
        self.addr_next = self.addr_next.wrapping_add(1);
    }

    pub(crate) fn resolve(&self, ext: u64) -> Option<u16> {
        if ext == self.nib.tc_ext {
            return Some(0x0000);
        }
        if let Some(n) = self.neighbors.iter().find(|n| n.used && n.ext == ext) {
            return Some(n.short);
        }
        if let Some(short) = self.upstream.short_of(ext) {
            return Some(short);
        }
        self.addr_map.iter().find(|e| e.0 == ext && e.1 != 0xFFFF).map(|e| e.1)
    }
}

#[cfg(test)]
mod tests;
