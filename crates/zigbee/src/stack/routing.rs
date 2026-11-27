use super::diag::k;
use super::net::is_route_request;
use super::zdo::SUCCESS;
use super::join::RESUME_LINK_STATUS_MS;
use super::{Application, Core, Neighbor, AGE_LIMIT, BCAST, DISCOVERIES, HEARD_SAMPLES, HELD, ROUTES, ROUTE_ACTIVE, ROUTE_DISCOVERY};
use crate::hal::{trace, Hal, TxStatus};
use crate::mac;
use crate::nwk::{self, Header};
use crate::util::{due, elapsed, pack, Buf, Reader};

pub(crate) const MAX_NWK_PAYLOAD: usize = 90;
pub(crate) const LINK_STATUS_MS: u32 = 15_000;
pub(crate) const ROUTE_FREE: u8 = 0;
pub(super) const BROADCAST_RETRY_MS: u32 = 150;
pub(super) const BROADCAST_RETRIES: u8 = 1;
pub(super) const RREQ_INITIAL_RETRIES: u8 = 3;
pub(super) const RREQ_RELAY_RETRIES: u8 = 2;
pub(super) const RREQ_RETRY_MS: u32 = 254;
pub(super) const RREQ_JITTER_MIN_MS: u32 = 2;
pub(super) const RREQ_JITTER_MAX_MS: u32 = 128;
pub(super) const HOLD_MS: u32 = 5_000;
pub(super) const DISCOVERY_MS: u32 = 10_000;
pub(super) const NEIGHBOR_FORGET: u8 = 40;
pub(super) const EARLY_LS_MIN_MS: u32 = 100;
pub(super) const EARLY_LS_SPREAD_MS: u32 = 400;
pub(super) const EARLY_LS_GAP_MS: u32 = 1_000;
pub(super) const LINK_FAILURES: u8 = 3;
pub(super) const NWK_RETRIES: u8 = LINK_FAILURES - 1;
pub(super) const NWK_RETRY_MIN_MS: u32 = 8;
pub(super) const NWK_RETRY_SPREAD_MS: u32 = 40;

pub(super) fn about_of(payload: &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes([*payload.get(2)?, *payload.get(3)?]))
}

pub(crate) const HEARD_SHIFT: u32 = 4;
pub(crate) const LS_WINDOW: u8 = 16;
pub(crate) const LS_MIN_GAP_MS: u32 = LINK_STATUS_MS * 3 / 4;
const _: () = assert!(LINK_STATUS_MS <= u16::MAX as u32, "a gap kept in a u16 of milliseconds");
pub(crate) const LS_MISSED_MAX: u32 = 16;
pub(crate) const ACTIVE_MS: u32 = 60_000;

#[derive(Debug, Clone, Copy)]
pub(crate) struct LinkStatus {
    pub at: u32,
    pub seen: bool,
    pub gaps: [u16; 2],
    pub cycles: u8,
    pub hits: u8,
}

impl LinkStatus {
    pub(crate) const EMPTY: LinkStatus = LinkStatus { at: 0, seen: false, gaps: [0; 2], cycles: 0, hits: 0 };
}

impl Neighbor {
    pub(crate) fn forget_link(&mut self) {
        (self.delivery, self.delivered, self.attempts, self.cost) = (0, 0, 0, 0);
        (self.heard, self.heard_n, self.ls.hits, self.ls.seen) = (0, 0, 0, false);
    }

    pub(crate) fn heard_sample(&mut self, got: bool) {
        if self.heard_n < HEARD_SAMPLES {
            self.heard_n += 1;
            self.ls.hits += got as u8;
            if self.heard_n == HEARD_SAMPLES {
                self.heard = (self.ls.hits as u32 * 65535 / HEARD_SAMPLES as u32) as u16;
            }
        } else {
            self.heard = super::toward(self.heard, got, HEARD_SHIFT);
        }
    }

    pub(crate) fn link_status_period(&self) -> u32 {
        self.ls.gaps.iter().copied().filter(|&g| g != 0).min().map_or(LINK_STATUS_MS, u32::from)
    }

    pub(crate) fn link_status_heard(&mut self, now: u32, idle: bool) {
        let gap = now.wrapping_sub(self.ls.at);
        let seen = self.ls.seen;
        (self.ls.seen, self.ls.at) = (true, now);
        if !seen {
            return;
        }
        if (LS_MIN_GAP_MS..=LINK_STATUS_MS).contains(&gap) {
            let g = self.ls.gaps[0];
            self.ls.gaps[0] = if g == 0 { gap as u16 } else { g.min(gap as u16) };
        }
        self.ls.cycles += 1;
        if self.ls.cycles == LS_WINDOW {
            (self.ls.cycles, self.ls.gaps) = (0, [0, self.ls.gaps[0]]);
        }
        let period = self.link_status_period();
        let cycles = (gap + period / 2) / period;
        if cycles == 0 {
            return;
        }
        (1..cycles.min(LS_MISSED_MAX)).for_each(|_| self.heard_sample(false));
        self.heard_sample(true);
        if idle && self.heard_known() && self.measured() {
            (self.delivery, self.cost) = (self.heard, nwk::cost_from_delivery(self.heard));
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Route {
    pub status: u8,
    pub dst: u16,
    pub next: u16,
    pub many_to_one: bool,
    pub no_cache: bool,
    pub record_due: bool,
    pub at: u32,
}

impl Route {
    pub(super) const EMPTY: Route =
        Route { status: ROUTE_FREE, dst: 0, next: 0, many_to_one: false, no_cache: false, record_due: false, at: 0 };
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Discovery {
    pub used: bool,
    pub id: u8,
    pub src: u16,
    pub sender: u16,
    pub forward_cost: u8,
    pub residual_cost: u8,
    pub expires: u32,
}

impl Discovery {
    pub(super) const EMPTY: Discovery =
        Discovery { used: false, id: 0, src: 0, sender: 0, forward_cost: 0, residual_cost: 0xFF, expires: 0 };
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Held {
    pub used: bool,
    pub header: nwk::Header,
    pub len: u8,
    pub payload: [u8; MAX_NWK_PAYLOAD],
    pub at: u32,
    pub left: u8,
    pub next: u16,
    pub heard: u16,
}

pub(crate) const ROUTED: u16 = 0xFFFF;

impl Held {
    pub(super) const EMPTY: Held = Held {
        used: false,
        header: nwk::Header {
            frame_type: 0,
            discover: 0,
            security: true,
            dst: 0,
            src: 0,
            radius: 0,
            seq: 0,
            dst_ext: None,
            src_ext: None,
            multicast: None,
            relays: None,
            end_device_initiator: false,
        },
        len: 0,
        payload: [0; MAX_NWK_PAYLOAD],
        at: 0,
        left: 0,
        next: ROUTED,
        heard: 0,
    };
}

#[derive(Debug)]
pub(crate) struct Routing {
    pub(crate) routes: [Route; ROUTES],
    pub(crate) discoveries: [Discovery; DISCOVERIES],
    pub(crate) held: [Held; HELD],
    pub(crate) bcast: [Held; BCAST],
    pub(crate) rreq_id: u8,
    pub(crate) link_status_at: u32,
    pub(crate) age_at: u32,
    pub(crate) link_status_sent: u32,
}

impl Routing {
    #[inline(always)]
    pub(crate) fn new(now: u32) -> Self {
        Routing {
            routes: [Route::EMPTY; ROUTES],
            discoveries: [Discovery::EMPTY; DISCOVERIES],
            held: [Held::EMPTY; HELD],
            bcast: [Held::EMPTY; BCAST],
            rreq_id: 0,
            link_status_at: now,
            age_at: now.wrapping_add(LINK_STATUS_MS),
            link_status_sent: now,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.routes = [Route::EMPTY; ROUTES];
        self.discoveries = [Discovery::EMPTY; DISCOVERIES];
        for h in self.held.iter_mut().chain(self.bcast.iter_mut()) {
            h.used = false;
        }
    }
}

impl<H: Hal> Core<H> {
    pub(super) fn queue_broadcast(&mut self, h: &Header, payload: &[u8], at: u32, times: u8) {
        if payload.len() > MAX_NWK_PAYLOAD {
            return;
        }
        match self.routing.bcast.iter().position(|e| !e.used) {
            Some(i) => {
                let e = &mut self.routing.bcast[i];
                e.used = true;
                e.header = *h;
                e.len = payload.len() as u8;
                e.payload[..payload.len()].copy_from_slice(payload);
                e.at = at;
                e.left = times;
                e.heard = 0;
            }
            None => {
                self.diag.add(k::BCAST_QUEUE_FULL);
                self.diag.add(k::BUFFER_ALLOCATE_FAILURES);
                self.trace(trace::BROADCAST, 2, h, mac::BROADCAST, 0);
                self.transmit_nwk(mac::BROADCAST, h, payload);
            }
        }
    }

    pub(super) fn relay_heard(&mut self, src: u16, seq: u8, mac_src: u16) {
        if let Some(i) = self.neighbor_index(mac_src) {
            self.neighbors[i].relays = true;
        }
        self.broadcast_heard(src, seq, mac_src);
    }

    pub(super) fn broadcast_heard(&mut self, src: u16, seq: u8, mac_src: u16) {
        let Some(n) = self.neighbor_index(mac_src) else {
            return;
        };
        for e in self.routing.bcast.iter_mut().filter(|e| e.used && e.header.src == src && e.header.seq == seq) {
            e.heard |= 1 << n;
        }
    }

    pub(super) fn passively_acknowledged(&self, heard: u16) -> bool {
        let relaying = |n: &Neighbor| n.used && n.relays && n.age <= AGE_LIMIT;
        self.neighbors.iter().any(relaying) && self.neighbors.iter().enumerate().all(|(i, n)| !relaying(n) || heard & (1 << i) != 0)
    }

    pub(super) fn relay(&mut self, mut h: Header, mac_src: u16, payload: &[u8]) {
        self.trace(trace::RELAY, 0, &h, mac_src, h.radius as u32);
        if h.radius <= 1 {
            self.trace(trace::DROP, trace::DROP_RADIUS, &h, mac_src, 0);
            return;
        }
        h.radius -= 1;
        self.stats.relayed = self.stats.relayed.wrapping_add(1);
        let command = if h.frame_type == nwk::FRAME_CMD { payload.first().copied() } else { None };
        if let Some((count, index, list)) = h.relays {
            let i = index as usize;
            if i >= count as usize || list[i] != self.nib.short {
                self.trace(trace::DROP, trace::DROP_SOURCE_ROUTE, &h, mac_src, index as u32);
                return;
            }
            self.source_routed_by(h.src);
            let next = if i == 0 { h.dst } else { list[i - 1] };
            h.relays = Some((count, index.saturating_sub(1), list));
            self.send_to(next, &h, payload, NWK_RETRIES);
            return;
        }
        self.not_back_to(h.dst, mac_src);
        match command {
            Some(nwk::CMD_ROUTE_RECORD) => {
                let n = payload.len();
                let mut p = [0u8; MAX_NWK_PAYLOAD];
                if n < 2 || n + 2 > p.len() {
                    return;
                }
                p[..n].copy_from_slice(payload);
                p[1] = p[1].wrapping_add(1);
                p[n..n + 2].copy_from_slice(&self.nib.short.to_le_bytes());
                self.route_try(&h, &p[..n + 2], NWK_RETRIES);
                return;
            }
            Some(nwk::CMD_ROUTE_REPLY) => {
                self.trace(trace::DROP, trace::DROP_ROUTE_REPLY, &h, mac_src, 0);
                return;
            }
            Some(nwk::CMD_NETWORK_STATUS) => {
                if let (Some(&code), Some(about), true) = (payload.get(1), about_of(payload), self.end_device_child(h.dst).is_some()) {
                    if matches!(code, nwk::STATUS_TREE_LINK_FAILURE | nwk::STATUS_LINK_FAILURE) {
                        self.route_drop(about);
                    }
                }
                let next = self.next_hop(h.dst).filter(|&n| !self.link_failed(n));
                match next.map(|next| (next, self.transmit_nwk(next, &h, payload))) {
                    Some((_, TxStatus::Sent | TxStatus::Acked { .. })) => self.diag.add(k::RELAYED_UCAST),
                    Some((next, TxStatus::ChannelBusy)) => self.busy_drop(&h, next, k::RELAY_DROP_MAC_FAIL),
                    Some((next, TxStatus::NoAck)) => {
                        self.link_lost(next, h.dst);
                        self.status_undelivered(&h, mac_src, payload, k::RELAY_DROP_MAC_FAIL);
                    }
                    None => self.status_undelivered(&h, mac_src, payload, k::RELAY_DROP_NO_ROUTE),
                }
                return;
            }
            _ => {}
        }
        if h.frame_type == nwk::FRAME_DATA {
            self.route_record_for_child(&h);
        }
        self.route_out(&h, payload);
    }

    pub(super) fn not_back_to(&mut self, dst: u16, mac_src: u16) {
        let Some(i) = self.route_index(dst) else { return };
        if self.routing.routes[i].status != ROUTE_ACTIVE || self.routing.routes[i].next != mac_src {
            return;
        }
        let direct = self.neighbor_index(dst).is_some_and(|n| self.neighbors[n].age <= AGE_LIMIT) && !self.link_failed(dst);
        if direct {
            let r = &mut self.routing.routes[i];
            r.record_due |= r.many_to_one;
            r.next = dst;
        }
    }

    pub(super) fn source_routed_by(&mut self, src: u16) {
        if let Some(i) = self.route_index(src) {
            if !self.routing.routes[i].no_cache {
                self.routing.routes[i].record_due = false;
            }
        }
    }

    pub(super) fn route_record_for_child(&mut self, h: &Header) {
        let (Some(ext), Some(r)) = (self.end_device_ext(h.src), self.route_index(h.dst)) else {
            return;
        };
        let route = self.routing.routes[r];
        if route.status != ROUTE_ACTIVE || !route.many_to_one {
            return;
        }
        let seq = self.next_nwk_seq();
        let mut rh = Header::new(nwk::FRAME_CMD, h.dst, h.src, nwk::DEFAULT_RADIUS, seq);
        rh.src_ext = Some(ext);
        rh.dst_ext = self.ext_of(h.dst);
        let me = self.nib.short.to_le_bytes();
        self.transmit_nwk(route.next, &rh, &[nwk::CMD_ROUTE_RECORD, 1, me[0], me[1]]);
    }

    pub(super) fn routing_start(&mut self, now: u32, first_link_status_ms: u32) {
        self.routing.link_status_at = now.wrapping_add(first_link_status_ms + self.hal.random() % 1000);
        self.routing.age_at = now.wrapping_add(LINK_STATUS_MS);
    }

    pub(super) fn routing_timers(&mut self, now: u32) {
        if due(now, self.routing.link_status_at) {
            self.routing.link_status_at = now.wrapping_add(LINK_STATUS_MS - 1000 + self.hal.random() % 1000);
            self.send_link_status();
        }
        if due(now, self.routing.age_at) {
            self.routing.age_at = now.wrapping_add(LINK_STATUS_MS);
            self.age_neighbors();
        }
    }

    pub(super) fn mgmt_rtg(&self, start: usize, rsp: &mut Buf) {
        let total = self.routes_used().count();
        rsp.u8(SUCCESS);
        rsp.u8(total as u8);
        rsp.u8(start as u8);
        let count_at = rsp.len();
        rsp.u8(0);
        let mut count = 0;
        for e in self.routes_used().skip(start).take(10) {
            rsp.u16(e.dst);
            let status = if e.status == ROUTE_ACTIVE { 0 } else { 1 };
            rsp.u8(pack(&[(status, 0), (e.many_to_one as u16, 4), (e.record_due as u16, 5)]) as u8);
            rsp.u16(e.next);
            count += 1;
        }
        rsp.set(count_at, count);
    }

    pub(super) fn routes_used(&self) -> impl Iterator<Item = &Route> {
        self.routing.routes.iter().filter(|r| r.status != ROUTE_FREE)
    }

    pub(super) fn route_to(&self, dst: u16) -> Option<(u16, bool)> {
        self.routing.routes.iter().find(|r| r.status == ROUTE_ACTIVE && r.dst == dst).map(|r| (r.next, r.many_to_one))
    }

    pub(super) fn routes_in_use(&self) -> usize {
        self.routes_used().count()
    }

    pub(super) fn route_index(&self, dst: u16) -> Option<usize> {
        self.routing.routes.iter().position(|r| r.status != ROUTE_FREE && r.dst == dst)
    }

    pub(super) fn route_drop(&mut self, dst: u16) {
        if let Some(i) = self.route_index(dst) {
            self.routing.routes[i].status = ROUTE_FREE; crate::fwlog!(self.hal, route_dropped(dst, self.routing.routes[i].next));
        }
    }

    pub(super) fn next_hop(&self, dst: u16) -> Option<u16> {
        if !self.routes() {
            return Some(self.nib.parent);
        }
        if self.child_joined(dst) {
            return Some(dst);
        }
        if let Some(i) = self.route_index(dst) {
            if self.routing.routes[i].status == ROUTE_ACTIVE {
                return Some(self.routing.routes[i].next);
            }
        }
        let i = self.neighbor_index(dst)?;
        (self.neighbors[i].age <= AGE_LIMIT).then_some(dst)
    }

    pub(super) fn link_failed(&self, short: u16) -> bool {
        self.neighbor_index(short).is_some_and(|i| self.neighbors[i].failures >= LINK_FAILURES)
    }

    pub(super) fn route_set(&mut self, dst: u16, next: u16, status: u8, many_to_one: bool, no_cache: bool, now: u32) -> usize {
        let i = self.route_index(dst).or_else(|| self.routing.routes.iter().position(|r| r.status == ROUTE_FREE)).unwrap_or_else(|| {
            let mut best = 0;
            let mut best_age = 0;
            for (i, r) in self.routing.routes.iter().enumerate() {
                let age = now.wrapping_sub(r.at) / if r.many_to_one { 16 } else { 1 };
                if age >= best_age {
                    best_age = age;
                    best = i;
                }
            }
            best
        });
        self.routing.routes[i] = Route { status, dst, next, many_to_one, no_cache, record_due: false, at: now }; crate::fwlog!(self.hal, route(status, many_to_one, dst, next));
        i
    }

    pub(super) fn route_learned(&mut self, dst: u16, next: u16, now: u32) {
        match self.route_index(dst) {
            Some(i) if self.routing.routes[i].status == ROUTE_ACTIVE => {
                let r = &mut self.routing.routes[i];
                r.record_due |= r.many_to_one && r.next != next;
                r.next = next;
                r.at = now;
            }
            _ => {
                self.route_set(dst, next, ROUTE_ACTIVE, false, false, now);
            }
        }
    }

    pub(super) fn route_out(&mut self, h: &Header, payload: &[u8]) {
        self.route_try(h, payload, NWK_RETRIES);
    }

    pub(super) fn route_try(&mut self, h: &Header, payload: &[u8], retries: u8) {
        let originated = h.src == self.nib.short;
        if self.child_index(h.dst).is_some() && !self.child_joined(h.dst) && self.next_hop(h.dst).is_none() {
            self.trace(trace::DROP, trace::DROP_UNAUTHENTICATED_CHILD, h, h.dst, 0);
            return;
        }
        let data = h.frame_type == nwk::FRAME_DATA;
        let record = h.frame_type == nwk::FRAME_CMD && payload.first() == Some(&nwk::CMD_ROUTE_RECORD);
        let mut cause = k::RELAY_DROP_NO_ROUTE;
        if let Some(mut next) = self.next_hop(h.dst) {
            let many_to_one =
                self.route_index(h.dst).is_some_and(|i| self.routing.routes[i].status == ROUTE_ACTIVE && self.routing.routes[i].many_to_one);
            if many_to_one && self.link_failed(next) {
                if let Some(via) = self.random_router(next, h.src) {
                    next = via;
                }
            }
            let retries = if self.link_failed(next) { 0 } else { retries };
            let status = self.transmit_nwk(next, h, payload);
            if status.delivered() {
                if !originated {
                    self.diag.add(k::RELAYED_UCAST);
                }
                return;
            }
            if retries > 0 && self.hold_retry(h, payload, ROUTED, retries) {
                return;
            }
            let lost = if retries > 0 { k::RELAY_DROP_QUEUE_FULL } else { k::RELAY_DROP_MAC_FAIL };
            if status == TxStatus::ChannelBusy {
                self.busy_drop(h, next, lost);
                return;
            }
            self.link_lost(next, h.dst);
            if record {
                if !originated {
                    self.diag.add(lost);
                }
                self.trace(trace::DROP, trace::DROP_ROUTE_RECORD, h, next, 0);
                return;
            }
            if data && many_to_one {
                if let Some(via) = self.random_router(next, h.src) {
                    let sh = self.new_header(nwk::FRAME_CMD, h.dst, nwk::DEFAULT_RADIUS);
                    let about = h.src.to_le_bytes();
                    self.transmit_nwk(via, &sh, &[nwk::CMD_NETWORK_STATUS, nwk::STATUS_MANY_TO_ONE_FAILURE, about[0], about[1]]);
                    if self.transmit_nwk(via, h, payload).delivered() {
                        if !originated {
                            self.diag.add(k::RELAYED_UCAST);
                        }
                        return;
                    }
                }
                if !originated {
                    self.diag.add(lost);
                    self.trace(trace::DROP, trace::DROP_NO_OTHER_ROUTER, h, next, 0);
                    return;
                }
            } else if data && !originated {
                self.send_network_status(h.src, nwk::STATUS_LINK_FAILURE, h.dst);
                if h.discover == 0 {
                    self.diag.add(lost);
                    return;
                }
            }
            cause = lost;
        }
        if originated || h.discover != 0 {
            self.hold(h, payload);
            self.discover(h.dst);
        } else if data {
            self.diag.add(k::RELAY_DROP_NO_ROUTE);
            self.send_network_status(h.src, nwk::STATUS_NO_ROUTE, h.dst);
        } else {
            if !originated {
                self.diag.add(cause);
            }
            self.trace(trace::DROP, if record { trace::DROP_ROUTE_RECORD } else { trace::DROP_NO_ROUTE }, h, h.dst, 0);
        }
    }

    pub(super) fn random_router(&mut self, avoid: u16, avoid2: u16) -> Option<u16> {
        let live = |n: &&Neighbor| {
            n.used && n.age <= AGE_LIMIT && n.out_cost != 0 && n.failures < LINK_FAILURES && n.short != avoid && n.short != avoid2
        };
        let count = self.neighbors.iter().filter(live).count();
        if count == 0 {
            return None;
        }
        let pick = self.hal.random() as usize % count;
        self.neighbors.iter().filter(live).nth(pick).map(|n| n.short)
    }

    pub(super) fn drop_routes_via(&mut self, next: u16) {
        let gone = self.neighbor_index(next).is_none();
        for r in self.routing.routes.iter_mut() {
            if r.status == ROUTE_ACTIVE && r.next == next && (gone || !r.many_to_one) {
                r.status = ROUTE_FREE; crate::fwlog!(self.hal, route_dropped(r.dst, next));
            }
        }
    }

    pub(super) fn link_lost(&mut self, next: u16, dst: u16) {
        if let Some(i) = self.router_child(next) {
            self.remove_child(i);
        }
        if self.neighbor_index(next).is_none() || self.link_failed(next) {
            self.drop_routes_via(next);
        } else if let Some(i) = self.route_index(dst) {
            let r = &mut self.routing.routes[i];
            if r.status == ROUTE_ACTIVE && r.next == next && !r.many_to_one {
                r.status = ROUTE_FREE;
            }
        }
    }

    pub(super) fn send_to(&mut self, next: u16, h: &Header, payload: &[u8], retries: u8) {
        let retries = if self.link_failed(next) { 0 } else { retries };
        let relayed = h.src != self.nib.short;
        let status = self.transmit_nwk(next, h, payload);
        if status.delivered() {
            if relayed {
                self.diag.add(k::RELAYED_UCAST);
            }
            return;
        }
        if retries > 0 && self.hold_retry(h, payload, next, retries) {
            return;
        }
        let lost = if retries > 0 { k::RELAY_DROP_QUEUE_FULL } else { k::RELAY_DROP_MAC_FAIL };
        if status == TxStatus::ChannelBusy {
            self.busy_drop(h, next, lost);
            return;
        }
        if relayed {
            self.diag.add(lost);
        }
        self.link_lost(next, h.dst);
        let status = h.frame_type == nwk::FRAME_CMD && payload.first() == Some(&nwk::CMD_NETWORK_STATUS);
        if !status {
            self.send_network_status(h.src, nwk::STATUS_SOURCE_ROUTE_FAILURE, h.dst);
        }
    }

    pub(super) fn status_undelivered(&mut self, h: &Header, mac_src: u16, payload: &[u8], drop: usize) {
        let detour = match payload.get(1) == Some(&nwk::STATUS_MANY_TO_ONE_FAILURE) {
            true => self.random_router(mac_src, mac_src),
            false => None,
        };
        match detour.map(|via| self.transmit_nwk(via, h, payload)) {
            Some(TxStatus::Sent | TxStatus::Acked { .. }) => self.diag.add(k::RELAYED_UCAST),
            Some(TxStatus::NoAck | TxStatus::ChannelBusy) => self.diag.add(k::RELAY_DROP_MAC_FAIL),
            None => {
                self.diag.add(drop);
                self.trace(trace::DROP, trace::DROP_UNREPORTED, h, mac_src, 0);
            }
        }
    }

    pub(super) fn busy_drop(&mut self, h: &Header, next: u16, lost: usize) {
        if h.src != self.nib.short {
            self.diag.add(lost);
        } else if h.frame_type == nwk::FRAME_DATA {
            self.diag.add(k::APS_TX_UCAST_FAIL);
        }
        self.trace(trace::DROP, trace::DROP_CHANNEL_BUSY, h, next, 0);
    }

    pub(super) fn hold_retry(&mut self, h: &Header, payload: &[u8], next: u16, retries: u8) -> bool {
        let Some(i) = self.routing.held.iter().position(|e| !e.used) else {
            self.diag.add(k::BUFFER_ALLOCATE_FAILURES);
            self.trace(trace::HELD_FAIL, trace::FAIL_NO_ROOM, h, next, 1);
            return false;
        };
        if payload.len() > MAX_NWK_PAYLOAD {
            return false;
        }
        self.trace(trace::HOLD, retries, h, next, 0);
        let now = self.hal.now_ms();
        let pause = NWK_RETRY_MIN_MS + self.hal.random() % (NWK_RETRY_SPREAD_MS + 1);
        let e = &mut self.routing.held[i];
        *e = Held::EMPTY;
        e.used = true;
        e.header = *h;
        e.len = payload.len() as u8;
        e.payload[..payload.len()].copy_from_slice(payload);
        e.at = now.wrapping_add(pause);
        e.left = retries;
        e.next = next;
        true
    }

    pub(super) fn hold(&mut self, h: &Header, payload: &[u8]) {
        if payload.len() > MAX_NWK_PAYLOAD {
            self.trace(trace::DROP, trace::DROP_TOO_LONG, h, h.dst, 0);
            return;
        }
        let now = self.hal.now_ms();
        let free = self.routing.held.iter().position(|e| !e.used);
        let oldest = || {
            let waiting = self.routing.held.iter().enumerate().filter(|(_, e)| e.used && e.left == 0);
            waiting.min_by_key(|(_, e)| e.at.wrapping_sub(now)).map(|(i, _)| i)
        };
        let i = match free.or_else(oldest) {
            Some(i) => i,
            None => {
                self.held_failed(h, trace::FAIL_NO_ROOM);
                return;
            }
        };
        if self.routing.held[i].used {
            let old = self.routing.held[i].header;
            self.held_failed(&old, trace::FAIL_EVICTED);
        }
        self.trace(trace::HOLD, 0, h, h.dst, 0);
        let e = &mut self.routing.held[i];
        *e = Held::EMPTY;
        e.used = true;
        e.header = *h;
        e.len = payload.len() as u8;
        e.payload[..payload.len()].copy_from_slice(payload);
        e.at = now.wrapping_add(HOLD_MS);
    }

    pub(super) fn held_failed(&mut self, h: &Header, why: u8) {
        self.trace(trace::HELD_FAIL, why, h, h.dst, 0);
        if why != trace::FAIL_EXPIRED {
            self.diag.add(k::BUFFER_ALLOCATE_FAILURES);
        }
        if h.src != self.nib.short {
            self.diag.add(if why == trace::FAIL_EXPIRED { k::RELAY_DROP_NO_ROUTE } else { k::RELAY_DROP_QUEUE_FULL });
        } else if h.frame_type == nwk::FRAME_DATA {
            self.diag.add(k::APS_TX_UCAST_FAIL);
        }
        if h.src != self.nib.short && h.frame_type == nwk::FRAME_DATA {
            self.send_network_status(h.src, nwk::STATUS_NO_ROUTE, h.dst);
        }
    }

    pub(super) fn flush_held(&mut self, dst: u16) {
        for i in 0..self.routing.held.len() {
            if self.routing.held[i].used && self.routing.held[i].left == 0 && self.routing.held[i].header.dst == dst {
                let e = self.routing.held[i];
                self.routing.held[i].used = false;
                self.route_try(&e.header, &e.payload[..e.len as usize], NWK_RETRIES);
            }
        }
    }

    pub(super) fn retry_held(&mut self, e: &Held) {
        let payload = &e.payload[..e.len as usize];
        let retries = e.left.saturating_sub(1);
        if e.next == ROUTED {
            self.route_try(&e.header, payload, retries);
        } else {
            self.send_to(e.next, &e.header, payload, retries);
        }
    }

    pub(super) fn discovery_slot(&mut self, now: u32, force: bool) -> Option<usize> {
        let mut best = None;
        let mut soonest = u32::MAX;
        for (i, d) in self.routing.discoveries.iter().enumerate() {
            let live = d.used && !due(now, d.expires);
            let left = if live { d.expires.wrapping_sub(now) } else { 0 };
            if left < soonest && (force || !live) {
                soonest = left;
                best = Some(i);
            }
        }
        best
    }

    pub(super) fn discover(&mut self, dst: u16) {
        if let Some(i) = self.route_index(dst) {
            if self.routing.routes[i].status == ROUTE_DISCOVERY {
                return;
            }
        }
        let now = self.hal.now_ms();
        self.route_set(dst, 0xFFFF, ROUTE_DISCOVERY, false, false, now);
        self.routing.rreq_id = self.routing.rreq_id.wrapping_add(1);
        let slot = self.discovery_slot(now, true).unwrap_or(0);
        self.routing.discoveries[slot] = Discovery {
            used: true,
            id: self.routing.rreq_id,
            src: self.nib.short,
            sender: self.nib.short,
            forward_cost: 0,
            residual_cost: 0xFF,
            expires: now.wrapping_add(DISCOVERY_MS),
        };
        let h = self.new_header(nwk::FRAME_CMD, nwk::BROADCAST_ROUTERS, nwk::DEFAULT_RADIUS);
        let d = dst.to_le_bytes();
        self.diag.add(k::ROUTE_DISC_INITIATED);
        self.log_event(super::diag::ev::ROUTE_DISCOVERY, dst, 0);
        self.originate_broadcast(&h, &[nwk::CMD_ROUTE_REQUEST, 0, self.routing.rreq_id, d[0], d[1], 0]);
    }

    pub(super) fn on_route_request(&mut self, h: &Header, mac_src: u16, lqi: u8, payload: &[u8], now: u32) {
        let mut r = Reader::new(payload);
        let (Some(_), Some(options), Some(id), Some(dst), Some(cost)) = (r.u8(), r.u8(), r.u8(), r.u16(), r.u8()) else {
            return;
        };
        if !self.neighbor_index(mac_src).is_some_and(|i| self.neighbors[i].out_cost != 0) {
            crate::fwlog!(self.hal, route_request_dropped(if self.neighbor_index(mac_src).is_some() { crate::fwlog::rreq::NOT_LISTED } else { crate::fwlog::rreq::STRANGER }, id, h.src, mac_src, dst)); return;
        }
        let cost_here = cost.saturating_add(self.link_cost(mac_src, lqi));
        let many_to_one = (options >> 3) & 3;
        let mut slot = None;
        for (i, d) in self.routing.discoveries.iter().enumerate() {
            if d.used && d.src == h.src && d.id == id && !due(now, d.expires) {
                if d.forward_cost <= cost_here {
                    crate::fwlog!(self.hal, route_request_dropped(crate::fwlog::rreq::NOT_CHEAPER, id, h.src, mac_src, dst)); return;
                }
                slot = Some(i);
            }
        }
        let Some(slot) = slot.or_else(|| self.discovery_slot(now, false)) else {
            crate::fwlog!(self.hal, route_request_dropped(crate::fwlog::rreq::NO_ROOM, id, h.src, mac_src, dst)); return;
        };
        self.routing.discoveries[slot] = Discovery {
            used: true,
            id,
            src: h.src,
            sender: mac_src,
            forward_cost: cost_here,
            residual_cost: 0xFF,
            expires: now.wrapping_add(DISCOVERY_MS),
        };
        if many_to_one != 0 {
            let no_cache = many_to_one == 2;
            let settled = self.route_index(h.src).is_some_and(|i| {
                let r = &self.routing.routes[i];
                r.status == ROUTE_ACTIVE && r.many_to_one && r.next == mac_src && !r.record_due
            });
            let i = self.route_set(h.src, mac_src, ROUTE_ACTIVE, true, no_cache, now);
            self.routing.routes[i].record_due = no_cache || !settled;
        } else {
            let child = self.end_device_ext(dst).filter(|_| self.child_joined(dst));
            let responder = match child {
                Some(ext) => Some(ext),
                None if dst == self.nib.short => Some(self.ext),
                None => None,
            };
            if let Some(responder) = responder {
                self.route_learned(h.src, mac_src, now);
                let cost = self.link_cost(mac_src, lqi);
                let mut p = Buf::new();
                p.u8(nwk::CMD_ROUTE_REPLY);
                p.u8(0x20 | if h.src_ext.is_some() { 0x10 } else { 0 });
                p.u8(id);
                p.u16(h.src);
                p.u16(dst);
                p.u8(cost);
                if let Some(ext) = h.src_ext {
                    p.u64(ext);
                }
                p.u64(responder);
                let rh = self.new_header(nwk::FRAME_CMD, mac_src, nwk::DEFAULT_RADIUS);
                self.transmit_nwk(mac_src, &rh, p.as_slice());
                return;
            }
        }
        if h.radius > 1 && payload.len() <= MAX_NWK_PAYLOAD {
            let mut fwd = *h;
            fwd.radius -= 1;
            let mut p = [0u8; MAX_NWK_PAYLOAD];
            p[..payload.len()].copy_from_slice(payload);
            p[5] = cost_here;
            for e in self.routing.bcast.iter_mut() {
                if e.used && e.header.src == h.src && is_route_request(&e.header, &e.payload) && e.payload[2] == id {
                    e.used = false;
                }
            }
            let span = RREQ_JITTER_MAX_MS - RREQ_JITTER_MIN_MS + 1;
            let jitter = 2 * (RREQ_JITTER_MIN_MS + self.hal.random() % span);
            self.queue_broadcast(&fwd, &p[..payload.len()], now.wrapping_add(jitter), 1 + RREQ_RELAY_RETRIES);
        }
    }

    pub(super) fn on_route_reply(&mut self, h: &Header, mac_src: u16, payload: &[u8]) {
        let mut r = Reader::new(payload);
        let (Some(_), Some(_), Some(id), Some(orig), Some(resp), Some(cost)) =
            (r.u8(), r.u8(), r.u8(), r.u16(), r.u16(), r.u8())
        else {
            return;
        };
        let now = self.hal.now_ms();
        let Some(i) = self.routing.discoveries.iter().position(|d| d.used && d.src == orig && d.id == id && !due(now, d.expires)) else {
            crate::fwlog!(self.hal, route_reply(crate::fwlog::rrep::NOT_OURS, cost, resp, mac_src, orig)); return;
        };
        if orig == self.nib.short {
            if self.route_index(resp).is_none() {
                self.routing.discoveries[i].used = false; crate::fwlog!(self.hal, route_reply(crate::fwlog::rrep::NO_ROUTE, cost, resp, mac_src, orig));
                return;
            }
            if self.routing.discoveries[i].residual_cost <= cost {
                crate::fwlog!(self.hal, route_reply(crate::fwlog::rrep::NOT_CHEAPER, cost, resp, mac_src, orig)); return;
            }
            self.routing.discoveries[i].residual_cost = cost; crate::fwlog!(self.hal, route_reply(crate::fwlog::rrep::TAKEN, cost, resp, mac_src, orig));
            self.route_learned(resp, mac_src, now);
            for e in self.routing.bcast.iter_mut() {
                if e.used && e.header.src == orig && is_route_request(&e.header, &e.payload) && e.payload[2] == id {
                    e.used = false;
                }
            }
            self.flush_held(resp);
            return;
        }
        if self.routing.discoveries[i].residual_cost < cost {
            crate::fwlog!(self.hal, route_reply(crate::fwlog::rrep::NOT_CHEAPER, cost, resp, mac_src, orig)); return;
        }
        self.routing.discoveries[i].residual_cost = cost; crate::fwlog!(self.hal, route_reply(crate::fwlog::rrep::RELAYED, cost, resp, mac_src, orig));
        let back = self.routing.discoveries[i].sender;
        self.route_learned(resp, mac_src, now);
        self.route_learned(orig, back, now);
        let mut p = [0u8; MAX_NWK_PAYLOAD];
        let n = payload.len().min(p.len());
        p[..n].copy_from_slice(&payload[..n]);
        p[7] = cost.saturating_add(self.link_cost(back, 0));
        let rh = self.new_header(nwk::FRAME_CMD, back, h.radius.saturating_sub(1).max(1));
        self.transmit_nwk(back, &rh, &p[..n]);
    }

    pub(super) fn send_network_status(&mut self, to: u16, status: u8, about: u16) {
        let a = about.to_le_bytes();
        self.send_status(to, &[nwk::CMD_NETWORK_STATUS, status, a[0], a[1]]);
    }

    pub(super) fn link_cost(&self, short: u16, lqi: u8) -> u8 {
        match self.neighbor_index(short) {
            Some(i) => self.neighbors[i].link_cost(),
            None => nwk::cost_from_lqi(lqi),
        }
    }

    pub(super) fn age_neighbors(&mut self) {
        let now = self.hal.now_ms();
        for n in self.neighbors.iter_mut().filter(|n| n.used) {
            n.age = n.age.saturating_add(1);
            if n.age > AGE_LIMIT {
                n.out_cost = 0;
            }
            if n.age == AGE_LIMIT + 1 {
                n.forget_link();
            }
            if n.age == AGE_LIMIT + 1 && n.confirmed {
                self.diag.n[k::NEIGHBOR_STALE] = self.diag.n[k::NEIGHBOR_STALE].wrapping_add(1);
                n.stales = n.stales.saturating_add(1);
                self.diag.event(now, super::diag::ev::NEIGHBOR_STALE, n.short, n.lqi as u16); crate::fwlog!(self.hal, diag(super::diag::ev::NEIGHBOR_STALE, n.short, n.lqi as u16));
            }
            if n.age > NEIGHBOR_FORGET {
                n.used = false;
                self.diag.n[k::NEIGHBOR_REMOVED] = self.diag.n[k::NEIGHBOR_REMOVED].wrapping_add(1);
                self.diag.event(now, super::diag::ev::NEIGHBOR_REMOVED, n.short, n.lqi as u16); crate::fwlog!(self.hal, diag(super::diag::ev::NEIGHBOR_REMOVED, n.short, n.lqi as u16));
            }
        }
    }

    pub(super) fn send_link_status(&mut self) {
        for n in self.neighbors.iter_mut() {
            n.listed = false;
        }
        self.routing.link_status_sent = self.hal.now_ms();
        let mut p = Buf::new();
        p.u8(nwk::CMD_LINK_STATUS);
        p.u8(0);
        let mut count = 0u8;
        let mut after: i32 = -1;
        for _ in 0..self.neighbors.len() {
            let next = self
                .neighbors
                .iter()
                .filter(|n| n.used && n.age <= AGE_LIMIT && n.short as i32 > after)
                .min_by_key(|n| n.short);
            let Some(n) = next else {
                break;
            };
            p.u16(n.short);
            p.u8(pack(&[(nwk::cost_from_lqi(n.lqi), 0), (n.out_cost, 4)]));
            after = n.short as i32;
            count += 1;
            if let Some(i) = self.neighbor_index(after as u16) {
                self.neighbors[i].listed = true;
            }
        }
        p.set(1, pack(&[(count, 0), (0x60, 0)]));
        let h = self.new_header(nwk::FRAME_CMD, nwk::BROADCAST_ROUTERS, 1);
        self.transmit_nwk(mac::BROADCAST, &h, p.as_slice());
    }

    pub(super) fn on_link_status(&mut self, src: u16, p: &[u8]) {
        let Some(i) = self.neighbor_index(src) else {
            return;
        };
        let Some(&options) = p.get(1) else {
            return;
        };
        if let Some(c) = self.child_index(src) {
            self.remove_child(c);
        }
        self.neighbors[i].age = 0;
        self.neighbors[i].confirmed = true;
        if options & 0x40 != 0 {
            let now = self.hal.now_ms();
            let idle = src != 0x0000
                && !self.routes_through(src)
                && elapsed(now, self.neighbors[i].acked_at) >= ACTIVE_MS;
            self.neighbors[i].link_status_heard(now, idle);
        }
        let mut r = Reader::new(&p[2..]); crate::fwlog!(self.hal, link(p.get(2..).map_or(0, |l| l.as_chunks::<3>().0.iter().find(|e| u16::from_le_bytes([e[0], e[1]]) == self.nib.short).map_or(0, |e| e[2] & 7)), self.neighbors[i].lqi, src, if self.neighbors[i].measured() { self.neighbors[i].cost } else { 0 }, nwk::cost_from_lqi(self.neighbors[i].lqi)));
        let mut listed = false;
        for _ in 0..options & 0x1F {
            let (Some(addr), Some(status)) = (r.u16(), r.u8()) else {
                break;
            };
            if addr == self.nib.short {
                self.neighbors[i].out_cost = status & 7;
                listed = true;
            }
        }
        let complete = options & 0x60 == 0x60;
        if !listed && complete {
            self.neighbors[i].out_cost = 0;
        }
        if (complete && !listed) || (listed && !self.neighbors[i].listed) {
            self.link_status_soon();
        }
    }

    pub(super) fn routes_through(&self, short: u16) -> bool {
        self.routing.routes.iter().any(|r| r.status == ROUTE_ACTIVE && r.next == short)
    }

    pub(super) fn link_status_soon(&mut self) {
        let now = self.hal.now_ms();
        let later = |a: u32, b: u32| if (a.wrapping_sub(b) as i32) > 0 { a } else { b };
        let soon = now.wrapping_add(EARLY_LS_MIN_MS + self.hal.random() % EARLY_LS_SPREAD_MS);
        let resumed = now.wrapping_add(RESUME_LINK_STATUS_MS.saturating_sub(now.wrapping_sub(self.booted)));
        let allowed = later(self.routing.link_status_sent.wrapping_add(EARLY_LS_GAP_MS), resumed);
        let at = later(allowed, soon);
        if (self.routing.link_status_at.wrapping_sub(at) as i32) > 0 {
            self.routing.link_status_at = at;
        }
    }

    pub(super) fn neighbor_announced(&mut self, h: &Header, mac_src: u16, payload: &[u8]) {
        let annce = h.frame_type == nwk::FRAME_DATA
            && h.src == mac_src
            && payload.len() > 8
            && payload[0] & 0x23 == 0
            && payload[1] == 0
            && payload[2..6] == [0x13, 0x00, 0x00, 0x00];
        if annce && self.neighbor_index(mac_src).is_some() {
            self.link_status_soon();
        }
    }
    pub(super) fn broadcast_out(&mut self, h: &Header, payload: &[u8], now: u32) {
        self.seen_before(h.src, h.seq, now, true);
        self.transmit_nwk(mac::BROADCAST, h, payload);
        self.broadcast_to_sleepy(h, payload);
        let (gap, retries) = if is_route_request(h, payload) {
            (RREQ_RETRY_MS, RREQ_INITIAL_RETRIES)
        } else {
            (BROADCAST_RETRY_MS, BROADCAST_RETRIES)
        };
        self.queue_broadcast(h, payload, now.wrapping_add(gap), retries);
    }

    pub(super) fn routed_broadcast(&mut self, app: &mut impl Application, h: &Header, mac_src: u16, payload: &[u8], now: u32) {
        let h = *h;
        if h.frame_type == nwk::FRAME_CMD && payload.first() == Some(&nwk::CMD_LINK_STATUS) {
            if mac_src == h.src {
                self.on_link_status(h.src, payload);
            }
            return;
        }
        if self.seen_before(h.src, h.seq, now, false) != Some(false) {
            self.broadcast_heard(h.src, h.seq, mac_src);
            return;
        }
        self.neighbor_announced(&h, mac_src, payload);
        if h.radius > 1 {
            let mut fwd = h;
            fwd.radius -= 1;
            let jitter = self.hal.random() % 48;
            self.queue_broadcast(&fwd, payload, now.wrapping_add(jitter), 1 + BROADCAST_RETRIES);
            self.broadcast_heard(h.src, h.seq, mac_src);
            self.broadcast_to_sleepy(&fwd, payload);
        }
        self.deliver(app, &h, mac_src, payload);
    }

    pub(super) fn route_record_before(&mut self, dst: u16) {
        if let Some(i) = self.route_index(dst) {
            let r = self.routing.routes[i];
            if r.status == ROUTE_ACTIVE && r.many_to_one && (r.record_due || r.no_cache) {
                let rh = self.new_header(nwk::FRAME_CMD, dst, nwk::DEFAULT_RADIUS);
                self.transmit_nwk(r.next, &rh, &[nwk::CMD_ROUTE_RECORD, 0]);
                self.routing.routes[i].record_due &= r.next != dst;
            }
        }
    }

    pub(super) fn route_forget(&mut self, short: u16) {
        if let Some(i) = self.route_index(short) {
            self.routing.routes[i].status = ROUTE_FREE;
        }
    }

    pub(super) fn routing_queues(&mut self, now: u32) {
        for i in 0..self.routing.bcast.len() {
            if self.routing.bcast[i].used && due(now, self.routing.bcast[i].at) {
                let e = self.routing.bcast[i];
                let payload = &e.payload[..e.len as usize];
                let first = e.header.src != self.nib.short && e.left == 1 + BROADCAST_RETRIES;
                if !first && !is_route_request(&e.header, payload) && self.passively_acknowledged(e.heard) {
                    self.routing.bcast[i].used = false;
                    continue;
                }
                self.transmit_nwk(mac::BROADCAST, &e.header, payload);
                if e.left <= 1 {
                    self.routing.bcast[i].used = false;
                } else {
                    self.routing.bcast[i].left -= 1;
                    let gap = if is_route_request(&e.header, payload) { RREQ_RETRY_MS } else { BROADCAST_RETRY_MS };
                    self.routing.bcast[i].at = now.wrapping_add(gap);
                }
            }
        }
        for i in 0..self.routing.held.len() {
            if self.routing.held[i].used && due(now, self.routing.held[i].at) {
                self.routing.held[i].used = false;
                let e = self.routing.held[i];
                if e.left > 0 {
                    self.retry_held(&e);
                } else {
                    self.held_failed(&e.header, trace::FAIL_EXPIRED);
                }
            }
        }
        for r in self.routing.routes.iter_mut() {
            if r.status == ROUTE_DISCOVERY && due(now, r.at.wrapping_add(DISCOVERY_MS)) {
                r.status = ROUTE_FREE; crate::fwlog!(self.hal, route_expired(r.dst));
            }
        }
        for d in self.routing.discoveries.iter_mut() {
            if d.used && due(now, d.expires) {
                d.used = false;
            }
        }
    }
}

impl<H: Hal> Core<H> {
    pub(super) fn routing_deadline(&self, now: u32) -> Option<u32> {
        let r = &self.routing;
        let queued = r.bcast.iter().chain(r.held.iter()).filter(|e| e.used).map(|e| e.at);
        let routes = r.routes.iter().filter(|r| r.status == ROUTE_DISCOVERY).map(|r| r.at.wrapping_add(DISCOVERY_MS));
        let discoveries = r.discoveries.iter().filter(|d| d.used).map(|d| d.expires);
        let ticks = [r.link_status_at, r.age_at].into_iter().filter(|_| self.routes());
        super::deadline::soonest(now, ticks.chain(queued).chain(routes).chain(discoveries))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::Core;
    use crate::hal::Hal;

    pub(crate) const TIMERS: [(&str, crate::stack::deadline::tests::Set); 6] = [
        ("link status", |s, at| s.routing.link_status_at = at),
        ("neighbour ageing", |s, at| s.routing.age_at = at),
        ("broadcast retry", |s, at| (s.routing.bcast[7].used, s.routing.bcast[7].left, s.routing.bcast[7].at) = (true, 1, at)),
        ("held frame", |s, at| (s.routing.held[9].used, s.routing.held[9].at) = (true, at)),
        ("route discovery entry", |s, at| (s.routing.discoveries[5].used, s.routing.discoveries[5].expires) = (true, at)),
        ("route discovery", |s, at| (s.routing.routes[15].status, s.routing.routes[15].at) = (super::super::ROUTE_DISCOVERY, at.wrapping_sub(super::DISCOVERY_MS))),
    ];

    pub(crate) fn link_status_at<H: Hal>(s: &mut Core<H>, at: u32) {
        s.routing.link_status_at = at;
    }

    pub(crate) fn age_at<H: Hal>(s: &mut Core<H>, at: u32) {
        s.routing.age_at = at;
    }
}
