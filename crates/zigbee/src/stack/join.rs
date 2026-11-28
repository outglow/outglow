use super::bdb::{self, CommissioningStatus, JoinLinkKey, Mode, RejoinNews};
use super::{Application, Core, Cx, Event, Neighbor, Nib, State, DEFAULT_TCLK};
use crate::aes::Aes128;
use crate::hal::Hal;
use crate::mac::{self, Addr, Role};
use crate::nwk;
use crate::util::{due, Buf};

const SCAN_MS: u32 = 140;
pub(crate) const RESPONSE_WAIT_MS: u32 = 500;
const KEY_WAIT_MS: u32 = 5_000;
const RETRY_MS: u32 = 3_000;
pub(crate) const REJOIN_WAIT_MS: u32 = 2_000;

pub(crate) use super::limits::CANDIDATES;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Candidate {
    pub channel: u8,
    pub lqi: u8,
    pub beacon: mac::Beacon,
}

pub(crate) const STEERING_JOINING: u8 = 1;
pub(crate) const STEERING_OPEN_DUE: u8 = 2;

const PAN_REPORT_QUIET_MS: u32 = 60_000;
pub(crate) const RESUME_LINK_STATUS_MS: u32 = 3_000;

impl<H: Hal> Core<H> {
    pub fn role(&self) -> Role {
        H::ROLE.unwrap_or(self.node.role)
    }

    pub(crate) fn routes(&self) -> bool {
        self.role().routes()
    }

    pub(crate) fn listens(&self) -> bool {
        self.role().listens()
    }

    pub(crate) fn takes_broadcast(&self, dst: u16) -> bool {
        match dst {
            nwk::BROADCAST_ALL => true,
            nwk::BROADCAST_RX_ON => self.listens(),
            nwk::BROADCAST_ROUTERS => self.routes(),
            _ => false,
        }
    }

    pub(crate) fn capability(&self) -> u8 {
        mac::capability(self.role(), self.node.mains_powered)
    }

    pub(crate) fn search_network(&mut self, now: u32) {
        self.searching = Some(self.nib.channel);
        crate::fwlog!(self.hal, state(self.state, State::Scan, crate::fwlog::why::SEARCH));
        self.state = State::Scan;
        self.scan_index = 0;
        self.scan_found = [None; CANDIDATES];
        self.scan_next(now);
    }

    fn candidate_add(&mut self, c: Candidate) {
        let rejoin = self.rejoin.is_some();
        let role = self.role();
        let rank = |c: &Candidate| {
            let suitable = c.beacon.room_for(role) && nwk::cost_from_lqi(c.lqi) <= 3;
            (suitable, if rejoin && suitable { 15 - c.beacon.depth.min(15) } else { 0 }, c.lqi)
        };
        let same = |o: &Candidate| o.beacon.pan == c.beacon.pan && o.beacon.short == c.beacon.short && o.channel == c.channel;
        let mut list = self.scan_found;
        if let Some(i) = list.iter().position(|o| o.as_ref().is_some_and(same)) {
            if list[i].is_some_and(|o| rank(&o) >= rank(&c)) {
                return;
            }
            list[i..].rotate_left(1);
            list[CANDIDATES - 1] = None;
        }
        let at = list.iter().position(|o| o.is_none_or(|o| rank(&o) < rank(&c)));
        if let Some(at) = at {
            list[at..].rotate_right(1);
            list[at] = Some(c);
        }
        self.scan_found = list;
    }

    fn candidate_take(&mut self) -> Option<Candidate> {
        let found = core::mem::replace(&mut self.scan_found, [None; CANDIDATES]);
        let mut left = found.into_iter().flatten().filter(|c| !self.bdb.passed_over(c.beacon.ext_pan));
        let first = left.next();
        for (slot, c) in self.scan_found.iter_mut().zip(left) {
            *slot = Some(c);
        }
        first
    }

    pub(crate) fn start_rejoin(&mut self, now: u32, secure: bool) {
        self.log_event(super::diag::ev::REJOIN, secure as u16, 0);
        self.rejoin = Some(secure);
        self.search_network(now);
    }

    pub(crate) fn rejoin_next(&mut self, now: u32, secure: bool) {
        let Some(c) = self.candidate_take() else {
            match self.bdb.rejoining.filter(|_| !self.routes()) {
                Some(r) if !r.scanned => self.rejoin_scan(now),
                Some(r) if !r.trust_center && r.found && self.trust_center_rejoins() => self.rejoin_through_the_trust_center(now),
                Some(_) => self.rejoin_session_failed(now),
                None => self.restore_network(),
            }
            return;
        };
        let parent = c.beacon.short;
        self.nib.channel = c.channel;
        self.nib.pan = c.beacon.pan;
        self.nib.update_id = c.beacon.update_id;
        self.hal.set_channel(c.channel);
        self.hal.set_filter(c.beacon.pan, self.nib.short);
        self.forget_parent_information();
        let mut h = self.new_header(nwk::FRAME_CMD, parent, 1);
        h.security = secure;
        self.transmit_nwk(parent, &h, &[nwk::CMD_REJOIN_REQUEST, self.capability() & !mac::CAPABILITY_ALLOCATE_ADDRESS]);
        self.rejoin_wait = Some((secure, now.wrapping_add(REJOIN_WAIT_MS), parent, c.beacon.depth));
        self.expect_answer(now);
    }

    pub(crate) fn rejoin_parent(&mut self, now: u32) {
        let beacon = mac::Beacon {
            pan: self.nib.pan,
            short: self.nib.parent,
            permit_join: false,
            pan_coordinator: self.nib.parent == 0x0000,
            stack_profile: 2,
            protocol_version: 2,
            router_capacity: false,
            end_device_capacity: true,
            depth: self.nib.depth.saturating_sub(1),
            ext_pan: self.nib.ext_pan,
            update_id: self.nib.update_id,
        };
        self.scan_found = [None; CANDIDATES];
        self.scan_found[0] = Some(Candidate { channel: self.nib.channel, lqi: 0, beacon });
        let secure = self.rejoins_secured();
        self.log_event(super::diag::ev::REJOIN, secure as u16, 0);
        self.rejoin_next(now, secure);
    }

    pub(crate) fn rejoins_secured(&self) -> bool {
        !self.bdb.rejoining.is_some_and(|r| r.trust_center)
    }

    fn trust_center_rejoins(&self) -> bool {
        self.nib.tc_ext != super::NO_TRUST_CENTER && self.bdb.trust_center_rejoins()
    }

    fn rejoin_through_the_trust_center(&mut self, now: u32) {
        self.bdb.rejoining = self.bdb.rejoining.map(|r| bdb::Rejoining { scanned: false, trust_center: true, ..r });
        self.restore_network();
        self.rejoin_parent(now);
    }

    pub(crate) fn rejoin_at_start(&mut self, now: u32) {
        self.hal.set_channel(self.nib.channel);
        self.hal.set_filter(self.nib.pan, self.nib.short);
        crate::fwlog!(self.hal, state(self.state, State::Rejoin, crate::fwlog::why::COLD_START));
        self.state = State::Rejoin;
        self.timer = now;
        self.bdb.rejoin_begins();
    }

    fn rejoin_timers(&mut self, now: u32) {
        match self.rejoin_wait {
            Some((secure, until, ..)) if due(now, until) => {
                self.rejoin_wait = None;
                self.rejoin_next(now, secure);
            }
            Some(_) => {}
            None if due(now, self.timer) => self.rejoin_parent(now),
            None => {}
        }
    }

    pub(crate) fn rejoin_scan(&mut self, now: u32) {
        self.bdb.rejoining = self.bdb.rejoining.map(|r| bdb::Rejoining { scanned: true, ..r });
        self.rejoin = Some(true);
        self.search_network(now);
    }

    fn rejoin_session_failed(&mut self, now: u32) {
        self.restore_network();
        crate::fwlog!(self.hal, state(self.state, State::Rejoin, crate::fwlog::why::NO_PARENT));
        self.state = State::Rejoin;
        self.timer = now.wrapping_add(self.bdb.rejoin_failed(self.nib.tclk_state != 2));
    }

    fn rejoined_at_start(&mut self, now: u32) {
        crate::fwlog!(self.hal, state(self.state, State::Up, crate::fwlog::why::REJOINED));
        self.state = State::Up;
        self.timers_fresh(now);
        self.heard_at = now;
        self.booted = now;
        self.log_event(super::diag::ev::UP, self.nib.short, self.nib.parent);
        self.resume_tclk(now);
        self.bdb.rejoined();
    }

    fn restore_network(&mut self) {
        if self.load_network() {
            self.hal.set_channel(self.nib.channel);
            self.hal.set_filter(self.nib.pan, self.nib.short);
        }
    }

    pub(crate) fn on_rejoin_response(&mut self, h: &nwk::Header, mac_src: u16, p: &[u8]) {
        let Some((secure, _, parent, depth)) = self.rejoin_wait else {
            self.readdressed(h, mac_src, p);
            return;
        };
        if mac_src != parent || p.len() < 4 || (h.security != secure && !self.routes()) {
            return;
        }
        let from_parent = match (h.src_ext, self.ext_of(parent)) {
            (Some(from), Some(known)) => from == known,
            _ => true,
        };
        if h.dst_ext.is_some_and(|e| e != self.ext) || !from_parent {
            return;
        }
        self.rejoin_wait = None;
        let short = u16::from_le_bytes([p[1], p[2]]);
        let now = self.hal.now_ms();
        if p[3] != 0 || short >= 0xFFF8 {
            self.rejoin_next(now, secure);
            return;
        }
        self.scan_found = [None; CANDIDATES];
        self.nib.short = short;
        self.nib.parent = parent;
        self.nib.depth = depth.saturating_add(1).min(15);
        match self.routes() {
            true => self.link_proven(parent),
            false => self.adopt_parent(parent, h.src_ext.unwrap_or(0), self.rx_signal.0),
        }
        self.hal.set_filter(self.nib.pan, short);
        if secure && self.state == State::Rejoin {
            self.rejoined_at_start(now);
        }
        if secure {
            self.store_network();
            match self.routes() {
                true => self.announce_at = Some(now.wrapping_add(50)),
                false => {
                    self.parent_regained();
                    self.device_announce();
                }
            }
            self.ask_for_timeout(now);
            self.window_open(now);
        } else {
            crate::fwlog!(self.hal, state(self.state, State::WaitKey, crate::fwlog::why::REJOINED));
            self.state = State::WaitKey;
            self.timer = now.wrapping_add(KEY_WAIT_MS);
            self.listen_while_joining();
            self.expect_answer(now);
        }
    }

    fn readdressed(&mut self, h: &nwk::Header, mac_src: u16, p: &[u8]) {
        let from_parent = !self.routes() && self.state == State::Up && mac_src == self.nib.parent && h.dst_ext == Some(self.ext);
        let known = h.src_ext.is_some_and(|from| self.ext_of(mac_src).is_none_or(|parent| parent == from));
        let (true, Some(&[lo, hi, 0])) = (from_parent && known, p.get(1..4)) else {
            return;
        };
        let (old, short) = (self.nib.short, u16::from_le_bytes([lo, hi]));
        if short >= 0xFFF8 || short == old {
            return;
        }
        crate::fwlog!(self.hal, address(old, short));
        let now = self.hal.now_ms();
        self.nib.short = short;
        self.hal.set_filter(self.nib.pan, short);
        self.store_network();
        self.announce_at = Some(now.wrapping_add(50 + self.hal.random() % 200));
    }

    fn back_home(&mut self, now: u32) {
        if self.load_network() {
            self.resume(now);
        } else {
            self.down(now);
        }
    }

    pub(crate) fn down(&mut self, now: u32) {
        crate::fwlog!(self.hal, state(self.state, State::Down, crate::fwlog::why::RETRY));
        self.state = State::Down;
        self.steering = 0;
        self.hal.set_filter(0xFFFF, 0xFFFF);
        let first = self.bdb.channel(0);
        self.nib.channel = first;
        self.hal.set_channel(first);
        self.timer = now.wrapping_add(RETRY_MS + self.hal.random() % 2000);
        self.bdb.off_network(); crate::fwlog!(if self.bdb.rounds == Some(0), self.hal, commissioning(self.bdb.status));
    }

    pub(crate) fn timers(&mut self, app: &mut impl Application, now: u32) {
        self.identify_timers(app, now);
        self.state_timers(app, now);
        self.poll_timers(now);
        if let Some(status) = self.bdb.finished.take() { crate::fwlog!(self.hal, commissioning(status));
            app.commissioned(&mut Cx::new(self), status);
        }
        let news = self.bdb.news.take().map(|n| match n {
            RejoinNews::Rejoined => Event::Rejoined,
            RejoinNews::Failed { retry_in_ms } => Event::RejoinFailed { retry_in_ms },
            RejoinNews::LinkKey { ok } => Event::LinkKeyExchange { ok },
        });
        if let Some(e) = news {
            app.event(&mut Cx::new(self), e);
        }
        if core::mem::take(&mut self.bdb.unpaired) {
            app.event(&mut Cx::new(self), Event::NeedsCommissioning);
        }
    }

    fn state_timers(&mut self, app: &mut impl Application, now: u32) {
        self.touchlink = self.touchlink.filter(|t| !due(now, t.until()));
        if self.state != State::Up {
            app.tick(&mut Cx::new(self), now);
        }
        if self.state != State::Up && !self.leave_rejoin && self.leave_at.is_some_and(|at| due(now, at)) {
            self.leave_network(app, now);
            return;
        }
        let touchlink = self.touchlink.filter(|_| self.searching.is_none());
        match self.state {
            State::Up => self.run_timers(app, now),
            State::Down if !self.bdb.steering() => {}
            State::Rejoin => self.rejoin_timers(now),
            _ if !due(now, self.timer) => {}
            State::Down | State::Scan if touchlink.is_some() => self.timer = touchlink.map_or(self.timer, |t| t.until()),
            State::Down => {
                crate::fwlog!(self.hal, state(self.state, State::Scan, crate::fwlog::why::JOIN));
                self.bdb.round_begins();
                self.timers_fresh(now);
                self.state = State::Scan;
                self.scan_index = 0;
                self.scan_found = [None; CANDIDATES];
                self.scan_next(now);
            }
            State::Scan => {
                let found = self.scan_found[0];
                let all = self.scan_index >= self.bdb.channel_count();
                if let Some(home) = self.searching {
                    if found.is_none() && !all {
                        self.scan_next(now);
                        return;
                    }
                    self.searching = None;
                    self.nib.channel = home;
                    self.hal.set_channel(home);
                    self.hal.set_filter(self.nib.pan, self.nib.short);
                    if let Some(r) = self.bdb.rejoining.filter(|_| !self.routes()) {
                        crate::fwlog!(self.hal, state(self.state, State::Rejoin, crate::fwlog::why::SEARCH));
                        self.state = State::Rejoin;
                        self.rejoin = None;
                        self.bdb.rejoining = Some(bdb::Rejoining { found: r.found || found.is_some(), ..r });
                        self.rejoin_next(now, self.rejoins_secured());
                        return;
                    }
                    crate::fwlog!(self.hal, state(self.state, State::Up, crate::fwlog::why::HOME_FOUND));
                    self.state = State::Up;
                    self.timers_fresh(now);
                    self.heard_at = now;
                    self.log_event(super::diag::ev::UP, self.nib.short, self.nib.parent);
                    let moved = found.is_some_and(|c| c.channel != home || c.beacon.pan != self.nib.pan);
                    match self.rejoin.take().or(moved.then_some(true)) {
                        Some(secure) => self.rejoin_next(now, secure),
                        None => self.scan_found = [None; CANDIDATES],
                    }
                } else if all || (self.scan_index == self.bdb.primary_count() && found.is_some()) {
                    self.join_next(now);
                } else {
                    self.scan_next(now);
                }
            }
            State::AssocPoll => {
                if self.poll_parent(Addr::Ext(self.ext)).delivered() {
                    crate::fwlog!(self.hal, state(self.state, State::AssocWait, crate::fwlog::why::POLLED));
                    self.state = State::AssocWait;
                    self.timer = now.wrapping_add(RESPONSE_WAIT_MS);
                } else {
                    self.join_failed(now);
                }
            }
            State::AssocWait => self.join_failed(now),
            State::WaitKey if self.steering == STEERING_JOINING => self.join_failed(now),
            State::WaitKey if !self.routes() && self.bdb.rejoining.is_some() => self.rejoin_session_failed(now),
            State::WaitKey => self.back_home(now),
        }
    }

    pub(crate) fn data_request(&mut self, src: Addr) -> crate::hal::TxStatus {
        let mut f = Buf::new();
        mac::Header {
            frame_type: mac::FRAME_CMD,
            security: false,
            pending: false,
            ack_request: true,
            seq: self.next_mac_seq(),
            dst_pan: self.nib.pan,
            dst: Addr::Short(self.rejoin_wait.map_or(self.nib.parent, |w| w.2)),
            src_pan: self.nib.pan,
            src,
        }
        .write(&mut f);
        f.u8(mac::CMD_DATA_REQ);
        self.mac_transmit(f.as_slice())
    }

    fn join_failed(&mut self, now: u32) {
        self.bdb.join_failed(self.nib.ext_pan);
        self.join_next(now);
    }

    fn join_next(&mut self, now: u32) {
        match self.candidate_take() {
            Some(c) => self.associate(now, &c),
            None if self.scan_index < self.bdb.channel_count() => {
                crate::fwlog!(self.hal, state(self.state, State::Scan, crate::fwlog::why::NEXT_CHANNEL));
                self.state = State::Scan;
                self.scan_next(now);
            }
            None => {
                self.down(now);
                self.bdb.round_over();
            }
        }
    }

    fn scan_next(&mut self, now: u32) {
        let channel = self.bdb.channel(self.scan_index);
        self.scan_index += 1;
        crate::fwlog!(self.hal, scan(channel));
        self.nib.channel = channel;
        self.hal.set_channel(channel);
        self.listen_while_joining();
        if self.searching.is_none() {
            self.hal.set_filter(0xFFFF, 0xFFFF);
        }
        let mut f = Buf::new();
        mac::Header {
            frame_type: mac::FRAME_CMD,
            security: false,
            pending: false,
            ack_request: false,
            seq: self.next_mac_seq(),
            dst_pan: 0xFFFF,
            dst: Addr::Short(0xFFFF),
            src_pan: 0,
            src: Addr::None,
        }
        .write(&mut f);
        f.u8(mac::CMD_BEACON_REQ);
        self.mac_transmit(f.as_slice());
        self.timer = self.hal.now_ms().wrapping_add(SCAN_MS);
        let _ = now;
    }

    pub(crate) fn on_beacon(&mut self, h: &mac::Header, payload: &[u8], lqi: u8) {
        let Some(b) = mac::Beacon::parse(h, payload) else {
            return;
        };
        if self.state == State::Up {
            if b.pan == self.nib.pan && b.ext_pan != self.nib.ext_pan && b.ext_pan != 0 {
                self.report_pan_conflict();
            }
            return;
        }
        if self.state != State::Scan {
            return;
        }
        crate::fwlog!(self.hal, beacon(self.nib.channel, lqi, b.short, b.pan, b.permit_join));
        if self.searching.is_some() {
            let newer = (b.update_id.wrapping_sub(self.nib.update_id) as i8) > 0;
            if b.ext_pan != self.nib.ext_pan || (b.pan != self.nib.pan && !newer) {
                return;
            }
            if !self.routes() && !b.room_for(self.role()) {
                return;
            }
        } else if b.stack_profile != 2 || !b.permit_join || !b.room_for(self.role()) || b.pan == 0xFFFF || self.bdb.passed_over(b.ext_pan) {
            return;
        }
        self.candidate_add(Candidate { channel: self.nib.channel, lqi, beacon: b });
    }

    fn associate(&mut self, now: u32, c: &Candidate) {
        let tclk = self.nib.tclk;
        self.nib = Nib::empty();
        self.forget_parent_information();
        let _ = tclk;
        self.nib.tclk = DEFAULT_TCLK;
        self.nib.channel = c.channel;
        self.nib.pan = c.beacon.pan;
        self.nib.parent = c.beacon.short;
        self.nib.ext_pan = c.beacon.ext_pan;
        self.nib.update_id = c.beacon.update_id;
        self.nib.depth = c.beacon.depth.saturating_add(1).min(15);
        self.join_lqi = c.lqi;
        crate::fwlog!(self.hal, join_try(c.channel, c.lqi, c.beacon.short, c.beacon.pan));
        self.steering = STEERING_JOINING;
        self.hal.set_channel(c.channel);
        self.hal.set_filter(c.beacon.pan, 0xFFFF);
        let mut f = Buf::new();
        mac::Header {
            frame_type: mac::FRAME_CMD,
            security: false,
            pending: false,
            ack_request: true,
            seq: self.next_mac_seq(),
            dst_pan: c.beacon.pan,
            dst: Addr::Short(c.beacon.short),
            src_pan: 0xFFFF,
            src: Addr::Ext(self.ext),
        }
        .write(&mut f);
        f.u8(mac::CMD_ASSOC_REQ);
        f.u8(self.capability());
        if self.mac_transmit(f.as_slice()) .delivered() {
            crate::fwlog!(self.hal, state(self.state, State::AssocPoll, crate::fwlog::why::ASSOCIATING));
            self.state = State::AssocPoll;
            self.timer = self.hal.now_ms().wrapping_add(RESPONSE_WAIT_MS);
        } else {
            self.join_failed(now);
        }
    }

    pub(crate) fn on_mac_command(&mut self, h: &mac::Header, payload: &[u8]) {
        match payload.first() {
            Some(&mac::CMD_ASSOC_RSP) if self.state == State::AssocWait => {
                if h.dst != Addr::Ext(self.ext) || payload.len() < 4 {
                    return;
                }
                let short = u16::from_le_bytes([payload[1], payload[2]]);
                let now = self.hal.now_ms();
                if payload[3] != 0 || short >= 0xFFF8 {
                    crate::fwlog!(self.hal, join_refused(payload[3], self.nib.parent));
                    self.join_failed(now);
                    return;
                }
                self.nib.short = short;
                self.hal.set_filter(self.nib.pan, short);
                self.clear_tables();
                let parent_ext = if let Addr::Ext(e) = h.src { e } else { 0 };
                match self.routes() {
                    true => {
                        if let Some(n) = self.neighbors.first_mut() {
                            *n = Neighbor { used: true, short: self.nib.parent, ext: parent_ext, lqi: self.join_lqi, ..Neighbor::EMPTY };
                        }
                    }
                    false => self.adopt_parent(self.nib.parent, parent_ext, self.join_lqi),
                }
                crate::fwlog!(self.hal, parent(self.join_lqi, self.nib.parent));
                self.link_proven(self.nib.parent);
                self.tc_fc_next = 0;
                crate::fwlog!(self.hal, associated(short, self.nib.parent));
                crate::fwlog!(self.hal, state(self.state, State::WaitKey, crate::fwlog::why::ASSOCIATED));
                self.state = State::WaitKey;
                self.timer = now.wrapping_add(KEY_WAIT_MS);
            }
            Some(&(mac::CMD_ASSOC_REQ | mac::CMD_DATA_REQ | mac::CMD_ORPHAN | mac::CMD_BEACON_REQ)) if !self.routes() => {}
            Some(&mac::CMD_ASSOC_REQ) if self.state == State::Up => {
                if let (Addr::Short(dst), Addr::Ext(ext), Some(&capability)) = (h.dst, h.src, payload.get(1)) {
                    if dst == self.nib.short && h.dst_pan == self.nib.pan {
                        self.on_association_request(ext, capability);
                    }
                }
            }
            Some(&mac::CMD_DATA_REQ) if self.state == State::Up => {
                if h.dst == Addr::Short(self.nib.short) && h.dst_pan == self.nib.pan {
                    self.on_data_request(h.src);
                }
            }
            Some(&mac::CMD_ORPHAN) if self.state == State::Up => {
                if let Addr::Ext(ext) = h.src {
                    self.on_orphan(ext);
                }
            }
            Some(&mac::CMD_BEACON_REQ) if self.state == State::Up && self.beacon_at.is_none() => {
                let now = self.hal.now_ms();
                self.beacon_at = Some(now.wrapping_add(4 + self.hal.random() % 28));
            }
            _ => {}
        }
    }

    fn report_pan_conflict(&mut self) {
        let now = self.hal.now_ms();
        if self.pan_report_at.is_some() || self.manager == self.nib.short {
            return;
        }
        self.pan_report_at = Some(now.wrapping_add(PAN_REPORT_QUIET_MS));
        let h = self.new_header(nwk::FRAME_CMD, self.manager, nwk::DEFAULT_RADIUS);
        let mut p = Buf::new();
        p.u8(nwk::CMD_NETWORK_REPORT);
        p.u8(0x01);
        p.u64(self.nib.ext_pan);
        p.u16(self.nib.pan);
        self.nwk_send(&h, p.as_slice());
    }

    pub(crate) fn send_beacon(&mut self) {
        let permit_join = self.permit_open();
        let b = mac::Beacon {
            pan: self.nib.pan,
            short: self.nib.short,
            permit_join,
            pan_coordinator: false,
            stack_profile: 2,
            protocol_version: 2,
            router_capacity: self.has_child_room(),
            end_device_capacity: self.has_end_device_room(),
            depth: self.nib.depth,
            ext_pan: self.nib.ext_pan,
            update_id: self.nib.update_id,
        };
        let mut f = Buf::new();
        b.write(self.next_mac_seq(), &mut f);
        self.mac_transmit(f.as_slice());
    }

    #[allow(clippy::too_many_arguments)] #[cfg(feature = "touchlink-target")]
    pub(crate) fn adopt_network(&mut self, app: &mut impl Application, now: u32, channel: u8, pan: u16, ext_pan: u64, update_id: u8, short: u16, key: [u8; 16]) {
        if self.state == State::Up {
            self.send_leave();
        }
        self.leave_network(app, now);
        self.nib.channel = channel;
        self.nib.pan = pan;
        self.nib.ext_pan = ext_pan;
        self.nib.update_id = update_id;
        self.nib.short = short;
        self.nib.key = key;
        self.nib.key_seq = 0;
        self.nib.tc_ext = super::NO_TRUST_CENTER;
        self.hal.set_channel(channel);
        self.hal.set_filter(pan, short);
        self.network_up(now);
        self.bdb.finish(CommissioningStatus::Success);
        self.bdb.join_key = Some(JoinLinkKey::Touchlink);
    }

    pub(crate) fn network_up(&mut self, now: u32) {
        if self.nib.tc_ext == super::NO_TRUST_CENTER {
            self.nib.tclk_state = 3;
        }
        self.key = Aes128::with_engine(&self.nib.key, H::AES);
        crate::fwlog!(self.hal, state(self.state, State::Up, crate::fwlog::why::NETWORK_KEY));
        crate::fwlog!(self.hal, network(self.nib.channel, self.nib.depth, self.nib.short, self.nib.pan, self.nib.update_id));
        self.state = State::Up;
        self.timers_fresh(now);
        self.heard_at = now;
        self.pan_report_at = None;
        self.stats.joins = self.stats.joins.wrapping_add(1);
        self.log_event(super::diag::ev::UP, self.nib.short, self.nib.parent);
        self.scan_found = [None; CANDIDATES];
        if self.steering == STEERING_JOINING && self.nib.tclk_state == 3 {
            self.steering = STEERING_OPEN_DUE;
        }
        self.store_network();
        self.announce_at = Some(now.wrapping_add(50));
        self.routing_start(now, 1000);
        self.tclk_step = if self.nib.tclk_state == 0 { 1 } else { 0 };
        self.tclk_tries = 0;
        self.tclk_at = now.wrapping_add(500);
        self.unknown_key_frames = 0;
        self.ask_for_timeout(now);
        self.window_open(now);
        if !self.routes() && self.bdb.rejoining.is_some() {
            self.booted = now;
            self.parent_regained();
            self.bdb.rejoined();
        }
    }

    pub(crate) fn take_network_key(&mut self, key: [u8; 16], seq: u8) {
        if !self.routes() && self.bdb.rejoining.is_some() && self.nib.tc_ext != 0 && seq != self.nib.key_seq {
            let next = seq == self.nib.key_seq.wrapping_add(1);
            (self.nib.alt_key, self.nib.alt_seq, self.nib.alt_valid, self.nib.alt_old) = (self.nib.key, self.nib.key_seq, next, true);
            self.upstream.forget_counters(seq);
            self.bdb.key_changed();
        }
        self.nib.key = key;
        self.nib.key_seq = seq;
    }

    pub(crate) fn steering_done(&mut self) {
        match self.steering {
            STEERING_JOINING => self.steering = STEERING_OPEN_DUE,
            _ => self.bdb.news = Some(RejoinNews::LinkKey { ok: true }),
        }
    }

    pub(crate) fn open_after_join(&mut self, now: u32) {
        self.steering = 0;
        if self.routes() {
            self.permit_join_until(Some(now.wrapping_add(bdb::MIN_COMMISSIONING_TIME_S as u32 * 1000)));
        }
        self.zdo_permit_joining_request(bdb::MIN_COMMISSIONING_TIME_S);
        self.bdb.finish(CommissioningStatus::Success);
    }
    #[doc = include_str!("../../docs/core-commission.md")]
    pub fn commission(&mut self, mode: Mode) {
        match mode {
            Mode::Steering => {
                self.bdb.begin(); crate::fwlog!(self.hal, commissioning(self.bdb.status));
                match self.is_on_a_network() {
                    true => self.steering = STEERING_OPEN_DUE,
                    false if self.state == State::Down => self.timer = self.hal.now_ms(),
                    false => {}
                }
            }
            #[cfg(feature = "finding-binding")]
            Mode::FindingBinding { ep } => self.fb_start(ep, None),
            #[cfg(all(feature = "finding-binding", feature = "groups"))]
            Mode::FindingBindingGroup { ep, group } => self.fb_start(ep, Some(group)),
        }
    }

    pub fn commissioning_status(&self) -> CommissioningStatus {
        self.bdb.status
    }

    pub fn join_link_key_type(&self) -> Option<JoinLinkKey> {
        self.bdb.join_key
    }

    pub fn tclk_attempts(&self) -> u8 {
        self.tclk_tries
    }

    fn tclk_failed(&mut self, now: u32) {
        crate::fwlog!(self.hal, tclk(3));
        self.tclk_step = 0;
        if self.steering == STEERING_JOINING {
            self.bdb.finish(CommissioningStatus::TclkExFailure);
            self.leave_rejoin = false;
            self.leave_at = Some(now);
        } else {
            self.bdb.link_key_sessions = self.bdb.link_key_sessions.saturating_add(1);
            self.bdb.news = Some(RejoinNews::LinkKey { ok: false });
        }
    }

    pub(crate) fn resume(&mut self, now: u32) {
        self.heard_at = now;
        self.hal.set_channel(self.nib.channel);
        self.hal.set_filter(self.nib.pan, self.nib.short);
        crate::fwlog!(self.hal, state(self.state, State::Up, crate::fwlog::why::RESUMED));
        crate::fwlog!(self.hal, network(self.nib.channel, self.nib.depth, self.nib.short, self.nib.pan, self.nib.update_id));
        self.state = State::Up;
        self.timers_fresh(now);
        self.announce_at = Some(now.wrapping_add(200 + self.hal.random() % 300));
        self.booted = now;
        if self.routes() {
            self.parent_annce_resume(now);
        }
        self.routing_start(now, RESUME_LINK_STATUS_MS);
        self.arm_keepalive_now(now);
        self.resume_tclk(now);
    }

    fn resume_tclk(&mut self, now: u32) {
        self.tclk_tries = 0;
        self.tclk_at = now.wrapping_add(1000);
        self.tclk_step = match (self.nib.tclk_state, self.bdb.link_key_sessions < bdb::LINK_KEY_SESSIONS_MAX) {
            (0, true) => 1,
            (1, true) => 5,
            _ => 0,
        };
    }

    pub(crate) fn leave_network(&mut self, app: &mut impl Application, now: u32) {
        self.frag.reset();
        self.log_event(super::diag::ev::LEFT, self.nib.short, 0);
        self.hal.nv_erase();
        app.factory_reset(&mut Cx::new(self));
        self.store_counters();
        self.diag_keep();
        self.reports[super::reporting::DEFAULT_REPORTS..].fill(super::Report::EMPTY);
        self.nib = Nib::empty();
        self.leave_parent();
        self.clear_tables();
        self.leave_upstream();
        self.groups = [0; super::GROUP_TABLE];
        self.bindings = [super::Binding::EMPTY; super::BINDINGS];
        self.gp.reset();
        self.fb.reset();
        self.parent.reset();
        self.hal.indirect_pending(&[], &[]);
        self.addr_map = [(0, 0xFFFF); super::ADDR_MAP];
        self.manager = 0x0000;
        self.reset_default_reports();
        self.tclk_step = 0;
        self.announce_at = None;
        self.beacon_at = None;
        self.searching = None;
        self.rejoin = None;
        self.rejoin_wait = None;
        self.bdb.rejoining = None;
        self.leave_rejoin = false;
        self.leave_at = None;
        self.channel_at = None;
        self.pan_at = None;
        self.conflict_due = None;
        self.down(now);
    }

    fn clear_tables(&mut self) {
        self.neighbors = [Neighbor::EMPTY; super::NEIGHBORS];
        self.upstream.forget();
        self.routing.reset();
        self.seen = [super::Seen::EMPTY; super::BTT];
        self.aps_dups = [super::Seen::EMPTY; super::APS_DUPS];
    }

    pub(crate) fn tclk_timers(&mut self, now: u32) {
        if self.tclk_step == 0 || !due(now, self.tclk_at) {
            return;
        }
        self.tclk_step -= self.tclk_step.is_multiple_of(2) as u8;
        if self.tclk_tries >= self.bdb.config.tclk_attempts_max {
            self.tclk_failed(now);
            return;
        }
        self.tclk_tries += 1;
        match self.tclk_step {
            1 => self.zdo_node_desc_request(),
            3 => self.aps_request_key(),
            _ => self.aps_verify_key(),
        }
        self.tclk_step += 1;
        self.tclk_at = now.wrapping_add(bdb::TC_LINK_KEY_EXCHANGE_TIMEOUT_MS);
        self.expect_answer(now);
    }

    pub(crate) fn tclk_advance(&mut self, to: u8) {
        self.tclk_step = to;
        self.tclk_tries = 0;
        self.tclk_at = self.hal.now_ms();
    }

    pub(crate) fn tclk_refused(&mut self) {
        let now = self.hal.now_ms();
        self.tclk_failed(now);
    }
}

#[cfg(test)]
mod tests;
