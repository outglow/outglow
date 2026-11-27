use std::cmp::Reverse;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{anyhow, Context, Result};

use super::{Out, SECTIONS};

pub const FILE: &str = "statics.tsv";
pub const STACK: &str = "bulb_tc32::zb::LINK";
pub const SENSOR_STACK: &str = "bulb_tc32::sensor::image::STACK";
const HEADER: &str = "static\tsection\tram\n";
const NEXT: usize = 5;
const MARGIN: i64 = 128;
const NO_IMAGE: &str = "`cargo xtask build` builds no image of this profile";

pub struct Limit {
    pub zigbee: &'static str,
    pub image: Option<&'static str>,
    pub symbol: &'static str,
    pub stack: i64,
}

pub const LIMITS: [Limit; 2] = [
    Limit { zigbee: "profile-router-light", image: Some("bulb"), symbol: STACK, stack: 17_272 + MARGIN },
    Limit { zigbee: "profile-sleepy-sensor", image: Some("sensor"), symbol: SENSOR_STACK, stack: 4096 },
];

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Static {
    pub name: String,
    pub section: String,
    pub octets: i64,
}

pub fn list(outs: &[Out]) -> Vec<Static> {
    let ram = |o: &&Out| SECTIONS.iter().any(|(name, cols)| *name == o.name && cols[2]);
    let named = |o: &Out| -> Vec<Static> {
        o.inputs.iter().flat_map(|i| &i.symbols).map(|(name, octets)| Static { name: name.to_string(), section: o.name.to_string(), octets: *octets }).collect()
    };
    let mut all: Vec<Static> = outs.iter().filter(ram).flat_map(named).collect();
    all.sort_by_key(|s| (Reverse(s.octets), s.name.clone()));
    all
}

pub fn tsv(statics: &[Static]) -> String {
    statics.iter().fold(String::from(HEADER), |mut text, s| {
        let _ = writeln!(text, "{}\t{}\t{}", s.name, s.section, s.octets);
        text
    })
}

pub fn from_tsv(text: &str) -> Result<Vec<Static>> {
    text.lines()
        .skip(1)
        .map(|l| {
            let bad = || anyhow!("{FILE}: expected static, section, ram in {l:?}");
            let [name, section, octets] = l.split('\t').collect::<Vec<_>>()[..] else { return Err(bad()) };
            Ok(Static { name: name.into(), section: section.into(), octets: octets.parse().map_err(|_| bad())? })
        })
        .collect()
}

pub fn headline(statics: &[Static]) -> String {
    let shown = |s: &&Static| format!("{} {} B", s.name, s.octets);
    let (stack, rest): (Vec<&Static>, Vec<&Static>) = statics.iter().partition(|s| LIMITS.iter().any(|l| l.symbol == s.name));
    format!(
        "the static of the Zigbee stack {}; the next largest {}",
        stack.iter().map(shown).collect::<Vec<_>>().join(", "),
        rest.iter().take(NEXT).map(shown).collect::<Vec<_>>().join(", ")
    )
}

pub fn write(out: &Path, outs: &[Out]) -> Result<()> {
    let statics = list(outs);
    let path = out.join(FILE);
    std::fs::write(&path, tsv(&statics))?;
    println!("{}: {}", path.display(), headline(&statics));
    Ok(())
}

pub fn read(dir: &Path) -> Result<Vec<Static>> {
    let path = dir.join(FILE);
    let text = std::fs::read_to_string(&path).with_context(|| format!("{}: no list of statics (`cargo xtask build` writes it)", path.display()))?;
    from_tsv(&text)
}

pub fn judge(statics: &[Static], image: &str) -> (Vec<String>, Vec<String>) {
    let (within, over): (Vec<_>, Vec<_>) = LIMITS
        .iter()
        .filter(|l| l.image.is_none_or(|i| i == image))
        .map(|l| match (l.image, statics.iter().find(|s| s.name == l.symbol).map(|s| s.octets)) {
            (None, _) => Ok(format!("{}: {} is not held to its {} B, {NO_IMAGE}", l.zigbee, l.symbol, l.stack)),
            (Some(i), None) => Err(format!("{} ({i}): no {} in {FILE}, so nothing to hold to its {} B", l.zigbee, l.symbol, l.stack)),
            (Some(i), Some(n)) => match n - l.stack {
                ..=0 => Ok(format!("{} ({i}): {} is {n} B of the {} B it may be", l.zigbee, l.symbol, l.stack)),
                more => Err(format!("{} ({i}): {} is {n} B, {more} B more than the {} B of xtask/src/size/statics.rs", l.zigbee, l.symbol, l.stack)),
            },
        })
        .partition(Result::is_ok);
    (within.into_iter().flatten().collect(), over.into_iter().filter_map(Result::err).collect())
}

#[cfg(test)]
mod tests;
