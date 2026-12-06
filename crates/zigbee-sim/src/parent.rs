use std::collections::HashMap;

use zigbee::aes::Aes128;
use zigbee::crypto;
use zigbee::hal::TxStatus;
use zigbee::mac::{self, Addr};
use zigbee::nwk;
use zigbee::util::Buf;

use super::{nonce, Shared, NWK_KEY, TCLK};

pub const PARENT_PAN: u16 = 0x2B73;
pub const PARENT_EXT_PAN: u64 = 0xEEEE_EEEE_EEEE_EEEE;
pub const PERSISTENCE_MS: u32 = 7_500;
pub const DEFAULT_TIMEOUT: u8 = 8;
pub const CAP_RX_ON: u8 = 0x08;
pub const KEEPALIVE_POLL: u8 = 0x01;
pub const KEEPALIVE_TIMEOUT_REQUEST: u8 = 0x02;
pub const LEAVE_REQUEST_REJOIN: u8 = 0x60;
pub const MGMT_LEAVE_REJOIN: u8 = 0x80;
pub const STATUS_INCORRECT_VALUE: u8 = 0x01;
pub const STATUS_PAN_AT_CAPACITY: u8 = 0x01;
pub const ZDO_DEVICE_ANNCE: u16 = 0x0013;
pub const ZDO_NODE_DESC_REQ: u16 = 0x0002;
pub const ZDO_MGMT_LEAVE_REQ: u16 = 0x0034;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LeaveForm {
    Nwk,
    Mgmt,
}

pub fn timeout_ms(value: u8) -> Option<u32> {
    match value {
        0 => Some(10_000),
        1..=14 => Some(60_000 << value),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Child {
    pub ext: u64,
    pub short: u16,
    pub rx_on: bool,
    pub announced: bool,
    pub heard_at: u32,
    pub timeout_ms: u32,
}

#[derive(Clone, Debug)]
pub struct Held {
    pub at: u32,
    pub dst: Addr,
    pub frame_type: u8,
    pub body: Vec<u8>,
}

pub struct Parent {
    pub air: Shared,
    pub id: usize,
    pub short: u16,
    pub ext: u64,
    pub pan: u16,
    pub ext_pan: u64,
    pub key: [u8; 16],
    pub key_seq: u8,
    pub link_key: [u8; 16],
    pub permit_join: bool,
    pub stack_revision: u16,
    pub parent_info: Option<u8>,
    pub timeout_status: Option<u8>,
    pub persistence_ms: u32,
    pub child_timeout_ms: Option<u32>,
    pub leave: LeaveForm,
    pub ignore_associations: bool,
    pub association_status: u8,
    pub router_capacity: bool,
    pub end_device_capacity: bool,
    pub refuse_rejoin: bool,
    pub ignore_rejoin: bool,
    pub rejoin_address: Option<u16>,
    pub release_delay_ms: u32,
    pub withhold_key: bool,
    pub children: Vec<Child>,
    pub held: Vec<Held>,
    pub expired: Vec<Held>,
    pub handed: Vec<(u32, Addr, bool, TxStatus)>,
    pub forgotten: Vec<Child>,
    pub rx: Vec<(u16, nwk::Header, Vec<u8>)>,
    pub timeout_requests: Vec<(u16, u8, u8)>,
    pub rejoins: Vec<(u16, u64, bool)>,
    pub leaves: Vec<(u16, LeaveForm)>,
    fc: u32,
    aps_fc: u32,
    seq: u8,
    next_short: u16,
    releases: Vec<(u32, Addr)>,
    keys_due: Vec<(u32, u16)>,
    fc_in: HashMap<u64, u32>,
}

impl Parent {
    pub fn new(air: &Shared, short: u16) -> Parent {
        let ext = 0x0012_4B00_0000_00F0 + air.borrow().ports.len() as u64;
        let id = air.borrow_mut().add_port(ext);
        {
            let mut a = air.borrow_mut();
            a.ports[id].pan = PARENT_PAN;
            a.ports[id].short = short;
            a.ports[id].poll_children = Some(vec![]);
        }
        Parent {
            air: air.clone(),
            id,
            short,
            ext,
            pan: PARENT_PAN,
            ext_pan: PARENT_EXT_PAN,
            key: NWK_KEY,
            key_seq: 0,
            link_key: TCLK,
            permit_join: true,
            stack_revision: 20,
            parent_info: Some(KEEPALIVE_POLL | KEEPALIVE_TIMEOUT_REQUEST),
            timeout_status: None,
            persistence_ms: PERSISTENCE_MS,
            child_timeout_ms: None,
            leave: LeaveForm::Nwk,
            ignore_associations: false,
            association_status: 0x00,
            router_capacity: true,
            end_device_capacity: true,
            refuse_rejoin: false,
            ignore_rejoin: false,
            rejoin_address: None,
            release_delay_ms: 0,
            withhold_key: false,
            children: vec![],
            held: vec![],
            expired: vec![],
            handed: vec![],
            forgotten: vec![],
            rx: vec![],
            timeout_requests: vec![],
            rejoins: vec![],
            leaves: vec![],
            fc: 1,
            aps_fc: 1,
            seq: 0x80,
            next_short: short.wrapping_add(0x0101),
            releases: vec![],
            keys_due: vec![],
            fc_in: HashMap::new(),
        }
    }

    fn now(&self) -> u32 {
        self.air.borrow().now
    }

    fn next_seq(&mut self) -> u8 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    pub fn child(&self, short: u16) -> Option<&Child> {
        self.children.iter().find(|c| c.short == short)
    }

    pub fn child_by_ext(&self, ext: u64) -> Option<&Child> {
        self.children.iter().find(|c| c.ext == ext)
    }

    pub fn held_for(&self, dst: Addr) -> usize {
        self.held.iter().filter(|h| h.dst == dst).count()
    }

    fn sync(&self) {
        let mut a = self.air.borrow_mut();
        let port = &mut a.ports[self.id];
        let shorts = self.held.iter().filter_map(|h| if let Addr::Short(s) = h.dst { Some(s) } else { None });
        let exts = self.held.iter().filter_map(|h| if let Addr::Ext(e) = h.dst { Some(e) } else { None });
        port.pending = (shorts.collect(), exts.collect());
        port.poll_children = Some(self.children.iter().map(|c| c.short).collect());
    }

    fn mac_frame(&mut self, frame_type: u8, dst: Addr, pending: bool, body: &[u8]) -> Vec<u8> {
        let src = if matches!(dst, Addr::Ext(_)) { Addr::Ext(self.ext) } else { Addr::Short(self.short) };
        let mut f = Buf::new();
        mac::Header {
            frame_type,
            security: false,
            pending,
            ack_request: dst != Addr::Short(0xFFFF),
            seq: self.next_seq(),
            dst_pan: self.pan,
            dst,
            src_pan: self.pan,
            src,
        }
        .write(&mut f);
        f.bytes(body);
        assert!(f.ok(), "parent frame too long");
        f.as_slice().to_vec()
    }

    fn tx(&mut self, mpdu: &[u8]) -> TxStatus {
        self.air.borrow_mut().transmit(self.id, mpdu)
    }

    fn hold(&mut self, dst: Addr, frame_type: u8, body: Vec<u8>) {
        let at = self.now();
        self.held.push(Held { at, dst, frame_type, body });
        self.sync();
    }

    fn deliver(&mut self, short: u16, frame_type: u8, body: Vec<u8>) {
        match self.child(short) {
            Some(c) if !c.rx_on => self.hold(Addr::Short(short), frame_type, body),
            _ => {
                let f = self.mac_frame(frame_type, Addr::Short(short), false, &body);
                self.tx(&f);
            }
        }
    }

    pub fn nwk_frame(&mut self, h: nwk::Header, payload: &[u8]) -> Vec<u8> {
        let mut f = Buf::new();
        h.write(&mut f);
        if h.security {
            let fc = self.fc;
            self.fc += 1;
            nwk::secure(&Aes128::new(&self.key), self.key_seq, self.ext, fc, &mut f, 0, payload);
        } else {
            f.bytes(payload);
        }
        assert!(f.ok(), "parent NWK frame too long");
        f.as_slice().to_vec()
    }

    pub fn header(&mut self, frame_type: u8, dst: u16) -> nwk::Header {
        let seq = self.next_seq();
        let mut h = nwk::Header::new(frame_type, dst, self.short, 1, seq);
        if frame_type == nwk::FRAME_CMD {
            h.src_ext = Some(self.ext);
        }
        h
    }

    pub fn nwk_data(&mut self, child: u16, aps: &[u8]) {
        let h = self.header(nwk::FRAME_DATA, child);
        let body = self.nwk_frame(h, aps);
        self.deliver(child, mac::FRAME_DATA, body);
    }

    pub fn nwk_command(&mut self, child: u16, payload: &[u8]) {
        let h = self.header(nwk::FRAME_CMD, child);
        let body = self.nwk_frame(h, payload);
        self.deliver(child, mac::FRAME_DATA, body);
    }

    pub fn nwk_command_as(&mut self, src: u16, child: u16, payload: &[u8]) {
        let mut h = self.header(nwk::FRAME_CMD, child);
        h.src = src;
        let body = self.nwk_frame(h, payload);
        self.deliver(child, mac::FRAME_DATA, body);
    }

    pub fn broadcast_command_as(&mut self, src: u16, dst: u16, payload: &[u8]) {
        let mut h = self.header(nwk::FRAME_CMD, dst);
        h.src = src;
        let body = self.nwk_frame(h, payload);
        let f = self.mac_frame(mac::FRAME_DATA, Addr::Short(0xFFFF), false, &body);
        self.tx(&f);
    }

    fn aps_frame(&mut self, cluster: u16, profile: u16, endpoint: u8, payload: &[u8]) -> Vec<u8> {
        let mut f = vec![0x00, endpoint];
        f.extend_from_slice(&cluster.to_le_bytes());
        f.extend_from_slice(&profile.to_le_bytes());
        f.push(endpoint);
        f.push(self.next_seq());
        f.extend_from_slice(payload);
        f
    }

    pub fn zcl(&mut self, child: u16, cluster: u16, frame_control: u8, cmd: u8, payload: &[u8]) -> u8 {
        let seq = self.next_seq();
        let mut zcl = vec![frame_control, seq, cmd];
        zcl.extend_from_slice(payload);
        let aps = self.aps_frame(cluster, 0x0104, 1, &zcl);
        self.nwk_data(child, &aps);
        seq
    }

    fn zdo(&mut self, child: u16, cluster: u16, payload: &[u8]) {
        let aps = self.aps_frame(cluster, 0x0000, 0, payload);
        self.nwk_data(child, &aps);
    }

    fn transport_key(&mut self, short: u16) {
        let Some(ext) = self.child(short).map(|c| c.ext) else {
            return;
        };
        let mut body = vec![0x05, 0x01];
        body.extend_from_slice(&self.key);
        body.push(self.key_seq);
        body.extend_from_slice(&ext.to_le_bytes());
        body.extend_from_slice(&self.ext.to_le_bytes());
        let key = crypto::hmac_mmo(&self.link_key, &[0x00]);
        let counter = self.aps_fc;
        self.aps_fc += 1;
        let sc = 2 << 3 | 0x20;
        let mut aps = vec![0x21, self.next_seq(), sc | 5];
        aps.extend_from_slice(&counter.to_le_bytes());
        aps.extend_from_slice(&self.ext.to_le_bytes());
        let body_at = aps.len();
        let n = body.len();
        aps.extend_from_slice(&body);
        aps.extend_from_slice(&[0; 4]);
        let (head, tail) = aps.split_at_mut(body_at);
        crypto::ccm_encrypt(&Aes128::new(&key), &nonce(self.ext, counter, sc | 5), head, tail, n).unwrap();
        aps[2] = sc;
        let mut h = self.header(nwk::FRAME_DATA, short);
        h.security = false;
        let frame = self.nwk_frame(h, &aps);
        self.deliver(short, mac::FRAME_DATA, frame);
    }

    pub fn next_event(&self, now: u32) -> u32 {
        if !self.air.borrow().ports[self.id].queue.is_empty() {
            return now.wrapping_add(1);
        }
        let persistence = self.persistence_ms;
        let expiries = self.held.iter().map(|h| h.at.wrapping_add(persistence));
        let ages = self.parent_info.is_some() || self.child_timeout_ms.is_some();
        let forced = self.child_timeout_ms;
        let aging = self.children.iter().filter(|_| ages).map(|c| c.heard_at.wrapping_add(forced.unwrap_or(c.timeout_ms)).wrapping_add(1));
        let releases = self.releases.iter().map(|r| r.0);
        let keys = self.keys_due.iter().map(|k| k.0);
        let after = |t: u32| if (t.wrapping_sub(now) as i32) > 0 { t } else { now.wrapping_add(1) };
        expiries.chain(aging).chain(releases).chain(keys).map(after).min_by_key(|t| t.wrapping_sub(now)).unwrap_or(now.wrapping_add(u32::MAX / 2))
    }

    pub fn poll(&mut self) {
        loop {
            let next = self.air.borrow_mut().ports[self.id].queue.pop_front();
            let Some((frame, _)) = next else {
                break;
            };
            self.on_frame(&frame);
        }
        let now = self.now();
        let persistence = self.persistence_ms;
        let (gone, kept): (Vec<Held>, Vec<Held>) = self.held.drain(..).partition(|h| now.wrapping_sub(h.at) >= persistence);
        self.held = kept;
        self.expired.extend(gone);
        let forced = self.child_timeout_ms;
        let ages = self.parent_info.is_some() || forced.is_some();
        let (aged, alive): (Vec<Child>, Vec<Child>) =
            self.children.drain(..).partition(|c| ages && now.wrapping_sub(c.heard_at) > forced.unwrap_or(c.timeout_ms));
        self.children = alive;
        for c in &aged {
            self.held.retain(|h| h.dst != Addr::Short(c.short) && h.dst != Addr::Ext(c.ext));
        }
        self.forgotten.extend(aged);
        while let Some(i) = self.releases.iter().position(|r| now.wrapping_sub(r.0) as i32 >= 0) {
            let (_, dst) = self.releases.remove(i);
            self.release(dst);
        }
        while let Some(i) = self.keys_due.iter().position(|k| now.wrapping_sub(k.0) as i32 >= 0) {
            let (_, short) = self.keys_due.remove(i);
            if !self.withhold_key {
                self.transport_key(short);
            }
        }
        self.sync();
    }

    fn release(&mut self, dst: Addr) {
        let Some(i) = self.held.iter().position(|h| h.dst == dst) else {
            return;
        };
        let held = self.held.remove(i);
        let more = self.held.iter().any(|h| h.dst == dst);
        let f = self.mac_frame(held.frame_type, dst, more, &held.body);
        let status = self.tx(&f);
        let now = self.now();
        self.handed.push((now, dst, more, status));
        if let (true, Some(&mac::CMD_ASSOC_RSP), Addr::Ext(ext)) = (status.delivered(), held.body.first(), dst) {
            if let Some(short) = self.child_by_ext(ext).map(|c| c.short) {
                self.keys_due.push((now.wrapping_add(30), short));
            }
        }
        self.sync();
    }

    fn heard(&mut self, short: u16, poll: bool) {
        let keeps_alive = !poll || self.parent_info.is_none_or(|i| i & KEEPALIVE_POLL != 0);
        let now = self.now();
        if let Some(c) = self.children.iter_mut().find(|c| c.short == short).filter(|_| keeps_alive) {
            c.heard_at = now;
        }
    }

    fn on_frame(&mut self, mpdu: &[u8]) {
        let Some((h, off)) = mac::Header::parse(mpdu) else {
            return;
        };
        let payload = &mpdu[off..];
        match (h.frame_type, payload.first()) {
            (mac::FRAME_CMD, Some(&mac::CMD_BEACON_REQ)) => self.beacon(),
            (mac::FRAME_CMD, Some(&mac::CMD_ASSOC_REQ)) => {
                if let (Addr::Ext(ext), Some(&cap)) = (h.src, payload.get(1)) {
                    self.on_association_request(ext, cap);
                }
            }
            (mac::FRAME_CMD, Some(&mac::CMD_DATA_REQ)) => self.on_data_request(h.src),
            (mac::FRAME_DATA, _) => {
                if let Addr::Short(src) = h.src {
                    self.heard(src, false);
                    self.on_nwk(src, payload);
                }
            }
            _ => {}
        }
    }

    fn beacon(&mut self) {
        let b = mac::Beacon {
            pan: self.pan,
            short: self.short,
            permit_join: self.permit_join,
            pan_coordinator: self.short == 0,
            stack_profile: 2,
            protocol_version: 2,
            router_capacity: self.router_capacity,
            end_device_capacity: self.end_device_capacity,
            depth: (self.short != 0) as u8,
            ext_pan: self.ext_pan,
            update_id: 0,
        };
        let mut f = Buf::new();
        let seq = self.next_seq();
        b.write(seq, &mut f);
        self.tx(f.as_slice());
    }

    fn on_association_request(&mut self, ext: u64, cap: u8) {
        if !self.permit_join || self.ignore_associations {
            return;
        }
        if self.association_status != 0x00 {
            let body = vec![mac::CMD_ASSOC_RSP, 0xFF, 0xFF, self.association_status];
            self.hold(Addr::Ext(ext), mac::FRAME_CMD, body);
            return;
        }
        let short = match self.child_by_ext(ext) {
            Some(c) => c.short,
            None => {
                let s = self.next_short;
                self.next_short = self.next_short.wrapping_add(0x0101);
                s
            }
        };
        self.children.retain(|c| c.ext != ext);
        let now = self.now();
        let timeout_ms = timeout_ms(DEFAULT_TIMEOUT).unwrap();
        self.children.push(Child { ext, short, rx_on: cap & CAP_RX_ON != 0, announced: false, heard_at: now, timeout_ms });
        self.fc_in.remove(&ext);
        let mut body = vec![mac::CMD_ASSOC_RSP];
        body.extend_from_slice(&short.to_le_bytes());
        body.push(0x00);
        self.hold(Addr::Ext(ext), mac::FRAME_CMD, body);
    }

    fn on_data_request(&mut self, src: Addr) {
        if let Addr::Short(s) = src {
            if self.child(s).is_none() {
                self.tell_to_rejoin(s);
            }
            self.heard(s, true);
        }
        if self.held_for(src) == 0 {
            return;
        }
        let at = self.now().wrapping_add(self.release_delay_ms);
        match self.release_delay_ms {
            0 => self.release(src),
            _ => self.releases.push((at, src)),
        }
    }

    fn tell_to_rejoin(&mut self, stranger: u16) {
        if self.held_for(Addr::Short(stranger)) > 0 {
            return;
        }
        self.leaves.push((stranger, self.leave));
        let body = match self.leave {
            LeaveForm::Nwk => {
                let h = self.header(nwk::FRAME_CMD, stranger);
                self.nwk_frame(h, &[nwk::CMD_LEAVE, LEAVE_REQUEST_REJOIN])
            }
            LeaveForm::Mgmt => {
                let seq = self.next_seq();
                let mut p = vec![seq];
                p.extend_from_slice(&[0; 8]);
                p.push(MGMT_LEAVE_REJOIN);
                let aps = self.aps_frame(ZDO_MGMT_LEAVE_REQ, 0x0000, 0, &p);
                let h = self.header(nwk::FRAME_DATA, stranger);
                self.nwk_frame(h, &aps)
            }
        };
        self.hold(Addr::Short(stranger), mac::FRAME_DATA, body);
    }

    fn on_nwk(&mut self, mac_src: u16, p: &[u8]) {
        let Some((h, hl)) = nwk::Header::parse(p) else {
            return;
        };
        if !h.security {
            if h.frame_type == nwk::FRAME_CMD && p.get(hl) == Some(&nwk::CMD_REJOIN_REQUEST) {
                self.rx.push((mac_src, h, p[hl..].to_vec()));
                self.on_rejoin_request(mac_src, &h, &p[hl..], false);
            }
            return;
        }
        let Some(aux) = nwk::parse_aux(p, hl) else {
            return;
        };
        let mut frame = p.to_vec();
        let Some(len) = nwk::unsecure(&Aes128::new(&self.key), &aux, &mut frame, hl) else {
            return;
        };
        if self.fc_in.get(&aux.ext).is_some_and(|last| aux.counter <= *last) {
            return;
        }
        self.fc_in.insert(aux.ext, aux.counter);
        let payload = frame[hl + nwk::AUX_LEN..hl + nwk::AUX_LEN + len].to_vec();
        self.rx.push((mac_src, h, payload.clone()));
        if h.frame_type == nwk::FRAME_CMD {
            match payload.first() {
                Some(&nwk::CMD_TIMEOUT_REQUEST) if payload.len() >= 3 => self.on_timeout_request(mac_src, payload[1], payload[2]),
                Some(&nwk::CMD_REJOIN_REQUEST) => self.on_rejoin_request(mac_src, &h, &payload, true),
                _ => {}
            }
            return;
        }
        self.on_aps(h.src, &payload);
    }

    fn on_timeout_request(&mut self, child: u16, value: u8, configuration: u8) {
        self.timeout_requests.push((child, value, configuration));
        let Some(info) = self.parent_info else {
            return;
        };
        let asked = timeout_ms(value);
        let status = self.timeout_status.unwrap_or(if asked.is_some() { 0x00 } else { STATUS_INCORRECT_VALUE });
        let now = self.now();
        if let (0x00, Some(ms), Some(c)) = (status, asked, self.children.iter_mut().find(|c| c.short == child)) {
            c.timeout_ms = ms;
            c.heard_at = now;
        }
        self.nwk_command(child, &[nwk::CMD_TIMEOUT_RESPONSE, status, info]);
    }

    fn on_rejoin_request(&mut self, mac_src: u16, h: &nwk::Header, p: &[u8], secured: bool) {
        let Some(ext) = h.src_ext else {
            return;
        };
        self.rejoins.push((h.src, ext, secured));
        if self.ignore_rejoin {
            return;
        }
        let cap = p.get(1).copied().unwrap_or(0);
        let known = self.child_by_ext(ext).map(|c| c.short);
        let short = self.rejoin_address.or(known).unwrap_or(h.src);
        let status = if self.refuse_rejoin { STATUS_PAN_AT_CAPACITY } else { 0x00 };
        let rx_on = cap & CAP_RX_ON != 0;
        let mut rh = self.header(nwk::FRAME_CMD, h.src);
        rh.security = secured;
        rh.dst_ext = Some(ext);
        let s = short.to_le_bytes();
        let body = self.nwk_frame(rh, &[nwk::CMD_REJOIN_RESPONSE, s[0], s[1], status]);
        match rx_on {
            true => {
                let f = self.mac_frame(mac::FRAME_DATA, Addr::Short(mac_src), false, &body);
                self.tx(&f);
            }
            false => self.hold(Addr::Short(mac_src), mac::FRAME_DATA, body),
        }
        if status != 0x00 {
            return;
        }
        self.children.retain(|c| c.ext != ext);
        let now = self.now();
        let timeout_ms = timeout_ms(DEFAULT_TIMEOUT).unwrap();
        self.children.push(Child { ext, short, rx_on, announced: false, heard_at: now, timeout_ms });
        if !secured {
            self.fc_in.remove(&ext);
            self.keys_due.push((now.wrapping_add(30), short));
        }
        self.sync();
    }

    pub fn rejoin_response(&mut self, child: u16, short: u16, src_ext: u64, dst_ext: u64) {
        self.rejoin_response_with(child, short, Some(src_ext), dst_ext, 0x00, true);
    }

    pub fn rejoin_response_with(&mut self, child: u16, short: u16, src_ext: Option<u64>, dst_ext: u64, status: u8, secured: bool) {
        let mut h = self.header(nwk::FRAME_CMD, child);
        (h.src_ext, h.dst_ext, h.security) = (src_ext, Some(dst_ext), secured);
        let s = short.to_le_bytes();
        let body = self.nwk_frame(h, &[nwk::CMD_REJOIN_RESPONSE, s[0], s[1], status]);
        let f = self.mac_frame(mac::FRAME_DATA, Addr::Short(child), false, &body);
        self.tx(&f);
    }

    fn on_aps(&mut self, src: u16, p: &[u8]) {
        let plain_unicast_or_broadcast = |fc: u8| fc & 0x03 == 0x00 && fc & 0x0C != 0x0C && fc & 0x20 == 0;
        let Some(head) = p.get(..8).filter(|h| plain_unicast_or_broadcast(h[0])) else {
            return;
        };
        let (cluster, profile) = (u16::from_le_bytes([head[2], head[3]]), u16::from_le_bytes([head[4], head[5]]));
        if profile != 0x0000 {
            return;
        }
        let zdo = &p[8..];
        match cluster {
            ZDO_DEVICE_ANNCE if zdo.len() >= 11 => {
                let ext = u64::from_le_bytes(zdo[3..11].try_into().unwrap());
                if let Some(c) = self.children.iter_mut().find(|c| c.ext == ext) {
                    c.announced = true;
                }
            }
            ZDO_NODE_DESC_REQ if !zdo.is_empty() => {
                let mut rsp = vec![zdo[0], 0x00, 0x00, 0x00, 0x00, 0x40, 0x8F, 0x41, 0x11, 0x50, 0xA0, 0x00];
                rsp.extend_from_slice(&(0x0001 | self.stack_revision << 9).to_le_bytes());
                rsp.extend_from_slice(&[0xA0, 0x00, 0x00]);
                self.zdo(src, ZDO_NODE_DESC_REQ | 0x8000, &rsp);
            }
            _ => {}
        }
    }
}
