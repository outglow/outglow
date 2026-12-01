use zigbee::hal::NvItem;
use zigbee::mac::{self, Addr};
use zigbee::stack::{Application, Stack, State};
use zigbee::util::Buf;

use super::{Model, Net, SimHal, COORD_EXT};

pub const EP: u8 = 5;
pub const CLUSTER: u16 = 0xFC01;
pub const EXT: u64 = 0xA4C1_3800_0000_0055;

#[doc = include_str!("../docs/rig.md")]
pub struct Rig<M: Model, A: Application> {
    pub net: Net<M>,
    pub port: usize,
    pub stack: Stack<SimHal, A>,
    pub seq: u8,
}

pub fn hal<M: Model>(net: &Net<M>, port: usize) -> SimHal {
    SimHal { air: net.air.clone(), id: port, bx: Box::new(zigbee::BlackBox::EMPTY) }
}

impl<M: Model, A: Application> Rig<M, A> {
    pub fn new(app: A) -> Self {
        let net = Net::<M>::new();
        let port = net.air.borrow_mut().add_port(EXT);
        let stack = Stack::with(hal(&net, port), M::node(&M::IDENTITY), |_| app);
        Rig { net, port, stack, seq: 0x80 }
    }

    pub fn joined(app: A) -> Self {
        let mut rig = Self::new(app);
        for _ in 0..20_000 {
            if rig.stack.state() == State::Up && rig.net.coord.devices.iter().any(|d| d.ext == EXT && d.announced && d.verified) {
                return rig;
            }
            rig.run(1);
        }
        panic!("the application's node did not join");
    }

    pub fn run(&mut self, ms: u32) {
        for _ in 0..ms {
            self.net.run(1);
            self.stack.step();
        }
    }

    pub fn restart(&mut self, app: A) {
        self.net.air.borrow_mut().ports[self.port].queue.clear();
        self.stack = Stack::with(hal(&self.net, self.port), M::node(&M::IDENTITY), |_| app);
    }

    pub fn short(&self) -> u16 {
        self.stack.short_address()
    }

    pub fn send(&mut self, ep: u8, cluster: u16, header: &[u8], cmd: u8, payload: &[u8]) -> u8 {
        self.seq += 1;
        let mut zcl = header.to_vec();
        zcl.extend_from_slice(&[self.seq, cmd]);
        zcl.extend_from_slice(payload);
        let aps = self.net.coord.aps_frame(0x40, ep, cluster, 0x0104, 1, &zcl);
        self.net.coord.nwk_data(self.short(), &aps);
        self.seq
    }

    pub fn answers(&self, cluster: u16, seq_at: usize, seq: u8) -> Vec<(u8, Vec<u8>)> {
        let rx = &self.net.coord;
        rx.zcl_rx.iter().zip(rx.zcl_rx_ep.iter()).filter(|((src, c, f), _)| *src == self.short() && *c == cluster && f.get(seq_at) == Some(&seq)).map(|((_, _, f), ep)| (*ep, f.clone())).collect()
    }

    pub fn asked(&mut self, ep: u8, cluster: u16, fc: u8, cmd: u8, payload: &[u8]) -> Vec<(u8, Vec<u8>)> {
        let seq = self.send(ep, cluster, &[fc], cmd, payload);
        self.run(100);
        self.answers(cluster, 1, seq).into_iter().map(|(ep, f)| (ep, [&f[..1], &f[2..]].concat())).collect()
    }

    pub fn zcl(&mut self, fc: u8, cmd: u8, payload: &[u8]) -> Vec<Vec<u8>> {
        self.asked(EP, CLUSTER, fc, cmd, payload).into_iter().map(|(ep, f)| [&[ep][..], &f].concat()).collect()
    }

    pub fn zcl_mfr(&mut self, code: u16, fc: u8, cmd: u8, payload: &[u8]) -> Vec<Vec<u8>> {
        let c = code.to_le_bytes();
        let seq = self.send(EP, CLUSTER, &[fc | 0x04, c[0], c[1]], cmd, payload);
        self.run(100);
        self.answers(CLUSTER, 3, seq).into_iter().map(|(_, f)| [&f[..3], &f[4..]].concat()).collect()
    }

    pub fn zdo(&mut self, cluster: u16, payload: &[u8]) -> Vec<u8> {
        let short = self.short();
        self.net.coord.zdo(short, cluster, payload);
        self.run(100);
        self.net.coord.last_zdo(short, cluster | 0x8000).unwrap()[1..].to_vec()
    }

    pub fn bind(&mut self, ep: u8) -> u8 {
        self.bind_to(ep, CLUSTER)
    }

    pub fn bind_to(&mut self, ep: u8, cluster: u16) -> u8 {
        let mut p = EXT.to_le_bytes().to_vec();
        p.push(ep);
        p.extend_from_slice(&cluster.to_le_bytes());
        p.push(3);
        p.extend_from_slice(&COORD_EXT.to_le_bytes());
        p.push(1);
        self.zdo(0x0021, &p)[0]
    }

    pub fn reports(&self) -> Vec<(u8, Vec<u8>)> {
        self.reports_of(CLUSTER)
    }

    pub fn reports_of(&self, cluster: u16) -> Vec<(u8, Vec<u8>)> {
        let rx = &self.net.coord;
        rx.zcl_rx.iter().zip(rx.zcl_rx_ep.iter()).filter(|((_, c, f), _)| *c == cluster && f.get(2) == Some(&0x0A)).map(|((_, _, f), ep)| (*ep, f[3..].to_vec())).collect()
    }

    pub fn tables(&self) -> Vec<u8> {
        self.net.air.borrow().ports[self.port].nv[&(NvItem::Tables as u8)].clone()
    }

    pub fn interpan(&mut self, to: Option<u64>, cmd: u8, payload: &[u8]) {
        let from = 0x00AA_BBCC_DDEE_FF01;
        let ports = self.net.air.borrow().ports.len();
        let port = (0..ports).find(|p| self.net.air.borrow().ports[*p].ext == from).unwrap_or_else(|| self.net.air.borrow_mut().add_port(from));
        let mut f = Buf::new();
        mac::Header {
            frame_type: mac::FRAME_DATA,
            security: false,
            pending: false,
            ack_request: to.is_some(),
            seq: cmd,
            dst_pan: 0xFFFF,
            dst: to.map_or(Addr::Short(0xFFFF), Addr::Ext),
            src_pan: 0x1234,
            src: Addr::Ext(from),
        }
        .write(&mut f);
        f.u16(0x000B);
        f.u8(if to.is_some() { 0x03 } else { 0x0B });
        f.u16(0x1000);
        f.u16(0xC05E);
        f.bytes(&[0x11, cmd, cmd, 0x78, 0x56, 0x34, 0x12]);
        f.bytes(payload);
        self.net.air.borrow_mut().transmit(port, f.as_slice());
        self.run(20);
    }

    pub fn touchlink_identify(&mut self, seconds: u16) {
        self.interpan(None, 0x00, &[0x05, 0x12]);
        self.interpan(Some(EXT), 0x06, &seconds.to_le_bytes());
    }

    pub fn touchlink_answers(&mut self) -> Vec<(u8, Vec<u8>)> {
        let from = 0x00AA_BBCC_DDEE_FF01;
        let port = (0..self.net.air.borrow().ports.len()).find(|p| self.net.air.borrow().ports[*p].ext == from).unwrap();
        let mut out = vec![];
        while let Some((mpdu, _)) = self.net.air.borrow_mut().ports[port].queue.pop_front() {
            let (h, off) = mac::Header::parse(&mpdu).unwrap();
            let p = &mpdu[off..];
            if h.dst == Addr::Ext(from) && p[0] & 3 == 3 {
                out.push((p[9], p[10..].to_vec()));
            }
        }
        out
    }
}
