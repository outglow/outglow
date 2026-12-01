use super::aps::{ACK_WAIT_MS, MAX_FRAME_RETRIES as RETRIES};
use super::{Application, Core};
use crate::hal::Hal;
use crate::util::{due, Buf, Buffer, MAX_TRANSFER};

pub(crate) const MAX_ASDU: usize = MAX_TRANSFER;

pub(crate) fn read_reserve(table: bool) -> usize {
    if table {
        70
    } else {
        40
    }
}

pub(crate) fn cut<const N: usize>(_rsp: &Buffer<N>) -> bool {
    false
}

pub(crate) fn fits<const N: usize>(_rsp: &Buffer<N>, _octets: usize) -> bool {
    true
}
const BLOCK: usize = 64;
const BLOCK_SECURED: usize = 60;
const REASSEMBLY_MS: u32 = ACK_WAIT_MS * (1 + RETRIES as u32);

const FIRST: u8 = 1;
const SUBSEQUENT: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Addressing {
    pub peer: u16,
    pub dst_ep: u8,
    pub src_ep: u8,
    pub cluster: u16,
    pub profile: u16,
    pub counter: u8,
}

impl Addressing {
    const NONE: Addressing = Addressing { peer: 0xFFFF, dst_ep: 0, src_ep: 0, cluster: 0, profile: 0, counter: 0 };
}

#[derive(Debug)]
struct Incoming {
    active: bool,
    done: bool,
    a: Addressing,
    total: u8,
    block_len: u8,
    last_len: u8,
    got: u32,
    expires: u32,
    buf: [u8; MAX_TRANSFER],
}

#[derive(Debug)]
struct Outgoing {
    active: bool,
    secure: bool,
    a: Addressing,
    len: usize,
    block: u8,
    tries: u8,
    at: u32,
    buf: [u8; MAX_TRANSFER],
}

#[cfg(feature = "router")]
const QUEUED: usize = 1;
#[cfg(not(feature = "router"))]
const QUEUED: usize = 0;

#[derive(Debug)]
pub(crate) struct Frag {
    rx: Incoming,
    tx: Outgoing,
    next: [Outgoing; QUEUED],
}

impl Frag {
    #[inline(always)]
    pub(crate) fn new() -> Self {
        Frag { rx: Incoming::EMPTY, tx: Outgoing::EMPTY, next: [Outgoing::EMPTY; QUEUED] }
    }

    #[cfg(feature = "sleepy")]
    pub(crate) fn receiving(&self) -> bool {
        self.rx.active
    }

    #[cfg(feature = "sleepy")]
    pub(crate) fn sending(&self) -> bool {
        self.tx.active
    }

    pub(crate) fn reset(&mut self) {
        self.rx = Incoming::EMPTY;
        self.tx = Outgoing::EMPTY;
        self.next = [Outgoing::EMPTY; QUEUED];
    }
}

impl Incoming {
    const EMPTY: Incoming = Incoming {
        active: false,
        done: false,
        a: Addressing::NONE,
        total: 0,
        block_len: 0,
        last_len: 0,
        got: 0,
        expires: 0,
        buf: [0; MAX_TRANSFER],
    };
}

impl Outgoing {
    const EMPTY: Outgoing =
        Outgoing { active: false, secure: false, a: Addressing::NONE, len: 0, block: 0, tries: 0, at: 0, buf: [0; MAX_TRANSFER] };

    fn block_len(&self) -> usize {
        if self.secure {
            BLOCK_SECURED
        } else {
            BLOCK
        }
    }

    fn load(&mut self, a: Addressing, payload: &[u8], secure: bool) {
        self.active = true;
        self.secure = secure;
        self.a = a;
        self.len = payload.len();
        self.buf[..payload.len()].copy_from_slice(payload);
        self.block = 0;
        self.tries = 0;
    }

    fn blocks(&self) -> u8 {
        self.len.div_ceil(self.block_len()) as u8
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn on_fragment(&mut self, app: &mut impl Application, a: Addressing, kind: u8, block: u8, data: &[u8]) -> Option<()> {
        let now = self.hal.now_ms();
        self.frag_in_expire(now);
        let rx = &mut self.frag.rx;
        let index = match kind {
            FIRST => {
                if !((rx.active || rx.done) && rx.a == a) {
                    if data.is_empty() || block == 0 || block > 32 {
                        return None;
                    }
                    if (block as usize - 1) * data.len() >= MAX_TRANSFER {
                        return None;
                    }
                    rx.active = true;
                    rx.done = false;
                    rx.a = a;
                    rx.total = block;
                    rx.block_len = data.len() as u8;
                    rx.last_len = 0;
                    rx.got = 0;
                }
                0
            }
            SUBSEQUENT => block,
            _ => return None,
        };
        if rx.a != a || !(rx.active || rx.done) {
            return None;
        }
        if rx.active {
            if index >= rx.total {
                return None;
            }
            let at = index as usize * rx.block_len as usize;
            let last = index == rx.total - 1;
            if (!last && data.len() != rx.block_len as usize) || data.is_empty() || at + data.len() > MAX_TRANSFER {
                rx.active = false;
                return None;
            }
            rx.buf[at..at + data.len()].copy_from_slice(data);
            rx.got |= 1 << index;
            if last {
                rx.last_len = data.len() as u8;
            }
            rx.expires = now.wrapping_add(REASSEMBLY_MS);
        }
        let mut ack = Buf::new();
        ack.u8(0x82);
        ack.u8(a.src_ep);
        ack.u16(a.cluster);
        ack.u16(a.profile);
        ack.u8(a.dst_ep);
        ack.u8(a.counter);
        ack.u8(kind);
        ack.u8(index);
        ack.u8(0xFF);
        self.nwk_data(a.peer, ack.as_slice());

        let rx = &mut self.frag.rx;
        if rx.active && rx.got == u32::MAX >> (32 - rx.total as u32) {
            rx.active = false;
            rx.done = true;
            rx.expires = now.wrapping_add(REASSEMBLY_MS);
            let len = (rx.total as usize - 1) * rx.block_len as usize + rx.last_len as usize;
            let whole = rx.buf;
            self.aps_deliver(app, a.peer, a.peer, Some(a.dst_ep), a.src_ep, a.cluster, a.profile, &whole[..len], true);
        }
        Some(())
    }

    fn frag_in_expire(&mut self, now: u32) {
        let rx = &mut self.frag.rx;
        if (rx.active || rx.done) && due(now, rx.expires) {
            rx.active = false;
            rx.done = false;
        }
    }

    pub(crate) fn send_fragmented(&mut self, a: Addressing, payload: &[u8], secure: bool) {
        if !self.frag.tx.active {
            self.frag.tx.load(a, payload, secure);
            self.send_block();
        } else if let Some(next) = self.frag.next.iter_mut().find(|o| !o.active) {
            next.load(a, payload, secure);
        } else {
            self.diag.add(super::diag::k::APS_TX_UCAST_FAIL);
        }
    }

    fn frag_finished(&mut self) {
        self.frag.tx.active = false;
        if let Some(next) = self.frag.next.first_mut() {
            core::mem::swap(&mut self.frag.tx, next);
        }
        if self.frag.tx.active {
            self.send_block();
        }
    }

    fn send_block(&mut self) {
        let now = self.hal.now_ms();
        let tx = &mut self.frag.tx;
        tx.at = now.wrapping_add(ACK_WAIT_MS);
        let from = tx.block as usize * tx.block_len();
        let to = (from + tx.block_len()).min(tx.len);
        let secure = tx.secure;
        let mut f = Buf::new();
        f.u8(if secure { 0xE0 } else { 0xC0 });
        f.u8(tx.a.dst_ep);
        f.u16(tx.a.cluster);
        f.u16(tx.a.profile);
        f.u8(tx.a.src_ep);
        f.u8(tx.a.counter);
        if tx.block == 0 {
            f.u8(FIRST);
            f.u8(tx.blocks());
        } else {
            f.u8(SUBSEQUENT);
            f.u8(tx.block);
        }
        let peer = tx.a.peer;
        if secure {
            let mut block = [0u8; BLOCK_SECURED];
            let n = to - from;
            block[..n].copy_from_slice(&tx.buf[from..to]);
            self.aps_secure(&mut f, &block[..n]);
        } else {
            f.bytes(&tx.buf[from..to]);
        }
        if f.ok() {
            self.nwk_data(peer, f.as_slice());
            self.expect_answer(now);
        }
    }

    pub(crate) fn on_fragment_ack(&mut self, src: u16, counter: u8, block: u8, bits: u8) {
        let tx = &mut self.frag.tx;
        if !tx.active || tx.a.peer != src || tx.a.counter != counter || block != tx.block || bits & 1 == 0 {
            return;
        }
        tx.block += 1;
        tx.tries = 0;
        if tx.block >= tx.blocks() {
            self.frag_finished();
        } else {
            self.send_block();
        }
    }

    pub(crate) fn frag_timers(&mut self, now: u32) {
        self.frag_in_expire(now);
        if self.frag.tx.active && due(now, self.frag.tx.at) {
            self.frag.tx.tries += 1;
            if self.frag.tx.tries > RETRIES {
                self.frag_finished();
                self.diag.add(super::diag::k::APS_TX_UCAST_FAIL);
            } else {
                self.diag.add(super::diag::k::APS_TX_UCAST_RETRY);
                self.send_block();
            }
        }
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn frag_deadline(&self, now: u32) -> Option<u32> {
        let (rx, tx) = (&self.frag.rx, &self.frag.tx);
        super::deadline::soonest(now, [(rx.active || rx.done).then_some(rx.expires), tx.active.then_some(tx.at)].into_iter().flatten())
    }
}

#[cfg(test)]
mod tests;
