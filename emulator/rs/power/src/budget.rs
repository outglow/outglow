use crate::{Entry, Part, MS_PER_HOUR};

pub const MS_PER_DAY: f64 = 24.0 * MS_PER_HOUR;

pub const SLEEPS: [(&str, &str, &str); 5] = [
    ("suspend", "suspend", "Suspend"),
    ("deep", "deep_k32", "Deep sleep, nothing kept"),
    ("deep_8k", "deep_8k_k32", "Deep sleep, 8 kB kept"),
    ("deep_16k", "deep_16k_k32", "Deep sleep, 16 kB kept"),
    ("deep_32k", "deep_32k_k32", "Deep sleep, 32 kB kept"),
];

pub const REGULATORS: [(&str, &str); 2] = [("ldo_u4", "Regulator U4 (TLSR8258), ground current"), ("ldo_u6", "Regulator U6 (ESP32-C3), ground current")];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Times {
    pub ms: f64,
    pub awake_ms: f64,
    pub stall_ms: f64,
    pub slept: [[f64; 2]; 5],
    pub rx_on_ms: f64,
    pub tx_mode_ms: f64,
    pub tx_ms: f64,
    pub tx_level: u8,
    pub flash_program_ms: f64,
    pub flash_erase_ms: f64,
}

impl Times {
    pub fn scaled(&self, by: f64) -> Times {
        Times {
            ms: self.ms * by,
            awake_ms: self.awake_ms * by,
            stall_ms: self.stall_ms * by,
            slept: self.slept.map(|s| s.map(|ms| ms * by)),
            rx_on_ms: self.rx_on_ms * by,
            tx_mode_ms: self.tx_mode_ms * by,
            tx_ms: self.tx_ms * by,
            tx_level: self.tx_level,
            flash_program_ms: self.flash_program_ms * by,
            flash_erase_ms: self.flash_erase_ms * by,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub label: String,
    pub part: Part,
    pub state: Option<String>,
    pub ms: f64,
    pub low_ma: Option<f64>,
    pub high_ma: Option<f64>,
    pub floor_ma: Option<f64>,
    pub note: String,
}

impl Row {
    pub fn known(&self) -> bool {
        self.low_ma.is_some() && self.high_ma.is_some()
    }

    pub fn low_ma_ms(&self) -> f64 {
        self.low_ma.map_or(0.0, |i| i * self.ms)
    }

    pub fn high_ma_ms(&self) -> f64 {
        self.high_ma.map_or(0.0, |i| i * self.ms)
    }

    pub fn floor_ma_ms(&self) -> f64 {
        self.low_ma.or(self.floor_ma).map_or(0.0, |i| i * self.ms)
    }
}

fn find<'a>(entries: &'a [Entry], part: Part, state: &str, level: Option<u8>) -> Option<&'a Entry> {
    entries.iter().find(|e| e.part == part && e.state == state && (level.is_none() || e.level == level))
}

fn row(entries: &[Entry], part: Part, id: &str, label: &str, state: &str, level: Option<u8>, ms: f64) -> Row {
    let e = find(entries, part, state, level);
    let note = match (e, level) {
        (None, Some(l)) => format!("no entry for TX level 0x{l:02x} in currents.toml"),
        (None, None) => format!("no entry {state} in currents.toml"),
        (Some(e), _) if !e.known() => e.condition.clone(),
        (Some(_), _) => String::new(),
    };
    Row {
        id: id.into(),
        label: label.into(),
        part,
        state: e.map(|e| e.state.clone()),
        ms: ms.max(0.0),
        low_ma: e.and_then(Entry::low),
        high_ma: e.and_then(Entry::high),
        floor_ma: None,
        note,
    }
}

pub fn chip_rows(t: &Times, entries: &[Entry]) -> Vec<Row> {
    let at = |v: f64| v.max(0.0);
    let (rx, tx, awake, stall) = (at(t.rx_on_ms), at(t.tx_mode_ms), at(t.awake_ms), at(t.stall_ms));
    let radio = rx + tx;
    let cpu_in_radio = radio.min(awake);
    let stall_in_radio = (radio - cpu_in_radio).min(stall);
    let mcu = find(entries, Part::Chip, "mcu", None);
    let mut rows = vec![
        row(entries, Part::Chip, "rx", "Receiving", "rx", None, rx),
        row(entries, Part::Chip, "tx", &format!("Transmitting, level 0x{:02x}", t.tx_level), "tx", Some(t.tx_level), tx),
        row(entries, Part::Chip, "mcu", "CPU running, radio idle", "mcu", None, awake - cpu_in_radio),
        Row {
            id: "mcu_radio".into(),
            label: "CPU running beside the radio".into(),
            part: Part::Chip,
            state: mcu.map(|e| e.state.clone()),
            ms: cpu_in_radio,
            low_ma: mcu.map(|_| 0.0),
            high_ma: mcu.and_then(Entry::high),
            floor_ma: None,
            note: "from nothing, if the datasheet's whole-chip RX and TX figures hold the CPU, to the CPU's own figure on top".into(),
        },
        row(entries, Part::Chip, "stall", "CPU stalled", "stall", None, stall - stall_in_radio),
    ];
    for ((pad, k32, label), [pad_ms, k32_ms]) in SLEEPS.iter().zip(t.slept) {
        let floor = find(entries, Part::Chip, pad, None).and_then(Entry::low);
        rows.push(row(entries, Part::Chip, &format!("{pad}_pad"), &format!("{label}, pads alone"), pad, None, pad_ms));
        let mut timer = row(entries, Part::Chip, &format!("{k32}_timer"), &format!("{label}, 32 k clock running"), k32, None, k32_ms);
        if *pad != *k32 {
            timer.floor_ma = floor;
        }
        rows.push(timer);
    }
    rows.push(row(entries, Part::Chip, "flash_program", "Flash programming (on top)", "flash_program", None, t.flash_program_ms));
    rows.push(row(entries, Part::Chip, "flash_erase", "Flash erasing (on top)", "flash_erase", None, t.flash_erase_ms));
    rows
}

pub fn board_rows(t: &Times, entries: &[Entry]) -> Vec<Row> {
    let mut rows: Vec<Row> = REGULATORS.iter().map(|(id, label)| row(entries, Part::Board, id, label, "ldo", None, t.ms)).collect();
    rows.push(row(entries, Part::Board, "board", "The rest of the board", "board", None, t.ms));
    rows
}

#[derive(Clone, Debug, PartialEq)]
pub struct Budget {
    pub ms: f64,
    pub rows: Vec<Row>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Life {
    pub longest_h: Option<f64>,
    pub shortest_h: Option<f64>,
}

impl Budget {
    pub fn of(t: &Times, entries: &[Entry]) -> Budget {
        let mut rows = chip_rows(t, entries);
        rows.extend(board_rows(t, entries));
        Budget { ms: t.ms, rows }
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.id == id)
    }

    fn of_part(&self, part: Option<Part>) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(move |r| part.is_none_or(|p| r.part == p))
    }

    pub fn low_ma_ms(&self, part: Option<Part>) -> f64 {
        self.of_part(part).map(Row::low_ma_ms).sum()
    }

    pub fn high_ma_ms(&self, part: Option<Part>) -> f64 {
        self.of_part(part).map(Row::high_ma_ms).sum()
    }

    pub fn floor_ma_ms(&self, part: Option<Part>) -> f64 {
        self.of_part(part).map(Row::floor_ma_ms).sum()
    }

    pub fn missing(&self, part: Option<Part>) -> Vec<&Row> {
        self.of_part(part).filter(|r| r.ms > 0.0 && !r.known()).collect()
    }

    pub fn mean_ma(&self, part: Option<Part>) -> (f64, f64) {
        match self.ms > 0.0 {
            true => (self.low_ma_ms(part) / self.ms, self.high_ma_ms(part) / self.ms),
            false => (0.0, 0.0),
        }
    }

    pub fn floor_mean_ma(&self, part: Option<Part>) -> f64 {
        match self.ms > 0.0 {
            true => self.floor_ma_ms(part) / self.ms,
            false => 0.0,
        }
    }

    pub fn per_day_mah(&self, part: Option<Part>) -> (f64, f64) {
        let (lo, hi) = self.mean_ma(part);
        (lo * 24.0, hi * 24.0)
    }

    pub fn life(&self, capacity_mah: f64, floor: bool) -> Life {
        let (lo, hi) = self.mean_ma(None);
        let least = if floor { self.floor_mean_ma(None) } else { lo };
        let hours = |ma: f64| (ma > 0.0 && capacity_mah > 0.0).then(|| capacity_mah / ma);
        Life { longest_h: hours(least), shortest_h: self.missing(None).is_empty().then(|| hours(hi)).flatten() }
    }

    pub fn table(&self) -> String {
        let day = if self.ms > 0.0 { MS_PER_DAY / self.ms } else { 0.0 };
        let all_hi = self.high_ma_ms(None);
        let mut o = String::new();
        o.push_str("| state | time per day | share of time | current | charge per day | share of the highest charge |\n");
        o.push_str("|---|---:|---:|---|---:|---:|\n");
        for r in self.rows.iter().filter(|r| r.ms > 0.0) {
            let current = match (r.low_ma, r.high_ma) {
                (Some(lo), Some(hi)) => range(lo, hi, fmt_current),
                _ => match r.floor_ma {
                    Some(f) => format!("**no source** (at least {} [I])", fmt_current(f)),
                    None => "**no source**".into(),
                },
            };
            let charge = match r.known() {
                true => range(r.low_ma_ms() * day / MS_PER_HOUR, r.high_ma_ms() * day / MS_PER_HOUR, fmt_charge),
                false => "**?**".into(),
            };
            let share = match (r.known(), all_hi > 0.0) {
                (true, true) => format!("{:.1} %", 100.0 * r.high_ma_ms() / all_hi),
                _ => "–".into(),
            };
            o.push_str(&format!("| {} | {} | {} | {current} | {charge} | {share} |\n", r.label, fmt_ms(r.ms * day), fmt_share(r.ms / self.ms)));
        }
        o
    }

    pub fn summary(&self) -> String {
        let mut o = String::new();
        for (name, part) in [("the chip", Some(Part::Chip)), ("the board beside it", Some(Part::Board)), ("at the battery", None)] {
            let (lo, hi) = self.mean_ma(part);
            let (dlo, dhi) = self.per_day_mah(part);
            let missing: Vec<&str> = self.missing(part).iter().map(|r| r.id.as_str()).collect();
            let gaps = match missing.is_empty() {
                true => "complete".to_string(),
                false => format!("without {} (no source), whose floor [I] makes it at least {}", missing.join(", "), fmt_current(self.floor_mean_ma(part))),
            };
            o.push_str(&format!("{name}: mean {}, {} per day, {gaps}\n", range(lo, hi, fmt_current), range(dlo, dhi, fmt_charge)));
        }
        o
    }
}

fn range(lo: f64, hi: f64, f: fn(f64) -> String) -> String {
    let (a, b) = (f(lo), f(hi));
    if a == b { a } else { format!("{a} – {b}") }
}

pub fn fmt_ms(ms: f64) -> String {
    if ms >= MS_PER_HOUR {
        format!("{:.2} h", ms / MS_PER_HOUR)
    } else if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else {
        format!("{ms:.2} ms")
    }
}

pub fn fmt_share(f: f64) -> String {
    if f >= 0.01 {
        format!("{:.2} %", 100.0 * f)
    } else {
        format!("{:.4} %", 100.0 * f)
    }
}

pub fn fmt_current(ma: f64) -> String {
    if ma == 0.0 {
        "0".into()
    } else if ma >= 1.0 {
        format!("{ma:.2} mA")
    } else {
        format!("{:.2} µA", ma * 1000.0)
    }
}

pub fn fmt_charge(mah: f64) -> String {
    if mah == 0.0 {
        "0".into()
    } else if mah >= 1.0 {
        format!("{mah:.3} mAh")
    } else if mah >= 0.001 {
        format!("{:.1} µAh", mah * 1000.0)
    } else {
        format!("{:.1} nAh", mah * 1e6)
    }
}
