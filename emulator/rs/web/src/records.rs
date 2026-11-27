use std::collections::VecDeque;

use crate::layout::{BUF_HEAD_LEN, REC_HEAD_LEN};

pub const RING_BYTES: usize = 256 * 1024;

struct Rec {
    kind: u8,
    seq: u32,
    t: f64,
    body: Vec<u8>,
}

impl Rec {
    fn size(&self) -> usize {
        REC_HEAD_LEN + self.body.len()
    }
}

pub struct Ring {
    recs: VecDeque<Rec>,
    bytes: usize,
    cap: usize,
    next: u32,
    pub dropped: u64,
}

impl Ring {
    pub fn new(cap: usize) -> Ring {
        Ring { recs: VecDeque::new(), bytes: 0, cap, next: 0, dropped: 0 }
    }

    pub fn set_capacity(&mut self, cap: usize) {
        self.cap = cap;
        self.trim();
    }

    pub fn produced(&self) -> u64 {
        self.next as u64
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn next_seq(&self) -> u32 {
        self.next
    }

    pub fn push(&mut self, kind: u8, t: f64, body: Vec<u8>) -> u32 {
        let body = if body.len() > u16::MAX as usize { body[..u16::MAX as usize].to_vec() } else { body };
        let seq = self.next;
        self.next = self.next.wrapping_add(1);
        let r = Rec { kind, seq, t, body };
        self.bytes += r.size();
        self.recs.push_back(r);
        self.trim();
        seq
    }

    fn trim(&mut self) {
        while self.bytes > self.cap {
            let Some(r) = self.recs.pop_front() else { break };
            self.bytes -= r.size();
            self.dropped += 1;
        }
    }

    pub fn take_into(&mut self, out: &mut Vec<u8>) {
        out.clear();
        let first = self.recs.front().map_or(self.next, |r| r.seq);
        out.extend_from_slice(&(self.recs.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.dropped as u32).to_le_bytes());
        out.extend_from_slice(&first.to_le_bytes());
        out.extend_from_slice(&((BUF_HEAD_LEN + self.bytes) as u32).to_le_bytes());
        for r in self.recs.drain(..) {
            out.push(r.kind);
            out.push(0);
            out.extend_from_slice(&(r.body.len() as u16).to_le_bytes());
            out.extend_from_slice(&r.seq.to_le_bytes());
            out.extend_from_slice(&r.t.to_le_bytes());
            out.extend_from_slice(&r.body);
        }
        self.bytes = 0;
    }
}
