use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use scenarios::air::{AirFrame, Channel, Fate, NodeId};
use scenarios::chan::Rng;

use crate::layout::{RSSI_AT_1M, RSSI_EDGE_DB, RSSI_FLOOR, PATH_EXPONENT};

pub fn rssi_at(d: f64, walls: f64) -> f64 {
    let d = d.max(1.0);
    RSSI_AT_1M - 10.0 * PATH_EXPONENT * d.log10() - walls * (d - 1.0)
}

pub fn lqi_of(rssi: i64) -> u8 {
    (255 * (rssi.clamp(-99, -15) + 99) / 84) as u8
}

pub fn loss_at(rssi: f64) -> f64 {
    ((RSSI_FLOOR + RSSI_EDGE_DB - rssi) / RSSI_EDGE_DB).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Default)]
pub struct Heard {
    pub at: f64,
    pub count: u64,
    pub lost: u64,
}

pub struct Range {
    pub walls: f64,
    pub pos: BTreeMap<NodeId, (f64, f64)>,
    pub off_air: BTreeSet<NodeId>,
    pub heard: BTreeMap<(NodeId, NodeId), Heard>,
    rng: Rng,
}

impl Range {
    pub fn new(walls: f64, seed: u32) -> Range {
        Range { walls, pos: BTreeMap::new(), off_air: BTreeSet::new(), heard: BTreeMap::new(), rng: Rng::new(seed) }
    }

    pub fn reseed(&mut self, seed: u32) {
        self.rng = Rng::new(seed);
    }

    pub fn distance(&self, a: NodeId, b: NodeId) -> f64 {
        let (pa, pb) = (self.pos.get(&a).copied().unwrap_or_default(), self.pos.get(&b).copied().unwrap_or_default());
        ((pa.0 - pb.0).powi(2) + (pa.1 - pb.1).powi(2)).sqrt()
    }

    pub fn rssi(&self, a: NodeId, b: NodeId) -> f64 {
        rssi_at(self.distance(a, b), self.walls)
    }

    pub fn on_air(&self, a: NodeId, b: NodeId) -> bool {
        !self.off_air.contains(&a) && !self.off_air.contains(&b)
    }

    fn fate(&mut self, sender: NodeId, rx: NodeId, t0: f64) -> Fate {
        if !self.on_air(sender, rx) {
            return Fate::Lost;
        }
        let rssi = self.rssi(sender, rx);
        if rssi < RSSI_FLOOR {
            return Fate::Lost;
        }
        let p = loss_at(rssi);
        let h = self.heard.entry((sender, rx)).or_default();
        if p > 0.0 && self.rng.random() < p {
            h.lost += 1;
            return Fate::Lost;
        }
        h.at = t0;
        h.count += 1;
        Fate::Ok(rssi.round() as i64)
    }
}

#[derive(Clone)]
pub struct RangeRef(pub Rc<RefCell<Range>>);

impl Channel for RangeRef {
    fn fate(&mut self, _idx: usize, sender: NodeId, rx: NodeId, t0: f64, _t1: f64, _psdu: &[u8], _rssi: i64) -> Fate {
        self.0.borrow_mut().fate(sender, rx, t0)
    }

    fn heard(&mut self, _idx: usize, _rx: NodeId, _frames: &[AirFrame]) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_metre_away_is_the_old_fixed_rssi_and_the_floor_is_reached_at_a_house_scale() {
        assert_eq!(rssi_at(0.0, 2.0), RSSI_AT_1M);
        assert_eq!(rssi_at(1.0, 3.0), RSSI_AT_1M);
        assert!(rssi_at(10.0, 2.0) > RSSI_FLOOR + RSSI_EDGE_DB);
        assert!(rssi_at(16.0, 2.0) < RSSI_FLOOR);
        assert!(rssi_at(16.0, 0.0) > rssi_at(16.0, 2.0));
        assert_eq!(loss_at(-50.0), 0.0);
        assert_eq!(loss_at(RSSI_FLOOR), 1.0);
        assert!((loss_at(RSSI_FLOOR + RSSI_EDGE_DB / 2.0) - 0.5).abs() < 1e-9);
        assert_eq!((lqi_of(-99), lqi_of(-15), lqi_of(-120), lqi_of(-57)), (0, 255, 0, 127));
    }

    #[test]
    fn out_of_reach_or_off_the_air_nothing_is_heard_and_near_everything_is() {
        let mut r = Range::new(2.0, 1);
        let (a, b, c) = (NodeId::Dut, NodeId::Coord, NodeId::Bulb(0));
        r.pos.insert(a, (0.0, 0.0));
        r.pos.insert(b, (3.0, 4.0));
        r.pos.insert(c, (20.0, 0.0));
        assert_eq!(r.distance(a, b), 5.0);
        for t in 0..100 {
            assert!(matches!(r.fate(a, b, t as f64), Fate::Ok(_)));
            assert_eq!(r.fate(a, c, t as f64), Fate::Lost);
        }
        assert_eq!(r.heard[&(a, b)].count, 100);
        assert!(!r.heard.contains_key(&(a, c)));
        r.off_air.insert(b);
        assert_eq!(r.fate(a, b, 0.0), Fate::Lost);
    }
}
