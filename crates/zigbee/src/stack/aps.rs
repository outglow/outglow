use super::frag::Addressing;
use super::gp::{CLUSTER_GP, GP_ENDPOINT, PROFILE_GP};
use super::diag::k;
use super::app::endpoints;
use super::zcl::GROUPS_CLUSTER;
use super::{bdb, Application, Core, Endpoint, Seen, State, APS_BROADCAST_RX_ON};
use crate::aes::Aes128;
use crate::crypto;
use crate::hal::Hal;
use crate::nwk;
use crate::util::{due, pack, Buf, Reader};

pub(crate) const PROFILE_ZDO: u16 = 0x0000;
pub(crate) const PROFILE_HA: u16 = 0x0104;
pub(crate) const PROFILE_WILDCARD: u16 = 0xFFFF;
pub(crate) const ENDPOINT: u8 = 1;
const BROADCAST_EP: u8 = 0xFF;

pub(crate) const CMD_TRANSPORT_KEY: u8 = 0x05;
const CMD_REMOVE_DEVICE: u8 = 0x07;
const CMD_TUNNEL: u8 = 0x0E;
const CMD_REQUEST_KEY: u8 = 0x08;
const CMD_SWITCH_KEY: u8 = 0x09;
const CMD_VERIFY_KEY: u8 = 0x0F;
const CMD_CONFIRM_KEY: u8 = 0x10;

pub(crate) const KEY_NETWORK: u8 = 0x01;
const KEY_TC_LINK: u8 = 0x04;

pub(crate) const SINGLE_MAX: usize = 80;
pub(crate) const SECURITY_OVERHEAD: usize = 13 + crypto::MIC_LEN;

const NWKC_MAX_DEPTH: u32 = 15;
pub(crate) const ACK_WAIT_MS: u32 = 50 * (2 * NWKC_MAX_DEPTH) + 100;
pub(crate) const MAX_FRAME_RETRIES: u8 = 3;
pub(crate) const PERSISTENCE_MS: u32 = 0x01F4 * 960 * 16 / 1_000;
const DUPLICATE_MS: u32 = 6_400;
pub(crate) const SLEEPY_DUPLICATE_MS: u32 = MAX_FRAME_RETRIES as u32 * ACK_WAIT_MS + PERSISTENCE_MS;

const _: () = assert!(ACK_WAIT_MS == 1_600 && PERSISTENCE_MS == 7_680, "apscAckWaitDuration of nwkcMaxDepth 15 and macTransactionPersistenceTime 0x01F4 of 2.4 GHz");
const _: () = assert!(SLEEPY_DUPLICATE_MS > DUPLICATE_MS, "a sleeping receiver remembers a frame for the retries of its sender and the time its parent keeps the last of them");

pub(crate) fn aps_key(link: &[u8; 16], key_id: u8) -> Option<[u8; 16]> {
    match key_id {
        0 => Some(*link),
        2 => Some(crypto::hmac_mmo(link, &[0x00])),
        3 => Some(crypto::hmac_mmo(link, &[0x02])),
        _ => None,
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn on_aps(&mut self, app: &mut impl Application, h: &nwk::Header, mac_src: u16, p: &[u8]) {
        self.diag.add(if nwk::is_broadcast(h.dst) { k::APS_RX_BCAST } else { k::APS_RX_UCAST });
        match (p.first().map(|fc| fc & 3), self.state == State::Up) {
            (Some(0), true) => {
                let _ = self.on_aps_data(app, h, mac_src, p);
            }
            (Some(1), _) => {
                let _ = self.on_aps_command(h, p);
            }
            (Some(2), true) => {
                let _ = self.on_aps_ack(h, p);
            }
            _ => {}
        }
    }

    fn on_aps_data(&mut self, app: &mut impl Application, h: &nwk::Header, mac_src: u16, p: &[u8]) -> Option<()> {
        let mut r = Reader::new(p);
        let fc = r.u8()?;
        let delivery = (fc >> 2) & 3;
        let to = match delivery {
            0 | 2 => Some(r.u8()?),
            3 => {
                let group = r.u16()?;
                if group == 0 || !self.groups.contains(&group) {
                    return None;
                }
                None
            }
            _ => return None,
        };
        let dst_ep = to.unwrap_or(BROADCAST_EP);
        let cluster = r.u16()?;
        let profile = r.u16()?;
        let src_ep = r.u8()?;
        let counter = r.u8()?;
        let unicast = delivery == 0 && !nwk::is_broadcast(h.dst);
        if fc & 0x80 != 0 {
            let kind = r.u8()? & 3;
            let block = if kind != 0 { r.u8()? } else { 0 };
            if kind != 0 {
                if !unicast || fc & 0x20 != 0 {
                    return None;
                }
                let a = Addressing { peer: h.src, dst_ep, src_ep, cluster, profile, counter };
                return self.on_fragment(app, a, kind, block, r.rest());
            }
        }
        let mut plain = [0u8; 96];
        let secured = fc & 0x20 != 0;
        let payload = if secured {
            let header_len = r.pos();
            let len = self.aps_unsecure(h, p, header_len, &mut plain)?;
            &plain[..len]
        } else {
            r.rest()
        };
        if unicast && fc & 0x40 != 0 {
            let mut ack = Buf::new();
            ack.u8(if secured { 0x22 } else { 0x02 });
            ack.u8(src_ep);
            ack.u16(cluster);
            ack.u16(profile);
            ack.u8(dst_ep);
            ack.u8(counter);
            if secured {
                self.aps_secure(&mut ack, &[]);
            }
            if ack.ok() {
                self.nwk_data(h.src, ack.as_slice());
            }
        }
        if unicast && self.aps_duplicate(h.src, counter) {
            return None;
        }
        self.reply_secured = secured;
        self.aps_deliver(app, h.src, mac_src, to, src_ep, cluster, profile, payload, unicast);
        self.reply_secured = false;
        Some(())
    }

    fn aps_unsecure(&mut self, h: &nwk::Header, p: &[u8], header_len: usize, out: &mut [u8; 96]) -> Option<usize> {
        let mut a = Reader::new(p.get(header_len..)?);
        let sc = a.u8()?;
        let counter = a.u32()?;
        let ext = if sc & 0x20 != 0 { a.u64()? } else { self.nib.tc_ext };
        let aux_len = a.pos();
        let cipher = a.rest();
        if ext != self.nib.tc_ext || h.src != 0x0000 {
            self.diag.add(k::APS_UNAUTHORIZED_KEY);
            return None;
        }
        if (sc >> 3) & 3 != 0 {
            return None;
        }
        if counter < self.tc_fc_next || counter == u32::MAX {
            self.stats.replays = self.stats.replays.wrapping_add(1);
            self.diag.add(k::APS_FC_FAILURE);
            return None;
        }
        let sc_calc = pack(&[(sc & !7, 0), (5, 0)]);
        let mut aad = [0u8; 25];
        let n = header_len + aux_len;
        aad.get_mut(..n)?.copy_from_slice(&p[..n]);
        aad[header_len] = sc_calc;
        let work = out.get_mut(..cipher.len())?;
        work.copy_from_slice(cipher);
        let len = crypto::ccm_decrypt(&Aes128::with_engine(&self.nib.tclk, H::AES), &nwk::nonce(ext, counter, sc_calc), &aad[..n], work);
        let Some(len) = len else {
            self.stats.bad_mic = self.stats.bad_mic.wrapping_add(1);
            self.diag.add(k::APS_DECRYPT_FAILURES);
            return None;
        };
        self.tc_fc_next = counter.wrapping_add(1);
        Some(len)
    }

    pub(crate) fn aps_secure(&mut self, f: &mut Buf, payload: &[u8]) {
        let Some(counter) = self.next_aps_fc() else {
            f.spoil();
            return;
        };
        let aux_at = f.len();
        f.u8(0x25);
        f.u32(counter);
        f.u64(self.ext);
        let body_at = f.len();
        f.bytes(payload);
        f.bytes(&[0; crypto::MIC_LEN]);
        let aes = Aes128::with_engine(&self.nib.tclk, H::AES);
        let nonce = nwk::nonce(self.ext, counter, 0x25);
        let (head, body) = f.as_mut_slice().split_at_mut(body_at);
        let _ = crypto::ccm_encrypt(&aes, &nonce, head, body, payload.len());
        f.set(aux_at, 0x20);
    }

    pub(crate) fn aps_deliver(&mut self, app: &mut impl Application, src: u16, mac_src: u16, to: Option<u8>, src_ep: u8, cluster: u16, profile: u16, payload: &[u8], unicast: bool) {
        match (to, profile) {
            (Some(0), PROFILE_ZDO) => self.on_zdo(app, src, mac_src, cluster, payload, unicast),
            (Some(GP_ENDPOINT), PROFILE_GP) if cluster == CLUSTER_GP => {
                let _ = self.on_gp(src, src_ep, payload, unicast);
            }
            _ => self.zcl_deliver(app, src, to, src_ep, cluster, profile, payload, unicast),
        }
    }

    fn zcl_deliver(&mut self, app: &mut impl Application, src: u16, to: Option<u8>, src_ep: u8, cluster: u16, profile: u16, payload: &[u8], unicast: bool) {
        let fits = |e: &Endpoint| profile == e.profile || profile == PROFILE_WILDCARD;
        let mut served = false;
        for index in 0..usize::MAX {
            let Some(e) = app.endpoint(index) else {
                break;
            };
            let wanted = match to {
                None => e.in_clusters.contains(&GROUPS_CLUSTER),
                Some(BROADCAST_EP) => if payload.first().is_some_and(|fc| fc & 0x08 != 0) { e.out_clusters } else { e.in_clusters }.contains(&cluster),
                Some(ep) => e.id == ep,
            };
            if wanted && fits(&e) {
                self.on_zcl(app, src, src_ep, e, cluster, payload, unicast);
                served = true;
            }
        }
        if !served && to == Some(BROADCAST_EP) {
            let first = endpoints(app).find(fits);
            if let Some(e) = first {
                self.on_zcl(app, src, src_ep, e, cluster, payload, unicast);
            }
        }
    }

    fn on_aps_ack(&mut self, h: &nwk::Header, p: &[u8]) -> Option<()> {
        let mut r = Reader::new(p);
        let fc = r.u8()?;
        let ends = match fc & 0x10 {
            0 => Some((r.u8()?, r.u16()?, r.u16()?, r.u8()?)),
            _ => None,
        };
        let counter = r.u8()?;
        let fragment = match fc & 0x80 {
            0 => 0,
            _ => r.u8()? & 3,
        };
        match (fragment, ends) {
            (0, Some((dst_ep, cluster, profile, src_ep))) => {
                if fc & 0x20 != 0 {
                    let mut plain = [0u8; 96];
                    self.aps_unsecure(h, p, r.pos(), &mut plain)?;
                }
                let a = Addressing { peer: h.src, dst_ep: src_ep, src_ep: dst_ep, cluster, profile, counter };
                self.on_plain_ack(a);
            }
            (0, None) => {}
            _ => {
                let block = r.u8()?;
                let bits = r.u8()?;
                self.on_fragment_ack(h.src, counter, block, bits);
            }
        }
        Some(())
    }

    fn duplicate_ms(&self) -> u32 {
        match self.rests_between_polls() {
            true => SLEEPY_DUPLICATE_MS,
            false => DUPLICATE_MS,
        }
    }

    fn aps_duplicate(&mut self, src: u16, counter: u8) -> bool {
        let now = self.hal.now_ms();
        let window = self.duplicate_ms();
        let mut slot = 0;
        let mut soonest = u32::MAX;
        for (i, e) in self.aps_dups.iter_mut().enumerate() {
            if e.used && due(now, e.expires) {
                e.used = false;
            }
            if e.used && e.src == src && e.seq == counter {
                e.expires = now.wrapping_add(window);
                return true;
            }
            let left = if e.used { e.expires.wrapping_sub(now) } else { 0 };
            if left < soonest {
                soonest = left;
                slot = i;
            }
        }
        self.aps_dups[slot] = Seen { used: true, src, seq: counter, expires: now.wrapping_add(window) };
        false
    }

    pub(crate) fn aps_data(&mut self, dst: u16, dst_ep: u8, cluster: u16, profile: u16, src_ep: u8, payload: &[u8]) {
        self.aps_counter = self.aps_counter.wrapping_add(1);
        let secure = self.reply_secured && dst == 0x0000;
        let a = Addressing { peer: dst, dst_ep, src_ep, cluster, profile, counter: self.aps_counter };
        if payload.len() > if secure { SINGLE_MAX - SECURITY_OVERHEAD } else { SINGLE_MAX } {
            if !nwk::is_broadcast(dst) {
                self.send_fragmented(a, payload, secure);
            }
            return;
        }
        self.aps_single(a, payload, secure, false);
    }

    pub(crate) fn aps_single(&mut self, a: Addressing, payload: &[u8], secure: bool, ack: bool) {
        let ask = if ack { 0x40 } else { 0x00 };
        let mut f = Buf::new();
        f.u8(if nwk::is_broadcast(a.peer) { 0x08 } else if secure { 0x20 | ask } else { ask });
        f.u8(a.dst_ep);
        f.u16(a.cluster);
        f.u16(a.profile);
        f.u8(a.src_ep);
        f.u8(a.counter);
        if secure {
            self.aps_secure(&mut f, payload);
        } else {
            f.bytes(payload);
        }
        if f.ok() {
            self.nwk_data(a.peer, f.as_slice());
        }
    }

    pub(crate) fn aps_group(&mut self, group: u16, cluster: u16, profile: u16, src_ep: u8, payload: &[u8]) {
        let mut f = Buf::new();
        f.u8(0x0C);
        f.u16(group);
        f.u16(cluster);
        f.u16(profile);
        f.u8(src_ep);
        self.aps_counter = self.aps_counter.wrapping_add(1);
        f.u8(self.aps_counter);
        f.bytes(payload);
        if f.ok() {
            self.nwk_data(APS_BROADCAST_RX_ON, f.as_slice());
        }
    }

    fn on_aps_command(&mut self, h: &nwk::Header, p: &[u8]) -> Option<()> {
        let fc = *p.first()?;
        let rest = p.get(2..)?;
        let mut body = [0u8; 96];
        let mut joined_with = None;
        let (len, secured) = if fc & 0x20 != 0 {
            let mut a = Reader::new(rest);
            let sc = a.u8()?;
            let counter = a.u32()?;
            let ext = if sc & 0x20 != 0 { a.u64()? } else { self.nib.tc_ext };
            let aux_len = a.pos();
            let cipher = a.rest();
            let key_id = (sc >> 3) & 3;
            let sc_calc = pack(&[(sc & !7, 0), (5, 0)]);
            let mut aad = [0u8; 15];
            aad[..2].copy_from_slice(&p[..2]);
            aad[2..2 + aux_len].copy_from_slice(&rest[..aux_len]);
            aad[2] = sc_calc;
            let aad = &aad[..2 + aux_len];
            let nonce = nwk::nonce(ext, counter, sc_calc);
            let work = body.get_mut(..cipher.len())?;
            let tc = self.nib.tc_ext;
            let joining = self.state == State::WaitKey && tc == 0;
            if !joining && (tc == super::NO_TRUST_CENTER || ext != tc) {
                self.diag.add(k::APS_UNAUTHORIZED_KEY);
                return None;
            }
            let installed = self.node.install_code.map(|code| crypto::install_code_key(&code));
            let links = [
                Some(self.nib.tclk),
                joining.then_some(super::DISTRIBUTED_LINK_KEY),
                (self.nib.tclk_state == 1).then_some(self.nib.tclk_new),
                installed.filter(|_| self.state == State::WaitKey),
            ];
            let mut plain = None;
            let mut unconfirmed = false;
            for (i, (link, kind)) in links.into_iter().zip(bdb::JOIN_LINK_KEYS).enumerate() {
                let Some(link) = link.filter(|_| self.bdb.admits(joining, kind)) else {
                    continue;
                };
                let key = aps_key(&link, key_id)?;
                work.copy_from_slice(cipher);
                plain = crypto::ccm_decrypt(&Aes128::with_engine(&key, H::AES), &nonce, aad, work);
                if plain.is_some() {
                    if i == 3 {
                        self.nib.tclk = link;
                    }
                    unconfirmed = i == 2;
                    joined_with = kind.filter(|_| joining);
                    break;
                }
            }
            let Some(len) = plain else {
                self.stats.bad_mic = self.stats.bad_mic.wrapping_add(1);
                self.diag.add(k::APS_DECRYPT_FAILURES);
                return None;
            };
            if !unconfirmed {
                if counter < self.tc_fc_next || counter == u32::MAX {
                    self.stats.replays = self.stats.replays.wrapping_add(1);
                    self.diag.add(k::APS_FC_FAILURE);
                    return None;
                }
                self.tc_fc_next = counter.wrapping_add(1);
            }
            (len, true)
        } else {
            body.get_mut(..rest.len())?.copy_from_slice(rest);
            (rest.len(), false)
        };
        let from_tc = h.src == 0x0000 && self.nib.tc_ext != super::NO_TRUST_CENTER;
        let mut r = Reader::new(&body[..len]);
        match r.u8()? {
            CMD_TRANSPORT_KEY => {
                let key_type = r.u8()?;
                let broadcast_update = key_type == KEY_NETWORK
                    && self.state == State::Up
                    && h.security
                    && nwk::is_broadcast(h.dst)
                    && h.src == 0x0000
                    && self.nib.tc_ext != super::NO_TRUST_CENTER;
                if !secured && !broadcast_update {
                    return None;
                }
                match key_type {
                    KEY_NETWORK => {
                        let key = r.key()?;
                        let seq = r.u8()?;
                        let dst = r.u64()?;
                        let src = r.u64()?;
                        if dst != self.ext && dst != 0 {
                            return None;
                        }
                        if self.state == State::WaitKey {
                            if self.nib.tc_ext != 0 && src != self.nib.tc_ext {
                                return None;
                            }
                            self.nib.key = key;
                            self.nib.key_seq = seq; crate::fwlog!(self.hal, key(0, seq));
                            self.nib.tc_ext = src;
                            self.bdb.join_key = joined_with.or(self.bdb.join_key);
                            let now = self.hal.now_ms();
                            self.network_up(now);
                        } else if self.state == State::Up && seq != self.nib.key_seq && src == self.nib.tc_ext {
                            self.nib.alt_key = key;
                            self.nib.alt_seq = seq; crate::fwlog!(self.hal, key(1, seq));
                            self.nib.alt_valid = true;
                            self.nib.alt_old = false;
                            for n in self.neighbors.iter_mut().filter(|n| n.fc_seq == seq) {
                                n.fc_next = 0;
                            }
                            self.upstream.forget_counters(seq);
                            self.children_forget_counters(seq);
                            self.store_network();
                        }
                    }
                    KEY_TC_LINK => {
                        let key = r.key()?;
                        if self.state == State::Up && matches!(self.tclk_step, 3 | 4) {
                            if key == self.nib.tclk {
                                self.tclk_refused(); crate::fwlog!(self.hal, tclk(1));
                                return None;
                            }
                            self.nib.tclk_new = key;
                            self.nib.tclk_state = 1;
                            self.store_network();
                            self.tclk_advance(5); crate::fwlog!(self.hal, tclk(0));
                        }
                    }
                    _ => {}
                }
            }
            CMD_TUNNEL => {
                let ext = r.u64()?;
                if self.state == State::Up && h.security && from_tc {
                    self.on_tunnel(ext, r.rest());
                }
            }
            CMD_REMOVE_DEVICE => {
                let ext = r.u64()?;
                if self.state == State::Up && secured && from_tc {
                    match ext == self.ext {
                        true => {
                            let now = self.hal.now_ms();
                            self.leave_at = Some(now.wrapping_add(100));
                            self.leave_rejoin = false;
                        }
                        false => self.on_remove_device(ext),
                    }
                }
            }
            CMD_SWITCH_KEY => {
                let seq = r.u8()?;
                if self.state == State::Up && h.security && from_tc && self.nib.alt_valid && !self.nib.alt_old && self.nib.alt_seq == seq {
                    self.switch_network_key();
                }
            }
            CMD_CONFIRM_KEY => {
                let status = r.u8()?;
                let key_type = r.u8()?;
                if secured && matches!(self.tclk_step, 5 | 6) && status == 0 && key_type == KEY_TC_LINK {
                    self.nib.tclk = self.nib.tclk_new;
                    self.nib.tclk_state = 2; crate::fwlog!(self.hal, tclk(2));
                    self.tc_fc_next = 0;
                    self.store_network();
                    self.tclk_step = 0;
                    self.steering_done();
                }
            }
            _ => {}
        }
        Some(())
    }

    pub(crate) fn switch_network_key(&mut self) {
        core::mem::swap(&mut self.nib.key, &mut self.nib.alt_key);
        core::mem::swap(&mut self.nib.key_seq, &mut self.nib.alt_seq);
        self.nib.alt_old = true;
        self.key = Aes128::with_engine(&self.nib.key, H::AES);
        self.store_network();
        self.log_event(super::diag::ev::KEY_SWITCH, self.nib.key_seq as u16, 0);
    }

    pub(crate) fn aps_command(&mut self, payload: &[u8], secure: bool) {
        let mut f = Buf::new();
        self.aps_counter = self.aps_counter.wrapping_add(1);
        if secure {
            f.u8(0x21);
            f.u8(self.aps_counter);
            self.aps_secure(&mut f, payload);
        } else {
            f.u8(0x01);
            f.u8(self.aps_counter);
            f.bytes(payload);
        }
        if f.ok() {
            self.nwk_data(0x0000, f.as_slice());
        }
    }

    pub(crate) fn aps_request_key(&mut self) {
        self.aps_command(&[CMD_REQUEST_KEY, KEY_TC_LINK], true);
    }

    pub(crate) fn aps_verify_key(&mut self) {
        let mut p = Buf::new();
        p.u8(CMD_VERIFY_KEY);
        p.u8(KEY_TC_LINK);
        p.u64(self.ext);
        p.bytes(&crypto::hmac_mmo(&self.nib.tclk_new, &[0x03]));
        self.aps_command(p.as_slice(), false);
    }
}

#[cfg(test)]
mod tests;
