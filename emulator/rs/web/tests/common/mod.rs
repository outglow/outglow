use std::cell::Cell;
use std::rc::Rc;

use tc32emu::{Error, Machine};
use webemu::Sim;

pub fn restart_by_itself(s: &mut Sim, after_ms: f64, watchdog: bool) {
    let dut = &mut s.w.air.dut;
    let at = dut.ms() + after_ms;
    let fired = Rc::new(Cell::new(false));
    let prev = dut.m.update_time_hook.clone();
    dut.m.update_time_hook = Some(Rc::new(move |m: &mut Machine| {
        if let Some(p) = &prev {
            p(m)?;
        }
        if !fired.get() && m.ms() >= at {
            fired.set(true);
            return Err(if watchdog { Error::WatchdogReset } else { Error::SoftwareReset });
        }
        Ok(())
    }));
}
