use std::time::Instant;

use webemu::{elf_idle, elf_shift, Options, Sim, OBS_LEN, OBS_PINS};

fn phase(s: &mut Sim, name: &str, until: impl Fn(&Sim) -> bool, max_ms: f64, chunk: f64) -> f64 {
    let t0 = s.now();
    let w0 = Instant::now();
    while s.now() - t0 < max_ms && !until(s) {
        if let Err(e) = s.run(chunk) {
            println!("{name}: {e}");
            break;
        }
        let _ = s.observe();
    }
    let wall = w0.elapsed().as_secs_f64() * 1000.0;
    let sim = s.now() - t0;
    println!("{name:<28} {sim:9.0} ms simulated in {wall:8.0} ms wall: x{:.2} real time   {}", sim / wall, s.summary());
    sim / wall
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let img = std::fs::read(&a[1]).expect("image");
    let elf = a.get(2).filter(|p| p.as_str() != "-").map(|p| std::fs::read(p).expect("elf"));
    let cpi: i64 = a.get(3).map(|s| s.parse().unwrap()).unwrap_or(3);
    let chunk: f64 = a.get(4).map(|s| s.parse().unwrap()).unwrap_or(1000.0 / 60.0);
    let use_idle = a.get(5).map(|s| s != "0").unwrap_or(true);
    let shift = elf.as_deref().and_then(elf_shift);
    let idle = if use_idle { elf.as_deref().and_then(elf_idle) } else { None };
    println!("shift from elf {shift:?}, guessed {:#x}, idle {idle:?}, cpi {cpi}, chunk {chunk:.2} ms",
             scenarios::image::link_shift(&img, None));
    let o = || Options { shift, cpi, idle, channel: 11, log_frames: true };

    let mut s = Sim::new(&img, o()).expect("sim");
    s.set_coordinator(false);
    phase(&mut s, "boot, first 1 s", |_| false, 1000.0, chunk);
    phase(&mut s, "alone, scanning, 10 s", |_| false, 10_000.0, chunk);
    let log = s.take_log();
    println!("--- log alone (last lines)");
    for l in log.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev() {
        println!("  {l}");
    }

    let mut s = Sim::new(&img, o()).expect("sim");
    phase(&mut s, "join the coordinator", |s| s.joined().is_some(), 60_000.0, chunk);
    phase(&mut s, "joined, settle 5 s", |_| false, 5_000.0, chunk);
    phase(&mut s, "joined, idle 20 s", |_| false, 20_000.0, chunk);
    let pins = |s: &mut Sim| {
        let o = *s.observe();
        let p = &o[OBS_LEN - OBS_PINS..];
        format!("PA0={:.3} PD4={:.3} duty0={:.3}", p[0], p[3 * 8 + 4], o[webemu::O_DUTY])
    };
    println!("light before: {}", pins(&mut s));
    s.zcl(0x0006, 0x00, &[]);
    s.run(1000.0).unwrap();
    println!("after Off: {}", pins(&mut s));
    s.zcl(0x0006, 0x01, &[]);
    s.run(1000.0).unwrap();
    println!("after On: {}", pins(&mut s));
    s.zcl(0x0008, 0x04, &[64, 0, 0]);
    s.run(1000.0).unwrap();
    println!("after Move to level 64: {}", pins(&mut s));
    let log = s.take_log();
    println!("--- log joined: {} lines, {} B; first and last lines", log.lines().count(), log.len());
    for l in log.lines().take(12) {
        println!("  {l}");
    }
    println!("  ...");
    for l in log.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev() {
        println!("  {l}");
    }
}
