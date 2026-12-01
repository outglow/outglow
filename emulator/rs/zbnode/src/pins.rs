use std::cell::RefCell;
use std::rc::Rc;

use tc32emu::Machine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    A,
    B,
    C,
    D,
    E,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    pub port: Port,
    pub bit: u8,
}

impl Pin {
    pub fn mask(self) -> u8 {
        1 << self.bit
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
    pin: Pin,
    level: bool,
    from: f64,
    to: f64,
}

impl Press {
    fn held(&self, ms: f64) -> bool {
        (self.from..self.to).contains(&ms)
    }
}

#[derive(Clone, Default)]
pub struct Presses(Rc<RefCell<Vec<Press>>>);

impl Presses {
    pub fn new(m: &mut Machine) -> Presses {
        let p = Presses::default();
        let prev_l = m.pad_levels_hook.clone();
        let p1 = p.clone();
        m.pad_levels_hook = Some(Rc::new(move |m: &mut Machine, port: usize, lvl: u8, flt: u8| {
            let (lvl, flt) = prev_l.as_ref().map_or((lvl, flt), |h| h(m, port, lvl, flt));
            p1.levels(m.ms(), port, lvl, flt)
        }));
        let prev_s = m.sleep_hook.clone();
        let p2 = p.clone();
        m.sleep_hook = Some(Rc::new(move |m: &mut Machine, left: i64| {
            let left = prev_s.as_ref().map_or(left, |h| h(m, left));
            match p2.next_edge(m.ms()) {
                Some(edge) => left.min(m.cycles_until_ms(edge)),
                None => left,
            }
        }));
        p
    }

    pub fn add(&self, pin: Pin, level: bool, at_ms: f64, for_ms: f64) {
        self.0.borrow_mut().push(Press { pin, level, from: at_ms, to: at_ms + for_ms });
    }

    pub fn release(&self, pin: Pin, at_ms: f64) {
        for p in self.0.borrow_mut().iter_mut().filter(|p| p.pin == pin && p.to > at_ms) {
            p.to = at_ms.max(p.from);
        }
    }

    pub fn levels(&self, ms: f64, port: usize, lvl: u8, flt: u8) -> (u8, u8) {
        self.0.borrow().iter().filter(|p| p.pin.port as usize == port && p.held(ms)).fold((lvl, flt), |(lvl, flt), p| {
            let mask = p.pin.mask();
            (if p.level { lvl | mask } else { lvl & !mask }, flt & !mask)
        })
    }

    pub fn next_edge(&self, ms: f64) -> Option<f64> {
        self.0.borrow().iter().flat_map(|p| [p.from, p.to]).filter(|t| *t > ms).min_by(f64::total_cmp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PA3: Pin = Pin { port: Port::A, bit: 3 };
    const PA5: Pin = Pin { port: Port::A, bit: 5 };

    fn presses() -> Presses {
        let p = Presses::default();
        p.add(PA3, false, 10.0, 5.0);
        p.add(PA5, true, 12.0, 8.0);
        p
    }

    #[test]
    fn a_held_pin_takes_the_level_of_the_press_and_does_not_float() {
        let p = presses();
        for (ms, want) in [
            (9.999, (0x0F, 0x28)),
            (10.0, (0x07, 0x20)),
            (12.0, (0x27, 0x00)),
            (14.999, (0x27, 0x00)),
            (15.0, (0x2F, 0x08)),
            (19.999, (0x2F, 0x08)),
            (20.0, (0x0F, 0x28)),
        ] {
            assert_eq!(p.levels(ms, 0, 0x0F, 0x28), want, "at {} ms", ms);
        }
        assert_eq!(p.levels(12.0, 1, 0x0F, 0x28), (0x0F, 0x28), "another port");
    }

    #[test]
    fn a_released_pin_floats_again_from_then_on() {
        let p = presses();
        p.add(PA3, true, 30.0, f64::MAX);
        p.release(PA3, 40.0);
        assert_eq!(p.levels(35.0, 0, 0x00, 0x08), (0x08, 0x00));
        assert_eq!(p.levels(40.0, 0, 0x00, 0x08), (0x00, 0x08));
        assert_eq!(p.levels(12.0, 0, 0x0F, 0x28), (0x27, 0x00), "the presses before stay");
        assert_eq!(p.next_edge(36.0), Some(40.0));
    }

    #[test]
    fn the_next_edge_is_the_first_start_or_end_after_now() {
        let p = presses();
        for (ms, want) in [(0.0, Some(10.0)), (10.0, Some(12.0)), (12.0, Some(15.0)), (15.0, Some(20.0)), (20.0, None)] {
            assert_eq!(p.next_edge(ms), want, "at {} ms", ms);
        }
    }

    #[test]
    fn every_port_has_its_index_in_the_pad_registers() {
        let index: Vec<usize> = [Port::A, Port::B, Port::C, Port::D, Port::E].iter().map(|p| *p as usize).collect();
        assert_eq!(index, [0, 1, 2, 3, 4]);
        assert_eq!(Pin { port: Port::C, bit: 7 }.mask(), 0x80);
    }
}
