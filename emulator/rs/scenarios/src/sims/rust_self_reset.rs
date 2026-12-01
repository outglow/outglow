use std::cell::Cell;
use std::rc::Rc;

use tc32emu::{Error, Machine};
use zbnode::Node;

use super::mixed::{build, finish, Fw};
use super::{Sim, SimCtx, SimDef};
use crate::air::NodeId;
use crate::session::R;

pub fn def() -> SimDef {
    SimDef {
        name: "rust_self_reset",
        doc: "a Rust bulb that its watchdog or its own software reset restarts goes on in the time of the world, as the bulb the world runs first and as one of the bulbs beside it",
        run,
    }
}

const D: NodeId = NodeId::Dut;
const B: NodeId = NodeId::Bulb(0);

fn reset_once(node: &mut Node, at_ms: f64, watchdog: bool) -> Rc<Cell<Option<f64>>> {
    let fired = Rc::new(Cell::new(None));
    let seen = fired.clone();
    let prev = node.m.update_time_hook.clone();
    node.m.update_time_hook = Some(Rc::new(move |m: &mut Machine| {
        if let Some(p) = &prev {
            p(m)?;
        }
        if seen.get().is_none() && m.ms() >= at_ms {
            seen.set(Some(m.ms()));
            return Err(if watchdog { Error::WatchdogReset } else { Error::SoftwareReset });
        }
        Ok(())
    }));
    fired
}

fn case(cx: &mut SimCtx, s: &mut Sim, id: NodeId, name: &str, short: u16, watchdog: bool) -> R<()> {
    let why = if watchdog { "the watchdog" } else { "a software reset" };
    let (w0, life0) = (s.w.t_off(id) + s.w.node(id).ms(), s.w.node(id).m.elapsed_ms());
    let resets0 = s.w.bulb_resets(id);
    let n0 = s.w.air.frames.len();
    let off = s.w.t_off(id);
    let at = s.w.node(id).ms() + 500.0;
    let fired = reset_once(s.w.node_mut(id), at, watchdog);
    s.run_until(2000.0, 10.0, |s| s.w.bulb_resets(id) > resets0)?;
    let Some(local) = fired.get() else {
        cx.check(s.now(), &format!("{name}: {why} restarts it"), false, "no reset");
        return Ok(());
    };
    let t_reset = off + local;
    cx.check(s.now(), &format!("{name}: {why} restarts it"), s.w.bulb_resets(id) == resets0 + 1, &format!("at {:.3} s", t_reset / 1000.0));
    let t_off = s.w.t_off(id);
    cx.check(s.now(), &format!("{name}: its clock starts again at the world's time of the reset"), (t_off - t_reset).abs() < 1e-3,
             &format!("offset {:.3} s, the reset at {:.3} s", t_off / 1000.0, t_reset / 1000.0));

    s.run_until(1000.0, 10.0, |_| false)?;
    let n1 = s.w.air.frames.len();
    let seq = s.w.coord.read_attrs(&mut s.w.air, short, 1, 0x0000, &[0x0004]);
    let answered = s.run_until(2000.0, 10.0, |s| s.w.coord.zcl_rsp.iter().any(|r| r.src == short && r.cluster == 0x0000 && r.cmd == Some(0x01) && r.ms >= t_reset))?;
    cx.check(s.now(), &format!("{name}: answers the coordinator's Read Attributes 1 s after the restart"), answered,
             &format!("ZCL seq {seq}, {} frames on air since", s.w.air.frames.len() - n1));

    let sent: Vec<f64> = s.w.air.frames[n0..].iter().filter(|f| f.who == id).map(|f| f.t0).collect();
    let after = sent.iter().filter(|t| **t >= t_reset).count();
    let past = sent.iter().filter(|t| **t < w0).count();
    let ordered = sent.windows(2).all(|w| w[0] <= w[1]);
    let first = sent.iter().copied().find(|t| *t >= t_reset).map_or(String::new(), |t| format!(", the first {:.0} ms after the reset", t - t_reset));
    cx.check(s.now(), &format!("{name}: its frames after the reset go on the air after it, in order, none into the past"), after > 0 && past == 0 && ordered,
             &format!("{} frames, {after} after the reset{first}, {past} before {:.3} s", sent.len(), w0 / 1000.0));

    let lived = s.w.node(id).m.elapsed_ms() - life0;
    let span = s.w.t_off(id) + s.w.node(id).ms() - w0;
    cx.check(s.now(), &format!("{name}: lived as long as the world ran"), (lived - span).abs() < 1.0,
             &format!("{:.3} s lived, {:.3} s of the world", lived / 1000.0, span / 1000.0));
    Ok(())
}

fn run(cx: &mut SimCtx) -> R<()> {
    let (mut s, b) = build(cx, &[(Fw::Rust, "D", [0x01, 0x0a, 0x52, 0x00, 0x00]), (Fw::Rust, "B", [0x02, 0x0a, 0x52, 0x00, 0x00])])?;
    assert_eq!((b[0].id, b[1].id), (D, B));
    s.w.set_t_off(B, 700.0);
    s.w.coord.start(&mut s.w.air);
    let (de, be) = (b[0].ext, b[1].ext);
    let joined = s.run_until(60_000.0, 50.0, |s| s.announced(de).is_some() && s.announced(be).is_some())?;
    let (sd, sb) = (s.announced(de), s.announced(be));
    cx.check(s.now(), "both bulbs join", joined, &format!("D {sd:?}, B {sb:?}"));
    if let (Some(sd), Some(sb)) = (sd, sb) {
        s.run(5000.0)?;
        case(cx, &mut s, D, "D (the first bulb)", sd, true)?;
        case(cx, &mut s, B, "B (a bulb beside it)", sb, false)?;
    }
    finish(cx, &s, &b);
    Ok(())
}
