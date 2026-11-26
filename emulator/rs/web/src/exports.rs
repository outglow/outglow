use std::cell::RefCell;

use crate::{elf_idle, elf_shift, Options, Sim, OBS_LEN};

struct State {
    sim: Option<Sim>,
    image: Vec<u8>,
    elf: Vec<u8>,
    arg: Vec<u8>,
    out: Vec<u8>,
    obs: [f64; OBS_LEN],
}

thread_local! {
    static ST: RefCell<State> = const {
        RefCell::new(State { sim: None, image: Vec::new(), elf: Vec::new(), arg: Vec::new(), out: Vec::new(), obs: [0.0; OBS_LEN] })
    };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}

#[no_mangle]
pub extern "C" fn image_buf(len: usize) -> *mut u8 {
    with(|s| {
        s.image = vec![0; len];
        s.image.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn elf_buf(len: usize) -> *mut u8 {
    with(|s| {
        s.elf = vec![0; len];
        s.elf.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn arg_buf(len: usize) -> *mut u8 {
    with(|s| {
        s.arg = vec![0; len];
        s.arg.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn sim_new(cpi: i32, channel: i32, coordinator: i32, log_frames: i32) -> i32 {
    with(|s| {
        let (shift, idle) = if s.elf.is_empty() { (None, None) } else { (elf_shift(&s.elf), elf_idle(&s.elf)) };
        let o = Options { shift, cpi: cpi as i64, idle, channel: channel as i64, log_frames: log_frames != 0 };
        match Sim::new(&s.image, o) {
            Ok(mut sim) => {
                sim.set_coordinator(coordinator != 0);
                s.sim = Some(sim);
                1
            }
            Err(e) => {
                s.out = e.into_bytes();
                s.sim = None;
                0
            }
        }
    })
}

#[no_mangle]
pub extern "C" fn sim_run(ms: f64) -> i32 {
    with(|s| match s.sim.as_mut() {
        Some(sim) => sim.run(ms).is_ok() as i32,
        None => 0,
    })
}

#[no_mangle]
pub extern "C" fn sim_now() -> f64 {
    with(|s| s.sim.as_ref().map(|x| x.now()).unwrap_or(-1.0))
}

#[no_mangle]
pub extern "C" fn sim_coordinator(present: i32) {
    with(|s| {
        if let Some(sim) = s.sim.as_mut() {
            sim.set_coordinator(present != 0);
        }
    })
}

#[no_mangle]
pub extern "C" fn sim_permit(seconds: i32) {
    with(|s| {
        if let Some(sim) = s.sim.as_mut() {
            sim.permit_joining(seconds.clamp(0, 255) as u8);
        }
    })
}

#[no_mangle]
pub extern "C" fn sim_zcl(cluster: i32, cmd: i32) -> i32 {
    with(|s| {
        let arg = std::mem::take(&mut s.arg);
        match s.sim.as_mut() {
            Some(sim) => sim.zcl(cluster as u16, cmd as u8, &arg) as i32,
            None => 0,
        }
    })
}

#[no_mangle]
pub extern "C" fn sim_observe() -> *const f64 {
    with(|s| {
        if let Some(sim) = s.sim.as_mut() {
            s.obs = *sim.observe();
        }
        s.obs.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn sim_log() -> usize {
    with(|s| {
        let text = s.sim.as_mut().map(|x| x.take_log()).unwrap_or_default();
        s.out.extend_from_slice(text.as_bytes());
        s.out.len()
    })
}

#[no_mangle]
pub extern "C" fn out_ptr() -> *const u8 {
    with(|s| s.out.as_ptr())
}

#[no_mangle]
pub extern "C" fn out_clear() {
    with(|s| s.out.clear())
}

#[no_mangle]
pub extern "C" fn regs_ptr() -> *const u8 {
    with(|s| s.sim.as_ref().map(|x| x.w.air.dut.m.regs.as_ptr()).unwrap_or(std::ptr::null()))
}

#[no_mangle]
pub extern "C" fn sram_ptr() -> *const u8 {
    with(|s| s.sim.as_ref().map(|x| x.w.air.dut.m.sram.as_ptr()).unwrap_or(std::ptr::null()))
}
