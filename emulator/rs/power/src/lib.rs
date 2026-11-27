pub mod budget;

pub const CURRENTS: &str = include_str!("../currents.toml");

pub const MS_PER_HOUR: f64 = 3_600_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Chip,
    Board,
}

const PARTS: [(&str, Part); 2] = [("[[chip]]", Part::Chip), ("[[board]]", Part::Board)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    MilliAmp,
    MicroAmp,
    Volt,
}

const UNITS: [(&str, Unit, f64); 3] = [("mA", Unit::MilliAmp, 1.0), ("uA", Unit::MicroAmp, 0.001), ("V", Unit::Volt, 1.0)];

impl Unit {
    pub fn name(self) -> &'static str {
        UNITS.iter().find(|u| u.1 == self).map_or("", |u| u.0)
    }

    pub fn scale(self) -> f64 {
        UNITS.iter().find(|u| u.1 == self).map_or(0.0, |u| u.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub part: Part,
    pub state: String,
    pub level: Option<u8>,
    pub min: Option<f64>,
    pub typ: Option<f64>,
    pub max: Option<f64>,
    pub unit: Unit,
    pub condition: String,
    pub source: Option<String>,
}

impl Entry {
    pub fn values(&self) -> [Option<f64>; 3] {
        [self.min, self.typ, self.max]
    }

    pub fn known(&self) -> bool {
        self.values().iter().any(Option::is_some)
    }

    pub fn low(&self) -> Option<f64> {
        self.values().into_iter().flatten().next().map(|v| v * self.unit.scale())
    }

    pub fn high(&self) -> Option<f64> {
        self.values().into_iter().rev().flatten().next().map(|v| v * self.unit.scale())
    }
}

#[derive(Default)]
struct Draft {
    part: Option<Part>,
    fields: Vec<(String, Value)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Text(String),
    Number(f64),
}

fn text(raw: &str) -> Option<String> {
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next().filter(|e| matches!(e, '"' | '\\'))?),
            '"' => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

fn number(raw: &str) -> Option<f64> {
    match raw.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16).ok().map(f64::from),
        None => raw.parse::<f64>().ok().filter(|v| v.is_finite() && raw.chars().all(|c| c.is_ascii_digit() || c == '.')),
    }
}

fn value(raw: &str) -> Option<Value> {
    text(raw).map(Value::Text).or_else(|| number(raw).map(Value::Number))
}

const KEYS: [&str; 8] = ["state", "level", "min", "typ", "max", "unit", "condition", "source"];

impl Draft {
    fn get(&self, key: &str) -> Option<&Value> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn text(&self, key: &str) -> Result<Option<String>, String> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Text(t)) => Ok(Some(t.clone())),
            Some(Value::Number(_)) => Err(format!("{key}: a number where text belongs")),
        }
    }

    fn number(&self, key: &str) -> Result<Option<f64>, String> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Number(n)) => Ok(Some(*n)),
            Some(Value::Text(_)) => Err(format!("{key}: text where a number belongs")),
        }
    }

    fn entry(&self) -> Result<Entry, String> {
        let state = self.text("state")?.ok_or("no state")?;
        let at = |e: String| format!("{state}: {e}");
        let unit_name = self.text("unit").map_err(at)?.ok_or_else(|| at("no unit".into()))?;
        let unit = UNITS.iter().find(|u| u.0 == unit_name).map(|u| u.1).ok_or_else(|| at(format!("unit {unit_name}: mA, uA or V")))?;
        let level = match self.number("level").map_err(at)? {
            None => None,
            Some(l) => Some(u8::try_from(l as u32).ok().filter(|b| f64::from(*b) == l).ok_or_else(|| at(format!("level {l}: 0..255")))?),
        };
        let entry = Entry {
            part: self.part.ok_or_else(|| at("outside a [[chip]] or [[board]] table".into()))?,
            level,
            min: self.number("min").map_err(at)?,
            typ: self.number("typ").map_err(at)?,
            max: self.number("max").map_err(at)?,
            unit,
            condition: self.text("condition").map_err(at)?.ok_or_else(|| at("no condition".into()))?,
            source: self.text("source").map_err(at)?,
            state: state.clone(),
        };
        let given: Vec<f64> = entry.values().into_iter().flatten().collect();
        if given.windows(2).any(|w| w[0] > w[1]) {
            return Err(at(format!("min, typ and max out of order: {given:?}")));
        }
        match (entry.known(), &entry.source) {
            (true, None) => Err(at("a value without a source".into())),
            (false, Some(_)) => Err(at("a source without a value".into())),
            (true, Some(_)) | (false, None) => Ok(entry),
        }
    }
}

pub fn parse(file: &str) -> Result<Vec<Entry>, String> {
    let mut drafts: Vec<Draft> = vec![Draft::default()];
    for (n, raw) in file.lines().enumerate() {
        let line = raw.trim();
        let at = |e: String| format!("line {}: {e}", n + 1);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((_, part)) = PARTS.iter().find(|(head, _)| *head == line) {
            drafts.push(Draft { part: Some(*part), fields: Vec::new() });
            continue;
        }
        let (key, raw_value) = line.split_once('=').ok_or_else(|| at(format!("not key = value: {line}")))?;
        let key = key.trim();
        if !KEYS.contains(&key) {
            return Err(at(format!("unknown key {key}")));
        }
        let v = value(raw_value.trim()).ok_or_else(|| at(format!("{key}: not a quoted text or a plain number: {}", raw_value.trim())))?;
        let d = drafts.last_mut().ok_or_else(|| at("no table".into()))?;
        if d.get(key).is_some() {
            return Err(at(format!("{key} twice")));
        }
        d.fields.push((key.to_string(), v));
    }
    let loose = drafts.remove(0);
    if !loose.fields.is_empty() {
        return Err("keys before the first [[chip]] or [[board]] table".into());
    }
    let entries = drafts.iter().map(Draft::entry).collect::<Result<Vec<_>, _>>()?;
    for (i, e) in entries.iter().enumerate() {
        if entries[..i].iter().any(|o| (o.part, &o.state, o.level) == (e.part, &e.state, e.level)) {
            return Err(format!("{} twice", e.state));
        }
    }
    Ok(entries)
}

pub fn currents() -> Vec<Entry> {
    parse(CURRENTS).unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Charge {
    pub low_ma_ms: f64,
    pub high_ma_ms: f64,
    pub missing: Vec<String>,
}

impl Charge {
    pub fn low_mah(&self) -> f64 {
        self.low_ma_ms / MS_PER_HOUR
    }

    pub fn high_mah(&self) -> f64 {
        self.high_ma_ms / MS_PER_HOUR
    }

    pub fn mean_ma(&self, over_ms: f64) -> (f64, f64) {
        (self.low_ma_ms / over_ms, self.high_ma_ms / over_ms)
    }

    pub fn complete(&self) -> bool {
        self.missing.is_empty()
    }
}

pub fn charge(times: &[(&Entry, f64)]) -> Charge {
    let mut q = Charge::default();
    for (e, ms) in times.iter().filter(|(_, ms)| *ms > 0.0) {
        match e.low().zip(e.high()) {
            Some((lo, hi)) => {
                q.low_ma_ms += lo * ms;
                q.high_ma_ms += hi * ms;
            }
            None => q.missing.push(e.state.clone()),
        }
    }
    q
}

fn ts_text(t: &str) -> String {
    format!("{t:?}")
}

fn ts_number(v: Option<f64>) -> String {
    v.map_or("null".into(), |v| v.to_string())
}

pub fn currents_ts(entries: &[Entry]) -> String {
    let mut o = String::new();
    o.push_str("// Generated from emulator/rs/power/currents.toml by its test currents_gen_ts_is_current;\n");
    o.push_str("// POWER_WRITE_TS=1 cargo test --manifest-path emulator/rs/Cargo.toml -p power rewrites it.\n\n");
    o.push_str("export type Part = \"chip\" | \"board\";\nexport type Unit = \"mA\" | \"uA\" | \"V\";\n\n");
    o.push_str("export interface Current {\n  readonly part: Part;\n  readonly state: string;\n  readonly level: number | null;\n");
    o.push_str("  readonly min: number | null;\n  readonly typ: number | null;\n  readonly max: number | null;\n");
    o.push_str("  readonly unit: Unit;\n  readonly condition: string;\n  readonly source: string | null;\n}\n\n");
    o.push_str("export const CURRENTS: readonly Current[] = [\n");
    for e in entries {
        let part = match e.part {
            Part::Chip => "chip",
            Part::Board => "board",
        };
        let level = e.level.map_or("null".into(), |l| format!("0x{l:02x}"));
        let source = e.source.as_deref().map_or("null".into(), ts_text);
        o.push_str(&format!(
            "  {{ part: \"{part}\", state: {}, level: {level}, min: {}, typ: {}, max: {}, unit: \"{}\", condition: {}, source: {source} }},\n",
            ts_text(&e.state),
            ts_number(e.min),
            ts_number(e.typ),
            ts_number(e.max),
            e.unit.name(),
            ts_text(&e.condition),
        ));
    }
    o.push_str("];\n");
    o
}

#[cfg(test)]
mod tests;
