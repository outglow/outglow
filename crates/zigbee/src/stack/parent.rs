use super::aps::{aps_key, CMD_TRANSPORT_KEY, KEY_NETWORK, PROFILE_ZDO};
use super::nv::{digest, Blob, ITEM_MAX};
use super::zdo::PARENT_ANNCE;
use super::{Core, CHILDREN, INDIRECT, INDIRECT_PER_CHILD, PENDING_SHORTS};
use crate::aes::Aes128;
use crate::crypto;
use crate::hal::{Hal, NvItem};
use crate::mac::{self, Addr, CAP_FFD, CAP_RX_ON};
use crate::nwk::{self, Header};
use crate::util::{due, elapsed, pack, Buf, Reader};

const CAP_ROUTER: u8 = 0x0A;
const CMD_UPDATE_DEVICE: u8 = 0x06;
pub(crate) const PARENT_ANNCE_BASE_MS: u32 = 10_000;
pub(crate) const PARENT_ANNCE_JITTER_MS: u32 = 10_000;
pub(crate) const PARENT_ANNCE_CHILDREN: usize = (super::aps::SINGLE_MAX - 2) / 8;

const CHILDREN_VERSION: u8 = 1;
const CHILDREN_PER_ITEM: usize = 13;
const _: () = assert!(CHILDREN_PER_ITEM == (ITEM_MAX - 1) / 12, "children of 12 bytes after the version byte");
const _: () = assert!(CHILDREN <= 3 * CHILDREN_PER_ITEM, "three items (NvItem::children) hold the child table");
const CHILDREN_PARTS: usize = CHILDREN.div_ceil(CHILDREN_PER_ITEM);
const NO_CHILDREN: u32 = digest(&[CHILDREN_VERSION]);
pub(crate) const CHILD_ADDRESSES: core::ops::Range<u16> = 0x0001..0xFFF8;

const INDIRECT_MS: u32 = super::aps::PERSISTENCE_MS;
const DEFAULT_TIMEOUT: u8 = 8;
const UNAUTHENTICATED_MS: u32 = 30_000;
const ROUTER_CHILD_MS: u32 = (super::AGE_LIMIT as u32 + 1) * super::routing::LINK_STATUS_MS;
const _: () = assert!((1u32 << 14) * 60_000 < super::MAX_SLEEP_MS && ROUTER_CHILD_MS < super::MAX_SLEEP_MS, "the longest silence of a child is a deadline the stack sees");

const KEY_DELAY_MS: u32 = 50;

const STATUS_AT_CAPACITY: u8 = 0x01;
const STATUS_ACCESS_DENIED: u8 = 0x02;

const UPDATE_DEVICE_SECURED_REJOIN: u8 = 0x00;
const UPDATE_DEVICE_JOINED: u8 = 0x01;
const UPDATE_DEVICE_TC_REJOIN: u8 = 0x03;
const UPDATE_DEVICE_LEFT: u8 = 0x02;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Child {
    pub used: bool,
    pub ext: u64,
    pub short: u16,
    pub capability: u8,
    pub joined: bool,
    pub timeout: u8,
    pub fc_next: u32,
    pub fc_seq: u8,
    pub heard: u32,
    pub heard_up: bool,
    pub polled_at: u32,
    pub poll_ms: u32,
    pub more: bool,
}

impl Child {
    pub(crate) const EMPTY: Child =
        Child {
        used: false,
        ext: 0,
        short: 0xFFFF,
        capability: 0,
        joined: false,
        timeout: DEFAULT_TIMEOUT,
        fc_next: 0,
        fc_seq: 0,
        heard: 0,
        heard_up: false,
        polled_at: 0,
        poll_ms: 0,
        more: false,
    };

    pub(crate) fn hear(&mut self, now: u32) {
        (self.heard, self.heard_up) = (now, true);
    }

    pub(crate) fn sleepy(&self) -> bool {
        self.capability & CAP_RX_ON == 0
    }

    pub(crate) fn ext(&self) -> u64 {
        self.ext
    }

    pub(crate) fn short(&self) -> u16 {
        self.short
    }

    fn timeout_ms(&self) -> u32 {
        match (self.capability & CAP_FFD, self.timeout) {
            (CAP_FFD, _) => ROUTER_CHILD_MS,
            (_, n) => super::timeout::timeout_ms(n),
        }
    }

    #[inline(always)]
    fn silence_ms(&self) -> u32 {
        if self.joined {
            self.timeout_ms()
        } else {
            UNAUTHENTICATED_MS
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Indirect {
    pub used: bool,
    pub ext: bool,
    pub addr: u64,
    pub frame: Buf,
    pub expires: u32,
    pub association: bool,
    pub broadcast: bool,
    pub due: u32,
}

impl Indirect {
    pub(crate) const EMPTY: Indirect =
        Indirect { used: false, ext: false, addr: 0, frame: Buf::new(), expires: 0, association: false, broadcast: false, due: 0 };
}

#[derive(Debug)]
pub(crate) struct Parent {
    pub(crate) children: [Child; CHILDREN],
    pub(crate) children_stored: [u32; CHILDREN_PARTS],
    pub(crate) polled: [u16; CHILDREN],
    pub(crate) indirect: [Indirect; INDIRECT],
    pub(crate) permit_until: Option<u32>,
    pub(crate) key_due: Option<(u32, u64)>,
    pub(crate) annce_at: Option<u32>,
    pub(crate) annce_from: usize,
    pub(crate) allow_children: bool,
    pub(crate) unpublished: bool,
}

impl Parent {
    #[inline(always)]
    pub(crate) fn new() -> Self {
        Parent {
            children: [Child::EMPTY; CHILDREN],
            children_stored: [NO_CHILDREN; CHILDREN_PARTS],
            polled: [0; CHILDREN],
            indirect: [Indirect::EMPTY; INDIRECT],
            permit_until: None,
            key_due: None,
            annce_at: None,
            annce_from: 0,
            allow_children: true,
            unpublished: false,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.children_stored = [NO_CHILDREN; CHILDREN_PARTS];
        self.allow_children = true;
        self.children = [Child::EMPTY; CHILDREN];
        self.indirect = [Indirect::EMPTY; INDIRECT];
        self.permit_until = None;
    }
}

const _: () = assert!(CHILDREN <= 32);

const MAC_SEQ: usize = 2;
const MAC_DST: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Child(usize),
    Other(bool, u64),
    Broadcasts,
}

impl<H: Hal> Core<H> {
    pub fn child_count(&self) -> usize {
        self.parent.children.iter().filter(|c| c.used && c.joined).count()
    }

    pub fn allows_children(&self) -> bool {
        self.parent.allow_children
    }

    pub(crate) fn set_allow_children(&mut self, allow: bool) {
        self.parent.allow_children = allow;
    }

    pub(crate) fn children_unpublished(&self) -> bool {
        self.parent.unpublished
    }

    pub(crate) fn children_to_publish(&mut self) {
        self.parent.unpublished = true;
    }

    pub(crate) fn children_published(&mut self) -> bool {
        core::mem::take(&mut self.parent.unpublished)
    }

    pub(crate) fn permit_join_until(&mut self, until: Option<u32>) {
        self.parent.permit_until = until;
    }

    pub(crate) fn child_sleepy(&self, short: u16) -> bool {
        self.child_index(short).is_some_and(|i| self.parent.children[i].sleepy())
    }

    pub(crate) fn child_joined(&self, short: u16) -> bool {
        self.child_index(short).is_some_and(|i| self.parent.children[i].joined)
    }

    pub(crate) fn child_ext(&self, short: u16) -> Option<u64> {
        self.child_index(short).map(|i| self.parent.children[i].ext)
    }

    pub(crate) fn end_device_ext(&self, short: u16) -> Option<u64> {
        self.end_device_child(short).map(|i| self.parent.children[i].ext)
    }

    pub(crate) fn router_child(&self, short: u16) -> Option<usize> {
        self.child_index(short).filter(|&i| self.parent.children[i].capability & CAP_FFD != 0)
    }

    pub(crate) fn child_frame_counter(&self, ext: u64) -> Option<(u8, u32)> {
        self.child_by_ext(ext).map(|i| (self.parent.children[i].fc_seq, self.parent.children[i].fc_next))
    }

    pub(crate) fn child_heard(&mut self, ext: u64, counter: u32, key_seq: u8, lqi: u8) -> Option<u8> {
        let Some(i) = self.child_by_ext(ext) else {
            return Some(0);
        };
        self.parent.children[i].fc_next = counter.wrapping_add(1);
        self.parent.children[i].fc_seq = key_seq;
        let now = self.hal.now_ms();
        self.parent.children[i].hear(now);
        if !self.parent.children[i].joined {
            self.parent.children[i].joined = true;
            self.store_children();
        }
        if self.parent.children[i].capability & CAP_FFD == 0 {
            return None;
        }
        Some(nwk::cost_from_lqi(lqi))
    }

    pub(crate) fn children_forget_counters(&mut self, seq: u8) {
        for c in self.parent.children.iter_mut().filter(|c| c.fc_seq == seq) {
            c.fc_next = 0;
        }
    }

    pub(crate) fn child_announced(&mut self, short: u16, ext: u64) {
        if let Some(i) = self.child_by_ext(ext) {
            if self.parent.children[i].short != short {
                self.remove_child(i);
            }
        }
    }

    pub(crate) fn parent_annce_resume(&mut self, now: u32) {
        if self.parent.children.iter().any(|c| c.used && c.capability & CAP_FFD == 0) {
            self.parent.annce_from = 0;
            self.parent.annce_at = Some(now.wrapping_add(PARENT_ANNCE_BASE_MS + self.hal.random() % PARENT_ANNCE_JITTER_MS));
        }
    }

    pub(crate) fn parent_annce_timer(&mut self, now: u32) {
        if let Some(at) = self.parent.annce_at {
            if due(now, at) {
                self.parent.annce_at = None;
                self.parent_announce();
            }
        }
    }

    pub(crate) fn child_address_conflict(&mut self, i: usize, short: u16) {
        let c = self.parent.children[i];
        if c.capability & CAP_FFD == 0 {
            let new = self.new_address();
            let mut rh = self.new_header(nwk::FRAME_CMD, short, 1);
            rh.dst_ext = Some(c.ext);
            let s = new.to_le_bytes();
            self.transmit_nwk(short, &rh, &[nwk::CMD_REJOIN_RESPONSE, s[0], s[1], 0x00]);
            self.parent.children[i].short = new;
            self.store_children();
        }
    }

    pub(crate) fn on_orphan(&mut self, ext: u64) {
        if let Some(i) = self.child_by_ext(ext) {
            let short = self.parent.children[i].short;
            let mut f = Buf::new();
            mac::Header {
                frame_type: mac::FRAME_CMD,
                security: false,
                pending: false,
                ack_request: true,
                seq: self.next_mac_seq(),
                dst_pan: 0xFFFF,
                dst: Addr::Ext(ext),
                src_pan: self.nib.pan,
                src: Addr::Ext(self.ext),
            }
            .write(&mut f);
            f.u8(mac::CMD_REALIGNMENT);
            f.u16(self.nib.pan);
            f.u16(self.nib.short);
            f.u8(self.nib.channel);
            f.u16(short);
            self.mac_transmit(f.as_slice());
            let now = self.hal.now_ms();
            self.parent.children[i].hear(now);
        }
    }

    pub(crate) fn end_devices(&self) -> impl Iterator<Item = &Child> {
        self.parent.children.iter().filter(|c| c.used && c.joined && c.capability & CAP_FFD == 0)
    }

    pub(crate) fn child_alive(&self, i: usize) -> bool {
        self.parent.children[i].heard_up
    }

    pub(crate) fn parent_announce(&mut self) {
        let mut p = Buf::new();
        p.u8(self.next_zdo_seq());
        let count_at = p.len();
        p.u8(0);
        let mut count = 0;
        let from = self.parent.annce_from;
        self.parent.annce_from = 0;
        for i in from..self.parent.children.len() {
            let c = self.parent.children[i];
            if c.used && c.capability & CAP_FFD == 0 && !self.child_alive(i) {
                if count == PARENT_ANNCE_CHILDREN {
                    self.parent.annce_from = i;
                    let now = self.hal.now_ms();
                    let wait = PARENT_ANNCE_BASE_MS + self.hal.random() % PARENT_ANNCE_JITTER_MS;
                    self.parent.annce_at = Some(now.wrapping_add(wait));
                    break;
                }
                p.u64(c.ext);
                count += 1;
            }
        }
        if count == 0 {
            return;
        }
        p.set(count_at, count as u8);
        self.aps_data(nwk::BROADCAST_ROUTERS, 0, PARENT_ANNCE, PROFILE_ZDO, 0, p.as_slice());
    }

    pub(crate) fn store_children(&mut self) {
        for k in 0..CHILDREN_PARTS {
            let mut b = Blob::new();
            b.u8(CHILDREN_VERSION);
            let part = &self.parent.children[k * CHILDREN_PER_ITEM..((k + 1) * CHILDREN_PER_ITEM).min(CHILDREN)];
            for c in part.iter().filter(|c| c.used && c.joined) {
                b.u64(c.ext);
                b.u16(c.short);
                b.u8(c.capability);
                b.u8(c.timeout);
            }
            let d = digest(b.slice());
            if d != self.parent.children_stored[k] {
                self.nv_put(NvItem::children(k), b.slice());
                self.parent.children_stored[k] = d;
            }
        }
    }

    pub(crate) fn load_children(&mut self, now: u32) {
        self.parent.unpublished = true;
        if !self.routes() {
            return;
        }
        for k in 0..CHILDREN_PARTS {
            let mut raw = [0u8; ITEM_MAX];
            let Some(len) = self.hal.nv_load(NvItem::children(k).into(), &mut raw) else {
                continue;
            };
            let len = len.min(ITEM_MAX);
            self.parent.children_stored[k] = digest(&raw[..len]);
            let mut r = Reader::new(&raw[..len]);
            if r.u8() != Some(CHILDREN_VERSION) {
                continue;
            }
            let never = self.never_a_child();
            let part = &mut self.parent.children[k * CHILDREN_PER_ITEM..((k + 1) * CHILDREN_PER_ITEM).min(CHILDREN)];
            for slot in part.iter_mut() {
                let (Some(ext), Some(short), Some(capability), Some(timeout)) = (r.u64(), r.u16(), r.u8(), r.u8()) else {
                    break;
                };
                let used = CHILD_ADDRESSES.contains(&short) && !never.contains(&ext);
                *slot = Child { used, ext, short, capability, joined: true, timeout, heard: now, ..Child::EMPTY };
            }
        }
    }

    pub(crate) fn permit_open(&mut self) -> bool {
        match self.parent.permit_until {
            Some(until) => {
                let now = self.hal.now_ms();
                if due(now, until) {
                    self.parent.permit_until = None;
                    false
                } else {
                    true
                }
            }
            None => false,
        }
    }

    pub(crate) fn child_index(&self, short: u16) -> Option<usize> {
        self.parent.children.iter().position(|c| c.used && c.short == short)
    }

    pub(crate) fn child_by_ext(&self, ext: u64) -> Option<usize> {
        self.parent.children.iter().position(|c| c.used && c.ext == ext)
    }

    pub(crate) fn end_device_child(&self, short: u16) -> Option<usize> {
        self.child_index(short).filter(|&i| self.parent.children[i].capability & CAP_FFD == 0)
    }

    pub(crate) fn has_child_room(&self) -> bool {
        self.parent.children.iter().any(|c| !c.used)
    }

    pub(crate) fn has_end_device_room(&self) -> bool {
        self.parent.allow_children && self.has_child_room()
    }

    pub(crate) fn never_a_child(&self) -> [u64; 2] {
        [self.ext, self.nib.tc_ext]
    }

    pub(crate) fn rejoin_request_sound(&self, h: &Header, mac_src: u16, mac_unicast: bool) -> bool {
        mac_unicast && h.dst == self.nib.short && mac_src == h.src && h.src != 0 && h.src_ext.is_some_and(|e| !self.never_a_child().contains(&e))
    }

    pub(crate) fn on_association_request(&mut self, ext: u64, capability: u8) {
        if self.never_a_child().contains(&ext) {
            return;
        }
        let now = self.hal.now_ms();
        let known = self.child_by_ext(ext);
        let mut slot = known.or_else(|| self.parent.children.iter().position(|c| !c.used));
        if known.is_none() && capability & CAP_FFD == 0 && !self.parent.allow_children {
            slot = None;
        }
        let (short, status) = match (self.permit_open(), slot) {
            (true, Some(i)) => {
                let known = if self.parent.children[i].used {
                    Some((self.parent.children[i].short, self.parent.children[i].capability))
                } else {
                    self.neighbor_by_ext(ext).map(|n| (self.neighbors[n].short, CAP_FFD))
                };
                let short = match known {
                    Some((short, was)) if (was ^ capability) & CAP_FFD == 0 => short,
                    _ => self.new_address(),
                };
                self.parent.children[i] =
                    Child { used: true, ext, short, capability, heard: now, heard_up: true, ..Child::EMPTY };
                self.diag.add(super::diag::k::JOIN_INDICATION); crate::fwlog!(self.hal, child_joined(0, capability & CAP_FFD != 0, short));
                (short, 0x00)
            }
            (true, None) => (0xFFFF, STATUS_AT_CAPACITY),
            (false, _) => (0xFFFF, STATUS_ACCESS_DENIED),
        };
        let mut f = Buf::new();
        mac::Header {
            frame_type: mac::FRAME_CMD,
            security: false,
            pending: false,
            ack_request: true,
            seq: self.next_mac_seq(),
            dst_pan: self.nib.pan,
            dst: Addr::Ext(ext),
            src_pan: self.nib.pan,
            src: Addr::Ext(self.ext),
        }
        .write(&mut f);
        f.u8(mac::CMD_ASSOC_RSP);
        f.u16(short);
        f.u8(status);
        self.indirect_put(true, ext, &f, status == 0);
    }

    fn indirect_child(&self, ext: bool, addr: u64) -> Option<usize> {
        if ext {
            self.child_by_ext(addr)
        } else {
            self.child_index(addr as u16)
        }
    }

    fn owner(&self, e: &Indirect) -> Owner {
        if e.broadcast {
            return Owner::Broadcasts;
        }
        match self.indirect_child(e.ext, e.addr) {
            Some(i) => Owner::Child(i),
            None => Owner::Other(e.ext, e.addr),
        }
    }

    fn indirect_expire(&mut self, now: u32) {
        for e in self.parent.indirect.iter_mut() {
            if e.used && due(now, e.expires) {
                e.used = false;
                self.stats.indirect_expired = self.stats.indirect_expired.wrapping_add(1);
                self.diag.add(super::diag::k::INDIRECT_EXPIRED);
            }
        }
    }

    fn too_late(&self, owner: Owner, expires: u32) -> Option<u32> {
        let Owner::Child(c) = owner else { return None };
        let c = &self.parent.children[c];
        let next = c.polled_at.wrapping_add(c.poll_ms);
        let late = next.wrapping_sub(expires);
        (c.poll_ms != 0 && late != 0 && late < 0x8000_0000).then_some(late)
    }

    fn indirect_slot(&mut self, owner: Owner) -> Option<usize> {
        let now = self.hal.now_ms();
        self.indirect_expire(now);
        let mut count = [0u8; INDIRECT];
        let mut oldest = [0usize; INDIRECT];
        let mut owners = [Owner::Broadcasts; INDIRECT];
        for (i, e) in self.parent.indirect.iter().enumerate().filter(|(_, e)| e.used) {
            owners[i] = self.owner(e);
        }
        for i in 0..INDIRECT {
            oldest[i] = i;
            if !self.parent.indirect[i].used {
                continue;
            }
            for j in 0..INDIRECT {
                if self.parent.indirect[j].used && owners[j] == owners[i] {
                    count[i] += 1;
                    if self.parent.indirect[j].expires.wrapping_sub(now) < self.parent.indirect[oldest[i]].expires.wrapping_sub(now) {
                        oldest[i] = j;
                    }
                }
            }
        }
        let mine = (0..INDIRECT).find(|&i| self.parent.indirect[i].used && owners[i] == owner);
        let slot = match mine {
            Some(i) if count[i] as usize >= INDIRECT_PER_CHILD => Some(oldest[i]),
            _ => match self.parent.indirect.iter().position(|e| !e.used) {
                Some(free) => return Some(free),
                None => {
                    let mut latest: Option<(usize, u32)> = None;
                    for (i, e) in self.parent.indirect.iter().enumerate() {
                        if let Some(late) = self.too_late(owners[i], e.expires) {
                            if latest.is_none_or(|(_, l)| late > l) {
                                latest = Some((i, late));
                            }
                        }
                    }
                    let own = self.too_late(owner, now.wrapping_add(INDIRECT_MS));
                    match (latest, own) {
                        (Some((i, late)), own) if own.is_none_or(|o| late > o) => Some(i),
                        (_, Some(_)) => None,
                        _ => {
                            let fullest = (0..INDIRECT).fold(0, |b, i| if count[i] > count[b] { i } else { b });
                            Some(oldest[fullest])
                        }
                    }
                }
            },
        };
        self.stats.indirect_dropped = self.stats.indirect_dropped.wrapping_add(1);
        self.diag.add(super::diag::k::INDIRECT_DROPPED);
        self.diag.add(super::diag::k::BUFFER_ALLOCATE_FAILURES);
        slot
    }

    fn indirect_put(&mut self, ext: bool, addr: u64, frame: &Buf, association: bool) {
        let owner = match self.indirect_child(ext, addr) {
            Some(i) => Owner::Child(i),
            None => Owner::Other(ext, addr),
        };
        let Some(slot) = self.indirect_slot(owner) else { return };
        let now = self.hal.now_ms();
        self.parent.indirect[slot] = Indirect {
            used: true,
            ext,
            addr,
            frame: *frame,
            expires: now.wrapping_add(INDIRECT_MS),
            association,
            broadcast: false,
            due: 0,
        };
        self.publish_pending();
    }

    fn publish_pending(&mut self) {
        let mut shorts = [0u16; PENDING_SHORTS];
        let mut exts = [0u64; INDIRECT];
        let (mut ns, mut ne) = (0, 0);
        let mut add_short = |s: u16| {
            if !shorts[..ns].contains(&s) {
                shorts[ns] = s;
                ns += 1;
            }
        };
        for e in self.parent.indirect.iter().filter(|e| e.used) {
            if e.broadcast {
                for (i, c) in self.parent.children.iter().enumerate() {
                    if e.due & 1 << i != 0 {
                        add_short(c.short);
                    }
                }
                continue;
            }
            let (short, ext) = match self.indirect_child(e.ext, e.addr) {
                Some(i) => (Some(self.parent.children[i].short), Some(self.parent.children[i].ext)),
                None if e.ext => (None, Some(e.addr)),
                None => (Some(e.addr as u16), None),
            };
            if let Some(s) = short {
                add_short(s);
            }
            if let Some(x) = ext.filter(|x| !exts[..ne].contains(x)) {
                exts[ne] = x;
                ne += 1;
            }
        }
        self.hal.indirect_pending(&shorts[..ns], &exts[..ne]);
        let held = self.parent.indirect.iter().filter(|e| e.used).count() as u32;
        self.diag.peak(super::diag::k::INDIRECT_PEAK, held);
    }

    pub(crate) fn on_data_request(&mut self, src: Addr) {
        let now = self.hal.now_ms();
        let child = match src {
            Addr::Short(s) => self.child_index(s),
            Addr::Ext(e) => self.child_by_ext(e),
            Addr::None => None,
        };
        if let Some(i) = child {
            let c = &mut self.parent.children[i];
            c.hear(now);
            if c.polled_at != 0 && !c.more {
                c.poll_ms = now.wrapping_sub(c.polled_at).max(1);
            }
            c.polled_at = now;
            c.more = false;
        } else if let Addr::Short(short) = src {
            let router = self.neighbor_index(short).is_some_and(|i| self.neighbors[i].age < super::AGE_LIMIT);
            if !router {
                self.tell_to_rejoin(short, true);
            }
        }
        let matches = |e: &Indirect| -> bool {
            if !e.used {
                return false;
            }
            if e.broadcast {
                return child.is_some_and(|i| e.due & 1 << i != 0);
            }
            let direct = match src {
                Addr::Short(s) => !e.ext && e.addr == s as u64,
                Addr::Ext(x) => e.ext && e.addr == x,
                Addr::None => false,
            };
            direct
                || child.is_some_and(|i| {
                    let c = &self.parent.children[i];
                    if e.ext {
                        e.addr == c.ext
                    } else {
                        e.addr == c.short as u64
                    }
                })
        };
        let waiting = self.parent.indirect.iter().filter(|e| matches(e) && !due(now, e.expires)).count();
        let mut first: Option<usize> = None;
        for (i, e) in self.parent.indirect.iter().enumerate() {
            if matches(e) && !due(now, e.expires) && first.is_none_or(|f| e.expires.wrapping_sub(now) < self.parent.indirect[f].expires.wrapping_sub(now)) {
                first = Some(i);
            }
        }
        if let Some(i) = first {
            let mut frame = self.parent.indirect[i].frame;
            let (broadcast, association, addr) = (self.parent.indirect[i].broadcast, self.parent.indirect[i].association, self.parent.indirect[i].addr);
            if waiting > 1 {
                let fc0 = frame.get(0);
                frame.set(0, pack(&[(fc0, 0), (0x10, 0)]));
            }
            let to = child.filter(|_| broadcast);
            if let Some(c) = to {
                let [lo, hi] = self.parent.children[c].short.to_le_bytes();
                frame.set(MAC_SEQ, self.next_mac_seq());
                frame.set(MAC_DST, lo);
                frame.set(MAC_DST + 1, hi);
            }
            if self.mac_transmit(frame.as_slice()).delivered() {
                let e = &mut self.parent.indirect[i];
                match to {
                    Some(c) => {
                        e.due &= !(1 << c);
                        e.used = e.due != 0;
                    }
                    None => e.used = false,
                }
                if let (true, Some(c)) = (association, self.child_by_ext(addr)) {
                    self.update_device(c, UPDATE_DEVICE_JOINED);
                }
                if let (Some(c), true) = (child, waiting > 1) {
                    self.parent.children[c].more = true;
                }
            }
        }
        self.indirect_expire(now);
        self.publish_pending();
    }

    pub(crate) fn tell_to_rejoin(&mut self, short: u16, polling: bool) {
        if short >= 0xFFF8 {
            return;
        }
        let mut h = self.new_header(nwk::FRAME_CMD, short, 1);
        h.dst_ext = None;
        let leave = [nwk::CMD_LEAVE, 0x60];
        if !polling {
            self.transmit_nwk(short, &h, &leave);
            return;
        }
        let now = self.hal.now_ms();
        let waiting = |e: &Indirect| e.used && !due(now, e.expires);
        if self.parent.indirect.iter().any(|e| waiting(e) && !e.ext && self.child_index(e.addr as u16).is_none()) {
            return;
        }
        if self.parent.indirect.iter().all(waiting) {
            return;
        }
        let f = self.nwk_frame(short, &h, &leave);
        if f.ok() {
            self.indirect_put(false, short as u64, &f, false);
        }
    }

    fn update_device(&mut self, i: usize, status: u8) {
        let ext = self.parent.children[i].ext;
        if self.nib.tc_ext == super::NO_TRUST_CENTER {
            if matches!(status, UPDATE_DEVICE_JOINED | UPDATE_DEVICE_TC_REJOIN) {
                let now = self.hal.now_ms();
                self.parent.key_due = Some((now.wrapping_add(KEY_DELAY_MS), ext));
            }
            return;
        }
        let mut p = Buf::new();
        p.u8(CMD_UPDATE_DEVICE);
        p.u64(ext);
        p.u16(self.parent.children[i].short);
        p.u8(status);
        self.aps_command(p.as_slice(), true);
        if self.nib.tclk == super::DEFAULT_TCLK {
            self.aps_command(p.as_slice(), false);
        }
    }

    pub(crate) fn distribute_key(&mut self, short: u16, ext: u64) {
        let mut body = Buf::new();
        body.u8(CMD_TRANSPORT_KEY);
        body.u8(KEY_NETWORK);
        body.bytes(&self.nib.key);
        body.u8(self.nib.key_seq);
        body.u64(ext);
        body.u64(super::NO_TRUST_CENTER);
        let key = aps_key(&super::DISTRIBUTED_LINK_KEY, 2).unwrap_or([0; 16]);
        let Some(counter) = self.next_aps_fc() else {
            return;
        };
        self.aps_counter = self.aps_counter.wrapping_add(1);
        let mut f = Buf::new();
        f.u8(0x21);
        f.u8(self.aps_counter);
        let aux_at = f.len();
        f.u8(0x35);
        f.u32(counter);
        f.u64(self.ext);
        let body_at = f.len();
        f.bytes(body.as_slice());
        f.bytes(&[0; crypto::MIC_LEN]);
        let nonce = nwk::nonce(self.ext, counter, 0x35);
        let (head, tail) = f.as_mut_slice().split_at_mut(body_at);
        let _ = crypto::ccm_encrypt(&Aes128::with_engine(&key, H::AES), &nonce, head, tail, body.len());
        f.set(aux_at, 0x30);
        let seq = self.next_nwk_seq();
        let mut h = nwk::Header::new(nwk::FRAME_DATA, short, self.nib.short, 1, seq);
        h.security = false;
        self.transmit_nwk(short, &h, f.as_slice());
    }

    pub(crate) fn on_tunnel(&mut self, ext: u64, inner: &[u8]) {
        let Some(i) = self.child_by_ext(ext) else {
            return;
        };
        let short = self.parent.children[i].short;
        let seq = self.next_nwk_seq();
        let mut h = Header::new(nwk::FRAME_DATA, short, self.nib.short, 1, seq);
        h.security = false;
        self.transmit_nwk(short, &h, inner);
    }

    pub(crate) fn on_rejoin_request(&mut self, h: &Header, mac_src: u16, p: &[u8], secured: bool) {
        let (Some(ext), Some(&capability)) = (h.src_ext, p.get(1)) else {
            return;
        };
        if !secured && self.nib.tc_ext == super::NO_TRUST_CENTER {
            self.rejoin_refuse(h, mac_src, ext, capability, secured, STATUS_ACCESS_DENIED);
            return;
        }
        let known = self.child_by_ext(ext);
        let neighbor = self.neighbor_by_ext(ext);
        if !secured {
            let kind = CAP_ROUTER;
            let current = |n: &super::Neighbor| n.fc_next != 0 && n.fc_seq == self.nib.key_seq;
            let differs = capability & kind == CAP_FFD
                || match (known, neighbor) {
                    (Some(i), _) => self.parent.children[i].short != h.src || (self.parent.children[i].capability ^ capability) & kind != 0,
                    (None, Some(n)) => self.neighbors[n].short != h.src || capability & CAP_FFD == 0 || current(&self.neighbors[n]),
                    (None, None) => false,
                };
            if differs {
                self.rejoin_refuse(h, mac_src, ext, capability, secured, STATUS_ACCESS_DENIED);
                return;
            }
        }
        let room = known.or_else(|| self.parent.children.iter().position(|c| !c.used)).filter(|_| {
            known.is_some() || capability & CAP_FFD != 0 || self.parent.allow_children
        });
        let Some(i) = room else {
            self.rejoin_refuse(h, mac_src, ext, capability, secured, STATUS_AT_CAPACITY);
            return;
        };
        self.diag.add(super::diag::k::JOIN_INDICATION);
        let now = self.hal.now_ms();
        let taken = h.src == self.nib.short
            || !CHILD_ADDRESSES.contains(&h.src)
            || self.child_index(h.src).is_some_and(|c| c != i)
            || self.neighbor_index(h.src).is_some_and(|n| ![0, ext].contains(&self.neighbors[n].ext));
        let short = if taken { self.new_address() } else { h.src };
        if !self.parent.children[i].used {
            for e in self.parent.indirect.iter_mut().filter(|e| !e.ext && e.addr == h.src as u64) {
                e.used = false;
            }
            let (fc_next, fc_seq) = neighbor.map_or((0, 0), |n| (self.neighbors[n].fc_next, self.neighbors[n].fc_seq));
            self.parent.children[i] =
                Child { used: true, ext, short, capability, joined: secured, fc_next, fc_seq, heard: now, heard_up: true, ..Child::EMPTY };
        } else if secured {
            let c = &mut self.parent.children[i];
            (c.short, c.capability, c.joined, c.timeout) = (short, capability, true, DEFAULT_TIMEOUT);
            c.hear(now);
        }
        if secured && capability & CAP_FFD == 0 {
            if let Some(n) = neighbor {
                self.neighbors[n].used = false;
                self.diag.add(super::diag::k::NEIGHBOR_REMOVED);
            }
        }
        let mut rh = self.new_header(nwk::FRAME_CMD, h.src, 1);
        rh.dst_ext = Some(ext);
        rh.security = secured;
        let s = short.to_le_bytes();
        self.rejoin_answer(mac_src, &rh, capability, &[nwk::CMD_REJOIN_RESPONSE, s[0], s[1], 0x00]);
        self.update_device(i, if secured { UPDATE_DEVICE_SECURED_REJOIN } else { UPDATE_DEVICE_TC_REJOIN }); crate::fwlog!(self.hal, child_joined(1 + secured as u8, capability & CAP_FFD != 0, short));
        if secured {
            self.store_children();
        }
    }

    fn rejoin_refuse(&mut self, h: &Header, mac_src: u16, ext: u64, capability: u8, secured: bool, status: u8) {
        let mut rh = self.new_header(nwk::FRAME_CMD, h.src, 1);
        rh.dst_ext = Some(ext);
        rh.security = secured;
        let s = h.src.to_le_bytes();
        self.rejoin_answer(mac_src, &rh, capability, &[nwk::CMD_REJOIN_RESPONSE, s[0], s[1], status]);
    }

    fn rejoin_answer(&mut self, mac_src: u16, rh: &Header, capability: u8, response: &[u8]) {
        if capability & CAP_RX_ON != 0 || self.child_index(mac_src).is_some() {
            self.transmit_nwk(mac_src, rh, response);
            return;
        }
        let now = self.hal.now_ms();
        if self.parent.indirect.iter().any(|e| !e.used || due(now, e.expires)) {
            let f = self.nwk_frame(mac_src, rh, response);
            if f.ok() {
                self.indirect_put(false, mac_src as u64, &f, false);
            }
        }
    }

    pub(crate) fn on_timeout_request(&mut self, h: &Header, p: &[u8]) {
        let (Some(&timeout), Some(&configuration)) = (p.get(1), p.get(2)) else {
            return;
        };
        let child = self.end_device_child(h.src);
        let status = match child {
            _ if timeout > 14 => 0x01,
            None => return,
            Some(_) if configuration != 0 => 0x01,
            Some(i) => {
                self.parent.children[i].timeout = timeout;
                self.store_children();
                0x00
            }
        };
        let mut rh = self.new_header(nwk::FRAME_CMD, h.src, 1);
        if rh.dst_ext.is_none() {
            rh.dst_ext = h.src_ext;
        }
        self.transmit_nwk(h.src, &rh, &[nwk::CMD_TIMEOUT_RESPONSE, status, 0x01]);
    }

    pub(crate) fn child_left(&mut self, i: usize) {
        if self.parent.children[i].joined {
            self.update_device(i, UPDATE_DEVICE_LEFT);
        }
        self.remove_child(i);
    }

    pub(crate) fn remove_child(&mut self, i: usize) {
        let c = self.parent.children[i];
        if c.used {
            self.diag.add(super::diag::k::CHILD_MOVED); crate::fwlog!(self.hal, child_gone(c.short));
        }
        self.parent.children[i].used = false;
        for e in self.parent.indirect.iter_mut().filter(|e| e.used) {
            if e.broadcast {
                e.due &= !(1 << i);
                e.used = e.due != 0;
            } else if (e.ext && e.addr == c.ext) || (!e.ext && e.addr == c.short as u64) {
                e.used = false;
            }
        }
        self.publish_pending();
        self.parent.unpublished = true;
        if c.joined {
            self.store_children();
        }
    }

    pub(crate) fn on_remove_device(&mut self, ext: u64) {
        if let Some(i) = self.child_by_ext(ext) {
            self.dismiss_child(i, 0x00);
        }
    }

    pub(crate) fn dismiss_child(&mut self, i: usize, options: u8) {
        let c = self.parent.children[i];
        self.remove_child(i);
        if !c.joined {
            return;
        }
        let mut h = self.new_header(nwk::FRAME_CMD, c.short, 1);
        h.dst_ext = Some(c.ext);
        let leave = [nwk::CMD_LEAVE, pack(&[(0x40, 0), (options & 0xA0, 0)])];
        if c.sleepy() {
            let f = self.nwk_frame(c.short, &h, &leave);
            if f.ok() {
                self.indirect_put(false, c.short as u64, &f, false);
            }
        } else {
            self.transmit_nwk(c.short, &h, &leave);
        }
    }

    pub(crate) fn broadcast_to_sleepy(&mut self, h: &Header, payload: &[u8]) {
        if h.dst != nwk::BROADCAST_ALL {
            return;
        }
        let mut due = 0u32;
        let mut first = None;
        for (i, c) in self.parent.children.iter().enumerate() {
            if c.used && c.joined && c.sleepy() && c.short != h.src {
                due |= 1 << i;
                first = first.or(Some(c.short));
            }
        }
        let Some(first) = first else { return };
        let frame = self.nwk_frame(first, h, payload);
        if !frame.ok() {
            return;
        }
        let Some(slot) = self.indirect_slot(Owner::Broadcasts) else { return };
        let now = self.hal.now_ms();
        self.parent.indirect[slot] =
            Indirect { used: true, ext: false, addr: 0, frame, expires: now.wrapping_add(INDIRECT_MS), association: false, broadcast: true, due };
        self.publish_pending();
    }

    pub(crate) fn hold_for_child(&mut self, short: u16, frame: &Buf) {
        self.indirect_put(false, short as u64, frame, false);
    }

    pub(crate) fn key_timer(&mut self, now: u32) {
        let Some((at, ext)) = self.parent.key_due else {
            return;
        };
        if !due(now, at) {
            return;
        }
        self.parent.key_due = None;
        if let Some(i) = self.child_by_ext(ext) {
            let short = self.parent.children[i].short;
            self.distribute_key(short, ext);
            self.parent.children[i].joined = true;
            self.parent.children[i].hear(now);
            self.store_children();
        }
    }

    pub(crate) fn publish_children(&mut self) {
        let mut list = [0xFFFFu16; CHILDREN];
        let mut n = 0;
        for c in self.parent.children.iter().filter(|c| c.used && c.capability & CAP_FFD == 0) {
            list[n] = c.short;
            n += 1;
        }
        if list != self.parent.polled {
            self.parent.polled = list;
            self.hal.poll_children(&list[..n]);
        }
    }

    pub(crate) fn parent_timers(&mut self, now: u32) {
        if self.parent.permit_until.is_some_and(|until| due(now, until)) {
            self.parent.permit_until = None;
        }
        for i in 0..CHILDREN {
            let c = self.parent.children[i];
            if c.used && elapsed(now, c.heard) > c.silence_ms() {
                self.remove_child(i); crate::fwlog!(self.hal, child_aged(c.short, elapsed(now, c.heard) / 1000));
            }
        }
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn parent_deadline(&self, now: u32) -> Option<u32> {
        let p = &self.parent;
        let silent = p.children.iter().filter(|c| c.used).map(|c| c.heard.wrapping_add(c.silence_ms()).wrapping_add(1));
        super::deadline::soonest(now, [p.key_due.map(|k| k.0), p.annce_at, p.permit_until].into_iter().flatten().chain(silent))
    }
}

#[cfg(test)]
pub(crate) mod tests;
