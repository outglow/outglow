use std::collections::VecDeque;

use scenarios::pcap::Pcap;

use crate::layout::{BUF_HEAD_LEN, PSDU_MAX, REC_HEAD_LEN};

pub const RING_BYTES: usize = 256 * 1024;

struct Rec {
    kind: u8,
    node: u8,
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

    pub fn push(&mut self, node: u8, kind: u8, t: f64, body: Vec<u8>) -> u32 {
        let body = if body.len() > u16::MAX as usize { body[..u16::MAX as usize].to_vec() } else { body };
        let seq = self.next;
        self.next = self.next.wrapping_add(1);
        let r = Rec { kind, node, seq, t, body };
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
            out.push(r.node);
            out.extend_from_slice(&(r.body.len() as u16).to_le_bytes());
            out.extend_from_slice(&r.seq.to_le_bytes());
            out.extend_from_slice(&r.t.to_le_bytes());
            out.extend_from_slice(&r.body);
        }
        self.bytes = 0;
    }
}

pub struct FrameRing {
    t: Vec<f64>,
    len: Vec<u8>,
    data: Vec<u8>,
    cap: usize,
    head: usize,
    count: usize,
    pub dropped: u64,
}

impl FrameRing {
    pub fn new(cap: usize) -> FrameRing {
        FrameRing { t: vec![0.0; cap], len: vec![0; cap], data: vec![0; cap * PSDU_MAX], cap, head: 0, count: 0, dropped: 0 }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn push(&mut self, t: f64, psdu: &[u8]) {
        if self.cap == 0 {
            self.dropped += 1;
            return;
        }
        let i = (self.head + self.count) % self.cap;
        if self.count == self.cap {
            self.head = (self.head + 1) % self.cap;
            self.dropped += 1;
        } else {
            self.count += 1;
        }
        let n = psdu.len().min(PSDU_MAX);
        self.t[i] = t;
        self.len[i] = psdu.len().min(u8::MAX as usize) as u8;
        self.data[i * PSDU_MAX..i * PSDU_MAX + n].copy_from_slice(&psdu[..n]);
    }

    pub fn iter(&self) -> impl Iterator<Item = (f64, &[u8], usize)> {
        (0..self.count).map(move |k| {
            let i = (self.head + k) % self.cap;
            let len = self.len[i] as usize;
            (self.t[i], &self.data[i * PSDU_MAX..i * PSDU_MAX + len.min(PSDU_MAX)], len)
        })
    }

    pub fn pcap_into(&self, out: &mut Vec<u8>) {
        out.clear();
        let mut p = Pcap::new(out).expect("a Vec takes every write");
        for (t, psdu, len) in self.iter() {
            p.write_cut(t, psdu, len).expect("a Vec takes every write");
        }
    }
}
