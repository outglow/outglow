use std::cell::RefCell;

use crate::layout::{ADDR_DEVICE, ADDR_GROUP, API_VERSION, E_ARG, E_FULL, E_IMAGE, E_NOT_JOINED, E_NO_SIM, E_OFF, E_OK, E_STOPPED, N_DEVICE};
use crate::{elf_idle, elf_shift, Added, Options, Sim, To, ACT_LEN, BLE_OBS_LEN, LINKS_LEN, NODES_LEN, OBS_LEN, PINS_LEN};

struct State {
    sim: Option<Sim>,
    image: Vec<u8>,
    elf: Vec<u8>,
    arg: Vec<u8>,
    out: Vec<u8>,
    obs: [f64; OBS_LEN],
    pins: [f64; PINS_LEN],
    act: [f64; ACT_LEN],
    nodes: [f64; NODES_LEN],
    links: [f64; LINKS_LEN],
    ble: [f64; BLE_OBS_LEN],
}

thread_local! {
    static ST: RefCell<State> = const {
        RefCell::new(State { sim: None, image: Vec::new(), elf: Vec::new(), arg: Vec::new(), out: Vec::new(), obs: [0.0; OBS_LEN], pins: [0.0; PINS_LEN], act: [0.0; ACT_LEN], nodes: [0.0; NODES_LEN], links: [0.0; LINKS_LEN], ble: [0.0; BLE_OBS_LEN] })
    };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}

fn fail(s: &mut State, code: i32, text: &str) -> i32 {
    s.out.clear();
    s.out.extend_from_slice(text.as_bytes());
    code
}

fn with_sim(f: impl FnOnce(&mut Sim, &mut Vec<u8>, Vec<u8>) -> Result<(), (i32, String)>) -> i32 {
    with(|s| {
        let arg = std::mem::take(&mut s.arg);
        let Some(sim) = s.sim.as_mut() else { return fail(s, E_NO_SIM, "no emulation: sim_new first") };
        match f(sim, &mut s.out, arg) {
            Ok(()) => E_OK,
            Err((code, text)) => fail(s, code, &text),
        }
    })
}

#[no_mangle]
pub extern "C" fn api_version() -> u32 {
    API_VERSION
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

fn sector(at: i32, what: &str) -> Result<Option<usize>, String> {
    match at {
        -1 => Ok(None),
        a => usize::try_from(a).map(Some).map_err(|_| format!("{what} sector {a}: -1 or a sector")),
    }
}

type Placed = (Option<i64>, Option<(u32, u32)>, Option<u32>);

fn placed(elf: &[u8], shift: i32, idle_lo: i32, idle_hi: i32) -> Result<Placed, String> {
    if idle_lo < 0 || idle_hi < idle_lo {
        return Err(format!("idle loop {idle_lo:#x}..{idle_hi:#x}"));
    }
    let has = !elf.is_empty();
    let shift = if shift >= 0 { Some(shift as i64) } else if has { elf_shift(elf) } else { None };
    let idle = if idle_hi > idle_lo { Some((idle_lo as u32, (idle_hi - idle_lo) as u32)) } else if has { elf_idle(elf) } else { None };
    Ok((shift, idle, has.then(|| scenarios::image::elf_symbol(elf, "ZB_TRACE")).flatten()))
}

#[no_mangle]
pub extern "C" fn sim_new(cpi: i32, channel: i32, coordinator: i32, log_frames: i32, shift: i32, idle_lo: i32, idle_hi: i32) -> i32 {
    with(|s| {
        s.sim = None;
        if !(1..=64).contains(&cpi) || !(11..=26).contains(&channel) {
            return fail(s, E_ARG, &format!("cpi {cpi} or channel {channel} out of range"));
        }
        let (shift, idle, ring) = match placed(&s.elf, shift, idle_lo, idle_hi) {
            Ok(p) => p,
            Err(e) => return fail(s, E_ARG, &e),
        };
        let o = Options { shift, cpi: cpi as i64, idle, channel: channel as i64, log_frames: log_frames != 0 };
        match Sim::new(&s.image, o) {
            Ok(mut sim) => {
                sim.set_coordinator(coordinator != 0);
                if !s.elf.is_empty() {
                    sim.set_fwlog(ring);
                }
                s.elf.clear();
                s.sim = Some(sim);
                E_OK
            }
            Err(e) => fail(s, E_IMAGE, &e),
        }
    })
}

#[no_mangle]
pub extern "C" fn sim_add(kind: i32, x: f64, y: f64, shift: i32, idle_lo: i32, idle_hi: i32, counter_at: i32, mac_at: i32) -> i32 {
    with(|s| {
        let arg = std::mem::take(&mut s.arg);
        let (img, elf) = (std::mem::take(&mut s.image), std::mem::take(&mut s.elf));
        let Some(sim) = s.sim.as_mut() else { return fail(s, E_NO_SIM, "no emulation: sim_new first") };
        if sim.node_count() >= crate::NODES_MAX {
            return fail(s, E_FULL, &format!("the world has its {} nodes", crate::NODES_MAX));
        }
        let name = String::from_utf8_lossy(&arg).trim().to_string();
        let name = if name.is_empty() { format!("node{}", sim.node_count()) } else { name };
        let r = match u8::try_from(kind) {
            Ok(N_DEVICE) => placed(&elf, shift, idle_lo, idle_hi).and_then(|(shift, idle, fwlog)| {
                let a = Added { shift, idle, counter_at: sector(counter_at, "counter")?, mac_at: sector(mac_at, "MAC")?, fwlog };
                sim.add_device(&img, &name, a).map_err(|e| format!("{name}: {e}"))
            }),
            Ok(k) => sim.add_scripted(k, &name),
            Err(_) => Err(format!("node kind {kind}")),
        };
        let r = r.and_then(|i| sim.place(i, x, y).map(|_| i));
        match r {
            Ok(i) => {
                s.out.clear();
                s.out.push(i as u8);
                E_OK
            }
            Err(e) => fail(s, if kind == N_DEVICE as i32 { E_IMAGE } else { E_ARG }, &e),
        }
    })
}

fn node_arg(node: i32) -> Result<usize, (i32, String)> {
    usize::try_from(node).map_err(|_| (E_ARG, format!("node {node}")))
}

#[no_mangle]
pub extern "C" fn sim_remove(node: i32) -> i32 {
    with_sim(|sim, _, _| sim.remove(node_arg(node)?).map_err(|e| (E_ARG, e)))
}

#[no_mangle]
pub extern "C" fn sim_place(node: i32, x: f64, y: f64) -> i32 {
    with_sim(|sim, _, _| sim.place(node_arg(node)?, x, y).map_err(|e| (E_ARG, e)))
}

#[no_mangle]
pub extern "C" fn sim_walls(db_per_m: f64) -> i32 {
    with_sim(|sim, _, _| sim.set_walls(db_per_m).map_err(|e| (E_ARG, e)))
}

#[no_mangle]
pub extern "C" fn sim_seed(seed: f64) -> i32 {
    with_sim(|sim, _, _| match seed {
        v if v.fract() == 0.0 && (0.0..=u32::MAX as f64).contains(&v) => {
            sim.set_seed(v as u32);
            Ok(())
        }
        v => Err((E_ARG, format!("seed {v}: 0..2^32-1"))),
    })
}

#[no_mangle]
pub extern "C" fn sim_select(node: i32) -> i32 {
    with_sim(|sim, _, _| sim.select(node_arg(node)?).map_err(|e| (E_ARG, e)))
}

#[no_mangle]
pub extern "C" fn sim_mac(at: i32) -> i32 {
    with_sim(|sim, _, _| sim.set_mac(usize::try_from(at).map_err(|_| (E_ARG, format!("MAC sector {at}")))?).map_err(|e| (E_ARG, e)))
}

#[no_mangle]
pub extern "C" fn sim_nodes() -> *const f64 {
    with(|s| {
        if let Some(sim) = s.sim.as_mut() {
            s.nodes = *sim.nodes_table();
        }
        s.nodes.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn sim_links() -> *const f64 {
    with(|s| {
        if let Some(sim) = s.sim.as_mut() {
            s.links.copy_from_slice(sim.links_table());
        }
        s.links.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn sim_run(ms: f64) -> i32 {
    if !ms.is_finite() || ms < 0.0 {
        return with(|s| fail(s, E_ARG, &format!("sim_run({ms})")));
    }
    with_sim(|sim, _, _| sim.run(ms).map_err(|e| (E_STOPPED, e)))
}

#[no_mangle]
pub extern "C" fn sim_now() -> f64 {
    with(|s| s.sim.as_ref().map(|x| x.now()).unwrap_or(-1.0))
}

#[no_mangle]
pub extern "C" fn sim_coordinator(present: i32) -> i32 {
    with_sim(|sim, _, _| {
        sim.set_coordinator(present != 0);
        Ok(())
    })
}

#[no_mangle]
pub extern "C" fn sim_permit(seconds: i32) -> i32 {
    with_sim(|sim, _, _| match u8::try_from(seconds) {
        Ok(v) => {
            sim.permit_joining(v);
            Ok(())
        }
        Err(_) => Err((E_ARG, format!("permit joining for {seconds} s: 0..255"))),
    })
}

#[no_mangle]
pub extern "C" fn sim_zcl(cluster: i32, cmd: i32) -> i32 {
    with_sim(|sim, _, arg| {
        let (Ok(cluster), Ok(cmd)) = (u16::try_from(cluster), u8::try_from(cmd)) else {
            return Err((E_ARG, format!("cluster {cluster} or command {cmd} out of range")));
        };
        if sim.zcl(cluster, cmd, &arg) {
            Ok(())
        } else {
            Err((E_NOT_JOINED, "not joined yet: the command was not sent".into()))
        }
    })
}

fn not_joined() -> (i32, String) {
    (E_NOT_JOINED, "not joined yet: the command was not sent".into())
}

#[no_mangle]
pub extern "C" fn sim_zcl_ex(ep: i32, addr_mode: i32, dst: i32, cluster: i32, cmd: i32, mfg: i32, general: i32) -> i32 {
    with_sim(|sim, out, arg| {
        let (Ok(ep), Ok(cluster), Ok(cmd)) = (u8::try_from(ep), u16::try_from(cluster), u8::try_from(cmd)) else {
            return Err((E_ARG, format!("endpoint {ep}, cluster {cluster} or command {cmd} out of range")));
        };
        let to = match (u8::try_from(addr_mode), u16::try_from(dst)) {
            (Ok(ADDR_DEVICE), _) => To::Endpoint(ep),
            (Ok(ADDR_GROUP), Ok(g)) => To::Group(g),
            _ => return Err((E_ARG, format!("address mode {addr_mode} with {dst}: {ADDR_DEVICE} (device) or {ADDR_GROUP} (group 0..0xffff)"))),
        };
        let mfg = match mfg {
            -1 => None,
            m => Some(u16::try_from(m).map_err(|_| (E_ARG, format!("manufacturer code {m}: -1 or 0..0xffff")))?),
        };
        let seq = sim.zcl_to(to, cluster, cmd, &arg, mfg, general != 0).ok_or_else(not_joined)?;
        out.clear();
        out.push(seq);
        Ok(())
    })
}

#[no_mangle]
pub extern "C" fn sim_zdo(cluster: i32) -> i32 {
    with_sim(|sim, out, arg| {
        let Ok(cluster) = u16::try_from(cluster) else { return Err((E_ARG, format!("ZDO cluster {cluster} out of range"))) };
        let seq = sim.zdo(cluster, &arg).ok_or_else(not_joined)?;
        out.clear();
        out.push(seq);
        Ok(())
    })
}

#[no_mangle]
pub extern "C" fn sim_ring(bytes: i32) -> i32 {
    with_sim(|sim, _, _| match usize::try_from(bytes) {
        Ok(v) if v > 0 => {
            sim.ring.set_capacity(v);
            Ok(())
        }
        _ => Err((E_ARG, format!("ring of {bytes} bytes"))),
    })
}

#[no_mangle]
pub extern "C" fn sim_fwlog(addr: f64) -> i32 {
    with_sim(|sim, _, _| match addr {
        0.0 => {
            sim.set_fwlog(None);
            Ok(())
        }
        a if a.fract() == 0.0 && (tc32emu::SRAM_BASE as f64..(tc32emu::SRAM_BASE as f64 + 0x10000 as f64)).contains(&a) => {
            sim.set_fwlog(Some(a as u32));
            Ok(())
        }
        a => Err((E_ARG, format!("ZB_TRACE at {a}: 0 (none) or an address of SRAM"))),
    })
}

#[no_mangle]
pub extern "C" fn sim_records() -> i32 {
    with_sim(|sim, out, _| {
        sim.take_records(out);
        Ok(())
    })
}

#[no_mangle]
pub extern "C" fn sim_pcap() -> i32 {
    with_sim(|sim, out, _| {
        sim.pcap.pcap_into(out);
        Ok(())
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
pub extern "C" fn sim_pins() -> *const f64 {
    with(|s| {
        if let Some(sim) = s.sim.as_mut() {
            sim.pins(&mut s.pins);
        }
        s.pins.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn sim_activity() -> *const f64 {
    with(|s| {
        if let Some(sim) = s.sim.as_mut() {
            sim.activity(&mut s.act);
        }
        s.act.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn sim_pin_hold(index: i32, level: i32) -> i32 {
    with_sim(|sim, _, _| {
        let level = match level {
            -1 => None,
            0 => Some(false),
            1 => Some(true),
            _ => return Err((E_ARG, format!("level {level}: -1 (let go), 0 or 1"))),
        };
        sim.hold_pin(usize::try_from(index).unwrap_or(usize::MAX), level).map_err(|e| (E_ARG, e))
    })
}

#[no_mangle]
pub extern "C" fn sim_power(on: i32) -> i32 {
    with_sim(|sim, _, _| match on {
        0 | 1 => sim.power(on == 1).map_err(|e| (E_STOPPED, e)),
        _ => Err((E_ARG, format!("power {on}: 0 (off) or 1 (on)"))),
    })
}

#[no_mangle]
pub extern "C" fn sim_reset() -> i32 {
    with_sim(|sim, _, _| {
        let off = !sim.powered();
        sim.reset().map_err(|e| (if off { E_OFF } else { E_STOPPED }, e))
    })
}

#[no_mangle]
pub extern "C" fn sim_factory_reset() -> i32 {
    with_sim(|sim, _, _| sim.factory_reset().map_err(|e| (E_STOPPED, e)))
}

#[no_mangle]
pub extern "C" fn sim_erase_nv() -> i32 {
    with_sim(|sim, _, _| sim.erase_nv().map_err(|e| (E_STOPPED, e)))
}

#[no_mangle]
pub extern "C" fn sim_counter_at(at: i32) -> i32 {
    with_sim(|sim, _, _| sim.set_counter_at(sector(at, "counter").map_err(|e| (E_ARG, e))?).map_err(|e| (E_ARG, e)))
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
pub extern "C" fn out_len() -> usize {
    with(|s| s.out.len())
}

#[no_mangle]
pub extern "C" fn out_clear() {
    with(|s| s.out.clear())
}

#[no_mangle]
pub extern "C" fn regs_ptr() -> *const u8 {
    with(|s| s.sim.as_ref().map(|x| x.machine().regs.as_ptr()).unwrap_or(std::ptr::null()))
}

#[no_mangle]
pub extern "C" fn sram_ptr() -> *const u8 {
    with(|s| s.sim.as_ref().map(|x| x.machine().sram.as_ptr()).unwrap_or(std::ptr::null()))
}

#[no_mangle]
pub extern "C" fn sim_ble_connect(node: i32) -> i32 {
    with_sim(|sim, _, _| sim.ble_connect(node_arg(node)?))
}

#[no_mangle]
pub extern "C" fn sim_ble_disconnect() -> i32 {
    with_sim(|sim, _, _| sim.ble_disconnect())
}

#[no_mangle]
pub extern "C" fn sim_ble_command(op: i32, a: i32, b: i32) -> i32 {
    with_sim(|sim, _, _| {
        let (Ok(op), Ok(a), Ok(b)) = (u8::try_from(op), u16::try_from(a), u8::try_from(b)) else {
            return Err((E_ARG, format!("app command {op} with {a}, {b} out of range")));
        };
        sim.ble_command(op, a, b)
    })
}

fn handle_arg(handle: i32) -> Result<u16, (i32, String)> {
    u16::try_from(handle).ok().filter(|h| *h > 0).ok_or_else(|| (E_ARG, format!("ATT handle {handle}: 1..0xffff")))
}

#[no_mangle]
pub extern "C" fn sim_ble_read(handle: i32) -> i32 {
    with_sim(|sim, _, _| sim.ble_read(handle_arg(handle)?))
}

#[no_mangle]
pub extern "C" fn sim_ble_write(handle: i32) -> i32 {
    with_sim(|sim, _, arg| sim.ble_write(handle_arg(handle)?, &arg))
}

#[no_mangle]
pub extern "C" fn sim_ble() -> *const f64 {
    with(|s| {
        if let Some(sim) = s.sim.as_mut() {
            s.ble = *sim.ble_table();
        }
        s.ble.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn sim_ble_adverts() -> i32 {
    with_sim(|sim, out, _| {
        sim.ble_adverts(out);
        Ok(())
    })
}

#[no_mangle]
pub extern "C" fn sim_ble_gatt() -> i32 {
    with_sim(|sim, out, _| {
        sim.ble_gatt(out);
        Ok(())
    })
}
