use super::diag::{ev, k};
use super::{Application, Core, Neighbor, Outcome, Seen, State, AGE_LIMIT};
use crate::aes::Aes128;
use crate::hal::{trace, Hal, Trace, TxStatus};
use crate::mac::{self, Addr};
use crate::nwk::{self, Header};
use crate::util::{due, elapsed, Buf, Reader};

const CONFLICT_QUIET_MS: u32 = 5_000;
const CONFLICT_JITTER_MS: u32 = 64;
const ADDRESS_DRAWS: usize = 8;
const BROADCAST_MEMORY_MS: u32 = 9_000;
const OWN_SEQ_WINDOW: u8 = 64;
const BTT_KEEP_MS: u32 = 2_000;
const ROUTER_COMMANDS: [u8; 5] =
    [nwk::CMD_ROUTE_REQUEST, nwk::CMD_ROUTE_REPLY, nwk::CMD_REJOIN_REQUEST, nwk::CMD_LINK_STATUS, nwk::CMD_TIMEOUT_REQUEST];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NeighborCounts {
    pub routers: u8,
    pub end_devices: u8,
}

pub(super) fn is_route_request(h: &Header, payload: &[u8]) -> bool {
    h.frame_type == nwk::FRAME_CMD && payload.first() == Some(&nwk::CMD_ROUTE_REQUEST)
}

impl<H: Hal> Core<H> {
    pub(super) fn trace(&mut self, kind: u8, detail: u8, h: &Header, peer: u16, aux: u32) {
        self.hal.trace(Trace { kind, detail, seq: h.seq, src: h.src, peer, aux });
    }

    fn trace_rx(&mut self, detail: u8, h: &Header, mac_src: u16, aux: u32) {
        if !nwk::is_broadcast(h.dst) {
            self.trace(trace::RX_DROP, detail, h, mac_src, aux);
        }
    }

    fn not_for_an_end_device(&self, h: &Header) -> Option<u8> {
        match (self.routes(), h.end_device_initiator, nwk::is_broadcast(h.dst) || h.dst == self.nib.short) {
            (true, ..) | (false, false, true) => None,
            (false, true, _) => Some(trace::RX_FROM_END_DEVICE),
            (false, false, false) => Some(trace::RX_FOR_ANOTHER),
        }
    }

    fn heeds(&self, command: u8) -> bool {
        self.routes() || !ROUTER_COMMANDS.contains(&command)
    }

    pub(crate) fn on_mpdu(&mut self, app: &mut impl Application, mpdu: &[u8], lqi: u8, end_us: u32) {
        let Some((h, off)) = mac::Header::parse(mpdu) else {
            self.diag.add(k::PACKET_VALIDATE_DROPS);
            return;
        };
        self.poll_heard(&h);
        let broadcast = matches!(h.dst, Addr::None | Addr::Short(mac::BROADCAST));
        self.diag.add(if broadcast { k::MAC_RX_BCAST } else { k::MAC_RX_UCAST });
        if h.security {
            return;
        }
        let payload = &mpdu[off..];
        match h.frame_type {
            mac::FRAME_BEACON => self.on_beacon(&h, payload, lqi),
            mac::FRAME_CMD => self.on_mac_command(&h, payload),
            mac::FRAME_DATA => {
                if self.state == State::Up && self.routes() && payload.first().is_some_and(|b| (b >> 2) & 0x0F == 3) {
                    let _ = self.on_gpdf(h.seq, h.src, payload, lqi, end_us);
                    return;
                }
                if matches!(self.state, State::Up | State::Down | State::Scan) && payload.first().is_some_and(|b| b & 3 == 3) {
                    let _ = self.on_interpan(app, &h, payload, lqi);
                    return;
                }
                if !matches!(self.state, State::Up | State::WaitKey | State::Rejoin) || h.dst_pan != self.nib.pan {
                    return;
                }
                let to_us = matches!(h.dst, Addr::Short(d) if d == self.nib.short || d == mac::BROADCAST);
                if let (true, Addr::Short(src)) = (to_us, h.src) {
                    self.on_nwk(app, src, !broadcast, payload, lqi);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn nwk_frame(&mut self, mac_dst: u16, h: &Header, payload: &[u8]) -> Buf {
        let mut f = Buf::new();
        if h.security && (self.fc_out == u32::MAX || H::NV_GATED && !self.counters_free()) {
            f.spoil();
            return f;
        }
        mac::Header {
            frame_type: mac::FRAME_DATA,
            security: false,
            pending: false,
            ack_request: mac_dst != mac::BROADCAST,
            seq: self.next_mac_seq(),
            dst_pan: self.nib.pan,
            dst: Addr::Short(mac_dst),
            src_pan: self.nib.pan,
            src: Addr::Short(self.nib.short),
        }
        .write(&mut f);
        let at = f.len();
        h.write(&mut f);
        if h.security {
            let counter = self.next_fc();
            nwk::secure(&self.key, self.nib.key_seq, self.ext, counter, &mut f, at, payload);
        } else {
            f.bytes(payload);
        }
        f
    }

    pub(crate) fn transmit_nwk(&mut self, mac_dst: u16, h: &Header, payload: &[u8]) -> TxStatus {
        let f = self.nwk_frame(mac_dst, h, payload);
        if !f.ok() {
            let why = if h.security && self.counters_held() { trace::TX_COUNTER_HELD } else { trace::TX_TOO_LONG };
            self.trace(trace::TX, why, h, mac_dst, 0);
            return TxStatus::Sent;
        }
        if self.child_sleepy(mac_dst) {
            self.hold_for_child(mac_dst, &f);
            self.box_frame(mac_dst, h, payload, 0, 3);
            self.trace(trace::TX, trace::TX_FOR_CHILD, h, mac_dst, 0);
            if h.src == self.nib.short && h.frame_type == nwk::FRAME_DATA {
                self.diag.add(k::APS_TX_UCAST_SUCCESS);
                self.tx_seen(Outcome::Delivered);
            }
            return TxStatus::Sent;
        }
        self.stats.tx = self.stats.tx.wrapping_add(1);
        let status = self.mac_transmit(f.as_slice());
        if h.src == self.nib.short && h.frame_type == nwk::FRAME_DATA {
            self.tx_seen(if status.delivered() { Outcome::Delivered } else { Outcome::NoAck });
        }
        if !nwk::is_broadcast(h.dst) && h.src == self.nib.short && h.frame_type == nwk::FRAME_DATA {
            let retries = self.diag.last_attempts.saturating_sub(1) as u32;
            self.diag.add_n(k::APS_MAC_RETRIES, retries);
            if status.delivered() {
                self.diag.add(k::APS_TX_UCAST_SUCCESS);
            }
        }
        if !status.delivered() {
            self.stats.tx_failed = self.stats.tx_failed.wrapping_add(1);
        }
        let detail = status.code();
        self.trace(trace::TX, detail, h, mac_dst, 0);
        self.box_frame(mac_dst, h, payload, self.diag.last_attempts, status.code());
        let status = match status {
            TxStatus::ChannelBusy if self.diag.last_attempts > 0 => TxStatus::NoAck,
            other => other,
        };
        if mac_dst != mac::BROADCAST {
            if let Some(i) = self.neighbor_index(mac_dst) {
                let n = &mut self.neighbors[i];
                n.failures = match status {
                    TxStatus::Sent | TxStatus::Acked { .. } => 0,
                    TxStatus::NoAck => n.failures.saturating_add(1),
                    TxStatus::ChannelBusy => n.failures,
                };
            }
        }
        status
    }

    pub(crate) fn mac_transmit(&mut self, mpdu: &[u8]) -> TxStatus {
        let status = self.hal.transmit(mpdu);
        let attempts = self.hal.tx_attempts();
        self.diag.last_attempts = attempts;
        let unicast = mpdu.first().is_some_and(|fc| fc & 0x20 != 0);
        let sent = attempts > 0 || status != TxStatus::ChannelBusy;
        if unicast {
            if sent {
                self.diag.add(k::MAC_TX_UCAST);
            }
            self.diag.add_n(k::MAC_TX_UCAST_RETRY, attempts.saturating_sub(1) as u32);
            if !status.delivered() {
                self.diag.add(k::MAC_TX_UCAST_FAIL);
            }
            if mpdu.len() >= 7 && (mpdu[1] >> 2) & 0x03 == 2 {
                let dst = u16::from_le_bytes([mpdu[5], mpdu[6]]);
                if let Some(i) = self.neighbor_index(dst) {
                    let n = &mut self.neighbors[i];
                    n.tx = n.tx.saturating_add(sent as u16);
                    n.retries = n.retries.saturating_add(attempts.saturating_sub(1) as u16);
                    n.delivery_sample(attempts, status.delivered());
                    let now = self.hal.now_ms();
                    n.acked_at = now;
                    if !status.delivered() {
                        n.fails = n.fails.saturating_add(1);
                    }
                    self.box_link(now, i, attempts, status.delivered());
                    if !status.delivered() {
                        self.log_event(ev::TX_FAIL, dst, status.code() as u16);
                    }
                }
            }
        } else if sent {
            self.diag.add(k::MAC_TX_BCAST);
        }
        if status == TxStatus::ChannelBusy {
            self.diag.add(k::CHANNEL_ACCESS_FAILURES);
        }
        status
    }

    pub fn neighbor_counts(&self) -> NeighborCounts {
        let end_devices = self.end_devices().count();
        NeighborCounts { routers: self.live_neighbors().min(255) as u8, end_devices: end_devices.min(255) as u8 }
    }

    pub(crate) fn live_neighbors(&self) -> usize {
        self.neighbors.iter().filter(|n| n.used && n.age <= super::AGE_LIMIT).count() + self.upstream.routers().count()
    }

    pub(crate) fn new_header(&mut self, frame_type: u8, dst: u16, radius: u8) -> Header {
        let seq = self.next_nwk_seq();
        let mut h = Header::new(frame_type, dst, self.nib.short, radius, seq);
        h.end_device_initiator = !self.routes() && self.nib.parent_info != 0;
        if frame_type == nwk::FRAME_CMD {
            h.src_ext = Some(self.ext);
            h.dst_ext = self.ext_of(dst);
        }
        h
    }

    pub(crate) fn ext_of(&self, short: u16) -> Option<u64> {
        if let Some(ext) = self.child_ext(short) {
            return Some(ext);
        }
        let neighbor = self.neighbor_index(short).map(|i| self.neighbors[i].ext).filter(|e| *e != 0);
        neighbor.or_else(|| self.upstream.ext_of(short))
    }

    pub(crate) fn nwk_send(&mut self, h: &Header, payload: &[u8]) {
        let rejoining = self.rejoining();
        if self.waits_for_a_rejoin() {
            let detail = if rejoining { trace::DROP_NO_PARENT } else { trace::DROP_PARENT_LAPSED };
            self.trace(trace::DROP, detail, h, self.nib.parent, 0);
            self.tx_seen(Outcome::NoParent);
            return;
        }
        if nwk::is_broadcast(h.dst) {
            self.originate_broadcast(h, payload);
        } else if h.dst != self.nib.short {
            match self.routes() {
                true => self.route_out(h, payload),
                false => self.to_parent(h, payload),
            }
        }
    }

    fn to_parent(&mut self, h: &Header, payload: &[u8]) {
        let status = self.transmit_nwk(self.nib.parent, h, payload);
        self.parent_acked(status);
        self.parent_link(h, status);
    }

    pub(crate) fn parent_link(&mut self, h: &Header, status: TxStatus) {
        let why = match status {
            TxStatus::Sent | TxStatus::Acked { .. } => return,
            TxStatus::NoAck => {
                self.parent_failed();
                trace::DROP_PARENT_LINK
            }
            TxStatus::ChannelBusy => trace::DROP_CHANNEL_BUSY,
        };
        if h.frame_type == nwk::FRAME_DATA && !nwk::is_broadcast(h.dst) {
            self.diag.add(k::APS_TX_UCAST_FAIL);
        }
        self.trace(trace::DROP, why, h, self.nib.parent, 0);
    }

    pub(crate) fn nwk_data(&mut self, dst: u16, payload: &[u8]) {
        self.diag.add(if nwk::is_broadcast(dst) { k::APS_TX_BCAST } else { k::APS_SENT });
        let mut h = self.new_header(nwk::FRAME_DATA, dst, nwk::DEFAULT_RADIUS);
        if !nwk::is_broadcast(dst) {
            h.discover = 1;
            self.route_record_before(dst);
        }
        self.nwk_send(&h, payload);
    }

    pub(super) fn originate_broadcast(&mut self, h: &Header, payload: &[u8]) {
        let now = self.hal.now_ms();
        if !self.routes() {
            self.broadcast_through_parent(h, payload, now);
            return;
        }
        self.broadcast_out(h, payload, now);
    }

    fn broadcast_through_parent(&mut self, h: &Header, payload: &[u8], now: u32) {
        if self.listens() {
            self.seen_before(h.src, h.seq, now, true);
        }
        let status = self.transmit_nwk(self.nib.parent, h, payload);
        self.parent_acked(status);
        self.parent_link(h, status);
    }

    pub(crate) fn on_nwk(&mut self, app: &mut impl Application, mac_src: u16, mac_unicast: bool, p: &[u8], lqi: u8) {
        let Some((mut h, hl)) = Header::parse(p) else {
            self.diag.add(k::PACKET_VALIDATE_DROPS);
            return;
        };
        if let Some(why) = self.not_for_an_end_device(&h) {
            self.diag.add(k::PACKET_VALIDATE_DROPS);
            self.trace_rx(why, &h, mac_src, 0);
            return;
        }
        let now = self.hal.now_ms();
        let mut frame = [0u8; 127];
        let n = p.len().min(frame.len());
        frame[..n].copy_from_slice(&p[..n]);
        let (at, len) = if h.security {
            if !matches!(self.state, State::Up | State::Rejoin) {
                self.trace_rx(trace::RX_NOT_UP, &h, mac_src, 0);
                return;
            }
            let Some(aux) = nwk::parse_aux(p, hl) else {
                self.diag.add(k::PACKET_VALIDATE_DROPS);
                return;
            };
            if !self.takes_secured_from(mac_src) {
                self.trace_rx(trace::RX_NOT_FROM_PARENT, &h, mac_src, 0);
                return;
            }
            let (fc_seq, fc_next) = match (self.child_frame_counter(aux.ext), self.neighbor_by_ext(aux.ext)) {
                (Some(counter), _) => counter,
                (None, Some(i)) => (self.neighbors[i].fc_seq, self.neighbors[i].fc_next),
                (None, None) => self.upstream.counter(aux.ext).unwrap_or((aux.key_seq, 0)),
            };
            let previous = self.nib.alt_valid && self.nib.alt_old && aux.key_seq == self.nib.alt_seq;
            let moved_on = previous && fc_seq == self.nib.key_seq && fc_next != 0;
            let floor = if aux.key_seq == fc_seq { fc_next } else { 0 };
            if moved_on || aux.counter < floor || aux.counter == u32::MAX {
                self.stats.replays = self.stats.replays.wrapping_add(1);
                self.diag.add(k::NWK_FC_FAILURE);
                if !nwk::is_broadcast(h.dst) && h.dst != self.nib.short {
                    self.diag.add(k::RELAY_DROP_DUPLICATE);
                }
                self.trace_rx(trace::RX_REPLAY, &h, mac_src, aux.counter);
                return;
            }
            let plain = if aux.key_seq == self.nib.key_seq {
                nwk::unsecure(&self.key, &aux, &mut frame[..n], hl)
            } else if self.nib.alt_valid && aux.key_seq == self.nib.alt_seq {
                nwk::unsecure(&Aes128::with_engine(&self.nib.alt_key, H::AES), &aux, &mut frame[..n], hl)
            } else {
                self.key_unknown(aux.key_seq, mac_src);
                self.diag.add(k::NWK_DECRYPT_FAILURES);
                self.trace_rx(trace::RX_UNKNOWN_KEY, &h, mac_src, 0);
                return;
            };
            let Some(plen) = plain else {
                self.stats.bad_mic = self.stats.bad_mic.wrapping_add(1);
                self.diag.add(k::NWK_DECRYPT_FAILURES);
                self.trace_rx(trace::RX_BAD_MIC, &h, mac_src, 0);
                return;
            };
            if self.state == State::Rejoin && (h.frame_type, frame.get(hl + nwk::AUX_LEN)) != (nwk::FRAME_CMD, Some(&nwk::CMD_REJOIN_RESPONSE)) {
                self.trace_rx(trace::RX_NOT_UP, &h, mac_src, 0);
                return;
            }
            self.unknown_key_frames = 0;
            self.forget_unanswered();
            if aux.key_seq != self.nib.key_seq && !self.nib.alt_old {
                self.switch_network_key();
            }
            let me = self.nib.short;
            let echo = h.src == me
                && mac_src != me
                && h.src_ext.is_none_or(|e| e == self.ext)
                && (!nwk::is_broadcast(h.dst) || self.broadcast_seen(me, h.seq, now) || self.own_late_copy(&h));
            let mut clash = self.address_seen(mac_src, aux.ext);
            if let Some(ext) = h.src_ext {
                clash |= self.address_seen(h.src, ext);
            }
            if echo {
                if nwk::is_broadcast(h.dst) && self.routes() {
                    self.relay_heard(h.src, h.seq, mac_src);
                }
                self.trace_rx(trace::RX_ECHO, &h, mac_src, 0);
                return;
            }
            if h.src == me || mac_src == me {
                self.trace_rx(trace::RX_OWN_ADDRESS, &h, mac_src, 0);
                if nwk::is_broadcast(h.dst) && elapsed(now, self.booted) > BROADCAST_MEMORY_MS {
                    self.address_conflict(me);
                }
                return;
            }
            match self.routes() {
                true => self.neighbor_heard(mac_src, aux.ext, lqi, aux.counter, aux.key_seq),
                false => self.upstream_heard(mac_src, aux.ext, lqi, aux.counter, aux.key_seq),
            }
            self.heard_at = now;
            if h.dst == me && h.dst_ext.is_some_and(|e| e != self.ext) {
                self.trace_rx(trace::RX_OWN_ADDRESS, &h, mac_src, 1);
                if self.state == State::Up {
                    self.address_conflict(me);
                }
                return;
            }
            if clash && nwk::is_broadcast(h.dst) && h.frame_type == nwk::FRAME_DATA {
                return;
            }
            let command = frame.get(hl + nwk::AUX_LEN).filter(|_| h.frame_type == nwk::FRAME_CMD && plen > 0);
            if let Some(&id) = command.filter(|&&id| !self.heeds(id)) {
                self.trace_rx(trace::RX_ROUTER_COMMAND, &h, mac_src, id as u32);
                return;
            }
            let rejoining = command == Some(&nwk::CMD_REJOIN_REQUEST);
            if rejoining && !self.rejoin_request_sound(&h, mac_src, mac_unicast) {
                return;
            }
            if h.end_device_initiator {
                h.end_device_initiator = false;
                let leaving = command == Some(&nwk::CMD_LEAVE);
                if mac_src == h.src && !rejoining && !leaving && self.end_device_child(h.src).is_none() {
                    self.trace_rx(trace::RX_NOT_A_CHILD, &h, mac_src, 0);
                    self.tell_to_rejoin(h.src, false);
                    return;
                }
            }
            if mac_src != h.src && !(nwk::is_broadcast(h.dst) && self.broadcast_seen(h.src, h.seq, now)) {
                if let Some(i) = self.end_device_child(h.src) {
                    self.remove_child(i);
                }
            }
            (hl + nwk::AUX_LEN, plen)
        } else {
            let trust_center_rejoin = !self.routes() && self.state == State::Rejoin && matches!(self.rejoin_wait, Some((false, ..)));
            if (self.state == State::Up || trust_center_rejoin) && h.frame_type == nwk::FRAME_CMD && h.dst == self.nib.short {
                match p.get(hl) {
                    Some(&id @ nwk::CMD_REJOIN_REQUEST) if self.heeds(id) && self.rejoin_request_sound(&h, mac_src, mac_unicast) => {
                        self.on_rejoin_request(&h, mac_src, &p[hl..], false)
                    }
                    Some(&nwk::CMD_REJOIN_RESPONSE) if matches!(self.rejoin_wait, Some((false, ..))) => {
                        self.on_rejoin_response(&h, mac_src, &p[hl..])
                    }
                    _ => {}
                }
                return;
            }
            if self.state != State::WaitKey || h.dst != self.nib.short || h.frame_type != nwk::FRAME_DATA {
                self.trace_rx(trace::RX_NOT_SECURED, &h, mac_src, 0);
                return;
            }
            (hl, n - hl)
        };
        let payload = &frame[at..at + len];

        if nwk::is_broadcast(h.dst) && mac_src != h.src && self.routes() {
            if let Some(i) = self.neighbor_index(mac_src) {
                self.neighbors[i].relays = true;
            }
        }
        if is_route_request(&h, payload) {
            self.on_route_request(&h, mac_src, lqi, payload, now);
        } else if nwk::is_broadcast(h.dst) {
            if !self.takes_broadcast(h.dst) {
                return;
            }
            if !self.routes() {
                self.end_device_broadcast(app, &h, mac_src, payload, now);
                return;
            }
            self.routed_broadcast(app, &h, mac_src, payload, now);
        } else if h.dst == self.nib.short {
            if h.relays.is_some() {
                self.source_routed_by(h.src);
            }
            self.deliver(app, &h, mac_src, payload);
        } else if self.state == State::Up {
            self.relay(h, mac_src, payload);
        }
    }

    fn end_device_broadcast(&mut self, app: &mut impl Application, h: &Header, mac_src: u16, payload: &[u8], now: u32) {
        if self.listens() && self.seen_before(h.src, h.seq, now, false) != Some(false) {
            return;
        }
        self.deliver(app, h, mac_src, payload);
    }

    pub(super) fn deliver(&mut self, app: &mut impl Application, h: &Header, mac_src: u16, payload: &[u8]) {
        match h.frame_type {
            nwk::FRAME_DATA => self.on_aps(app, h, mac_src, payload),
            nwk::FRAME_CMD => self.on_nwk_command(h, mac_src, payload),
            _ => {}
        }
    }

    fn own_late_copy(&self, h: &Header) -> bool {
        h.src_ext == Some(self.ext) || self.nwk_seq.wrapping_sub(h.seq) < OWN_SEQ_WINDOW
    }

    pub(crate) fn broadcast_seen(&mut self, src: u16, seq: u8, now: u32) -> bool {
        self.seen.iter().any(|e| e.used && e.src == src && e.seq == seq && !due(now, e.expires))
    }

    pub(super) fn seen_before(&mut self, src: u16, seq: u8, now: u32, force: bool) -> Option<bool> {
        let mut slot = None;
        let mut oldest = u32::MAX;
        for (i, e) in self.seen.iter_mut().enumerate() {
            if e.used && due(now, e.expires) {
                e.used = false;
            }
            if e.used && e.src == src && e.seq == seq {
                return Some(true);
            }
            let left = if e.used { e.expires.wrapping_sub(now) } else { 0 };
            if left < oldest {
                oldest = left;
                slot = Some(i);
            }
        }
        let i = slot?;
        if self.seen[i].used && !force && oldest > BROADCAST_MEMORY_MS - BTT_KEEP_MS {
            self.diag.add(k::BCAST_DROP_TABLE_FULL);
            self.hal.trace(Trace { kind: trace::BROADCAST, detail: 1, seq, src, peer: 0, aux: 0 });
            return None;
        }
        self.seen[i] = Seen { used: true, src, seq, expires: now.wrapping_add(BROADCAST_MEMORY_MS) };
        Some(false)
    }

    pub(super) fn send_status(&mut self, to: u16, payload: &[u8]) {
        if to == self.nib.short || nwk::is_broadcast(to) {
            return;
        }
        if let Some(next) = self.next_hop(to) {
            let h = self.new_header(nwk::FRAME_CMD, to, nwk::DEFAULT_RADIUS);
            self.diag.add(k::NWK_STATUS_SENT);
            let status = payload.get(1).copied().unwrap_or(0);
            let about = u16::from_le_bytes([payload.get(2).copied().unwrap_or(0xFF), payload.get(3).copied().unwrap_or(0xFF)]);
            self.diag.status_sent(status);
            self.log_event(super::diag::ev::STATUS_TX, status as u16, about);
            self.transmit_nwk(next, &h, payload);
        } else {
            let about = u16::from_le_bytes([payload.get(2).copied().unwrap_or(0xFF), payload.get(3).copied().unwrap_or(0xFF)]);
            let status = payload.get(1).copied().unwrap_or(0);
            self.hal.trace(Trace { kind: trace::NWK_STATUS, detail: 1, seq: status, src: to, peer: about, aux: 0 });
        }
    }

    pub(crate) fn address_seen(&mut self, short: u16, ext: u64) -> bool {
        if ext == 0 || ext == u64::MAX || short >= 0xFFF8 || self.state != State::Up {
            return false;
        }
        let clash = if short == self.nib.short {
            ext != self.ext
        } else if !self.routes() {
            false
        } else if let Some(known) = self.child_ext(short) {
            known != ext
        } else {
            self.neighbors.iter().any(|n| n.used && n.short == short && n.ext != ext && n.ext != 0)
                || self.addr_map.iter().any(|e| e.1 == short && e.0 != ext && e.0 != 0)
        };
        if clash {
            self.address_conflict(short);
        }
        clash
    }

    pub(crate) fn address_conflict(&mut self, short: u16) {
        let now = self.hal.now_ms();
        if self.conflict.0 == short && !due(now, self.conflict.1) {
            return;
        }
        self.log_event(super::diag::ev::CONFLICT, short, 0);
        self.address_conflict_report();
        self.conflict = (short, now.wrapping_add(CONFLICT_QUIET_MS));
        self.conflict_due = Some(now.wrapping_add(self.hal.random() % (CONFLICT_JITTER_MS + 1)));
    }

    fn address_conflict_report(&mut self) {
        if self.conflict_due.take().is_none() {
            return;
        }
        let short = self.conflict.0;
        let h = self.new_header(nwk::FRAME_CMD, nwk::BROADCAST_RX_ON, nwk::DEFAULT_RADIUS);
        let a = short.to_le_bytes();
        self.nwk_send(&h, &[nwk::CMD_NETWORK_STATUS, nwk::STATUS_ADDRESS_CONFLICT, a[0], a[1]]);
        self.address_conflict_resolve(short);
    }

    pub(crate) fn new_address(&mut self) -> u16 {
        for _ in 0..ADDRESS_DRAWS {
            let a = (self.hal.random() % 0xFFF7) as u16;
            if !self.address_taken(a) {
                return a;
            }
        }
        (1..0xFFF7).find(|&a| !self.address_taken(a)).unwrap_or(0)
    }

    fn address_taken(&self, a: u16) -> bool {
        a == 0
            || a == self.nib.short
            || self.child_index(a).is_some()
            || self.neighbor_index(a).is_some()
            || self.route_index(a).is_some()
            || self.addr_map.iter().any(|e| e.1 == a && e.0 != 0)
    }

    pub(crate) fn address_conflict_resolve(&mut self, short: u16) {
        let now = self.hal.now_ms();
        if short == self.nib.short && !self.routes() {
            self.lose_parent(now, super::lost::Seek::Conflict);
            return;
        }
        if short == self.nib.short {
            let new = self.new_address();
            self.nib.short = new; crate::fwlog!(self.hal, address(short, new));
            self.hal.set_filter(self.nib.pan, new);
            self.store_network();
            self.announce_at = Some(now.wrapping_add(50 + self.hal.random() % 200));
            return;
        }
        if let Some(i) = self.child_index(short) {
            self.child_address_conflict(i, short);
            return;
        }
        for n in self.neighbors.iter_mut().filter(|n| n.used && n.short == short) {
            n.used = false;
            self.diag.add(k::NEIGHBOR_REMOVED);
        }
        for e in self.addr_map.iter_mut().filter(|e| e.1 == short) {
            e.1 = 0xFFFF;
        }
        self.route_forget(short);
    }

    fn on_nwk_command(&mut self, h: &Header, mac_src: u16, p: &[u8]) {
        match p.first() {
            Some(&nwk::CMD_ROUTE_REPLY) if h.dst == self.nib.short => self.on_route_reply(h, mac_src, p),
            Some(&nwk::CMD_LINK_STATUS) => self.on_link_status(h.src, p),
            Some(&nwk::CMD_NETWORK_STATUS) if p.len() >= 4 => {
                let about = u16::from_le_bytes([p[2], p[3]]);
                self.diag.status_received(p[1]);
                self.log_event(super::diag::ev::STATUS_RX, p[1] as u16, about);
                match p[1] {
                    nwk::STATUS_NO_ROUTE | nwk::STATUS_TREE_LINK_FAILURE | nwk::STATUS_LINK_FAILURE => self.route_drop(about),
                    nwk::STATUS_ADDRESS_CONFLICT => {
                        match self.conflict.0 == about {
                            true => self.conflict_due = None,
                            false => self.address_conflict_report(),
                        }
                        let now = self.hal.now_ms();
                        self.conflict = (about, now.wrapping_add(CONFLICT_QUIET_MS));
                        self.route_drop(about);
                        self.address_conflict_resolve(about);
                    }
                    _ => {}
                }
            }
            Some(&nwk::CMD_REJOIN_REQUEST) => self.on_rejoin_request(h, mac_src, p, true),
            Some(&nwk::CMD_REJOIN_RESPONSE) => self.on_rejoin_response(h, mac_src, p),
            Some(&nwk::CMD_TIMEOUT_REQUEST) => self.on_timeout_request(h, p),
            Some(&nwk::CMD_TIMEOUT_RESPONSE) => self.on_timeout_response(h, mac_src, p),
            Some(&nwk::CMD_LEAVE) if p.len() >= 2 => {
                if let (Some(i), true) = (self.child_index(h.src), p[1] & 0x40 == 0) {
                    if p[1] & 0x20 != 0 {
                        self.remove_child(i);
                    } else {
                        self.child_left(i);
                    }
                    return;
                }
                if p[1] & 0x40 != 0 {
                    match (h.dst == self.nib.short, self.obeys_leave_from(mac_src)) {
                        (true, true) => self.leave_after(100, p[1] & 0x20 != 0),
                        (true, false) => self.trace_rx(trace::RX_NOT_FROM_PARENT, h, mac_src, 0),
                        (false, _) => {}
                    }
                    return;
                }
                self.parent_leaves(h, mac_src);
                if let Some(i) = self.neighbor_index(h.src) {
                    self.neighbors[i].used = false;
                    self.diag.add(k::NEIGHBOR_REMOVED);
                    self.drop_routes_via(h.src);
                }
            }
            Some(&nwk::CMD_NETWORK_UPDATE) => {
                let mut r = Reader::new(&p[1..]);
                if let (Some(options), Some(ext_pan), Some(update_id), Some(pan)) = (r.u8(), r.u64(), r.u8(), r.u16()) {
                    if options >> 5 == 0 && ext_pan == self.nib.ext_pan {
                        let now = self.hal.now_ms();
                        self.pan_at = Some((now.wrapping_add(BROADCAST_MEMORY_MS), pan));
                        if h.src == self.manager {
                            self.nib.update_id = update_id;
                        }
                    }
                }
            }
            Some(&id) if !(nwk::CMD_ROUTE_REQUEST..=nwk::CMD_TIMEOUT_RESPONSE).contains(&id) && h.dst == self.nib.short => {
                self.send_status(h.src, &[nwk::CMD_NETWORK_STATUS, nwk::STATUS_UNKNOWN_COMMAND, id]);
            }
            _ => {}
        }
    }

    pub(crate) fn send_leave(&mut self) {
        let h = self.new_header(nwk::FRAME_CMD, nwk::BROADCAST_RX_ON, 1);
        let options = if self.leave_rejoin { 0x20 } else { 0x00 };
        let mac_dst = match self.routes() {
            true => mac::BROADCAST,
            false => self.nib.parent,
        };
        self.transmit_nwk(mac_dst, &h, &[nwk::CMD_LEAVE, options]);
    }

    pub(crate) fn neighbor_index(&self, short: u16) -> Option<usize> {
        self.neighbors.iter().position(|n| n.used && n.short == short)
    }

    pub(crate) fn neighbor_by_ext(&self, ext: u64) -> Option<usize> {
        self.neighbors.iter().position(|n| n.used && n.ext == ext)
    }

    fn neighbor_heard(&mut self, short: u16, ext: u64, lqi: u8, counter: u32, key_seq: u8) {
        let Some(out_cost) = self.child_heard(ext, counter, key_seq, lqi) else {
            return;
        };
        let known = self.neighbor_by_ext(ext).or_else(|| self.neighbor_index(short));
        let i = match known {
            Some(i) => i,
            None => {
                let free = self.neighbors.iter().position(|n| !n.used);
                if free.is_none() {
                    self.diag.add(k::NEIGHBOR_REMOVED);
                }
                self.diag.add(k::NEIGHBOR_ADDED);
                let slot = free.unwrap_or_else(|| {
                    self.neighbors
                        .iter()
                        .enumerate()
                        .rev()
                        .max_by_key(|(_, n)| (!self.routes_through(n.short), n.age))
                        .map_or(0, |(i, _)| i)
                });
                let age = if out_cost != 0 { 0 } else { AGE_LIMIT };
                self.box_clear_link(slot);
                if self.neighbors[slot].used {
                    let old = self.neighbors[slot];
                    self.log_event(super::diag::ev::NEIGHBOR_REMOVED, old.short, old.lqi as u16);
                }
                let rssi = self.rx_signal.1;
                self.neighbors[slot] =
                    Neighbor {
                        used: true,
                        lqi,
                        out_cost,
                        age,
                        confirmed: out_cost != 0,
                        rssi_avg: rssi,
                        rssi_min: rssi,
                        ..Neighbor::EMPTY
                    };
                self.log_event(super::diag::ev::NEIGHBOR_ADDED, short, lqi as u16);
                slot
            }
        };
        let n = &mut self.neighbors[i];
        n.short = short;
        n.ext = ext;
        n.lqi = ((n.lqi as u16 * 3 + lqi as u16) / 4) as u8;
        let rssi = self.rx_signal.1;
        n.rx = n.rx.saturating_add(1);
        n.rssi_avg = ((n.rssi_avg as i16 * 3 + rssi as i16) / 4) as i8;
        n.rssi_min = n.rssi_min.min(rssi);
        n.fc_next = counter.wrapping_add(1);
        n.fc_seq = key_seq;
        n.failures = 0;
    }

    pub(crate) fn link_proven(&mut self, short: u16) {
        if let Some(i) = self.neighbor_index(short) {
            let n = &mut self.neighbors[i];
            if n.out_cost == 0 {
                n.out_cost = nwk::cost_from_lqi(n.lqi);
            }
            n.confirmed = true;
        }
    }

    pub(crate) fn net_timers(&mut self, now: u32) {
        if self.conflict_due.is_some_and(|at| due(now, at)) {
            self.address_conflict_report();
        }
        if due(now, self.conflict.1) {
            self.conflict.0 = nwk::BROADCAST_ALL;
        }
        if self.pan_report_at.is_some_and(|at| due(now, at)) {
            self.pan_report_at = None;
        }
        self.routing_queues(now);
        for e in self.seen.iter_mut().chain(self.aps_dups.iter_mut()) {
            if due(now, e.expires) {
                e.used = false;
            }
        }
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn net_deadline(&self, now: u32) -> Option<u32> {
        let conflict = (self.conflict.0 != nwk::BROADCAST_ALL).then_some(self.conflict.1);
        let single = [self.conflict_due, conflict, self.pan_report_at].into_iter().flatten();
        let seen = self.seen.iter().chain(self.aps_dups.iter()).filter(|e| e.used).map(|e| e.expires);
        super::deadline::soonest(now, single.chain(seen))
    }
}

#[cfg(test)]
pub(crate) mod tests;
