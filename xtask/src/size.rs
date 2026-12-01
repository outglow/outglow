use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use outglow_image::ota;
use serde::{Deserialize, Serialize};

use crate::build::{self, Choice, Ctx};
use crate::sh::{self, Env};

pub const OTHER: &str = "other";
const BUDGET: &str = "xtask/size.tsv";
const BUDGET_HEADER: &str = "# cargo xtask size --budget: the flash, the code copied to RAM and the static RAM of an image (octets) may not\n\
                             # exceed the sum of its lines by more than 64, 16 and 16. A commit that needs more rewrites them with\n\
                             # `cargo xtask size --update` and says why.\n\
                             board\tprofile\tbucket\tflash\tram_code\tram\n";
const COLUMNS: [(&str, i64); 3] = [("flash", 64), ("RAM code", 16), ("RAM", 16)];
const SECTIONS: [(&str, [bool; 3]); 7] = [
    (".vectors", [true, true, false]),
    (".ram_code", [true, true, false]),
    (".text", [true, false, false]),
    (".rodata", [true, false, false]),
    (".data", [true, false, true]),
    (".noinit", [false, false, true]),
    (".bss", [false, false, true]),
];
const ADDRESS: [fn(&Out) -> i64; 3] = [|o| o.lma, |o| o.vma, |o| o.vma];
const SHOWN: i64 = 16;
const NOTE: &str = "A function inlined into another counts for its caller, so a bucket is exact only as the difference between two images.";

#[derive(clap::Args)]
pub struct Args {
    #[doc = " the board (crates/bulb-tc32/boards.tsv); default the dimmable filament bulb"]
    #[arg(long)]
    board: Option<String>,
    #[command(flatten)]
    choice: Choice,
    #[doc = " the directory of a build (its size.json), instead of the one of the board and the options"]
    #[arg(long)]
    dir: Option<PathBuf>,
    #[doc = " the size.json of another build: instead of the table, the buckets that differ from it by 16 octets or more"]
    #[arg(long)]
    against: Option<PathBuf>,
    #[doc = " fail when the image needs more flash or RAM than its lines of xtask/size.tsv allow"]
    #[arg(long, conflicts_with = "update")]
    budget: bool,
    #[doc = " write the image's lines of xtask/size.tsv: the commit declares that the image may be this large"]
    #[arg(long)]
    update: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Sizes {
    pub flash: i64,
    pub ram_code: i64,
    pub ram: i64,
}

impl Sizes {
    pub fn cols(self) -> [i64; 3] {
        [self.flash, self.ram_code, self.ram]
    }

    pub fn of(c: [i64; 3]) -> Sizes {
        Sizes { flash: c[0], ram_code: c[1], ram: c[2] }
    }

    fn with(self, o: Sizes, f: fn(i64, i64) -> i64) -> Sizes {
        let (a, b) = (self.cols(), o.cols());
        Sizes::of(std::array::from_fn(|k| f(a[k], b[k])))
    }
}

pub type Buckets = BTreeMap<String, Sizes>;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Margins {
    pub flash: i64,
    pub stack: i64,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Report {
    pub board: String,
    pub profile: String,
    pub totals: Sizes,
    pub margins: Margins,
    pub buckets: Buckets,
}

#[derive(Debug, PartialEq, Eq)]
pub struct In<'a> {
    pub name: &'a str,
    pub size: i64,
    pub symbols: Vec<(&'a str, i64)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Out<'a> {
    pub name: &'a str,
    pub vma: i64,
    pub lma: i64,
    pub size: i64,
    pub inputs: Vec<In<'a>>,
}

struct Line<'a> {
    vma: i64,
    lma: i64,
    size: i64,
    indent: usize,
    text: &'a str,
}

fn line(l: &str) -> Option<Line<'_>> {
    let mut rest = l;
    let mut hex = || {
        let (word, after) = rest.trim_start().split_once(' ')?;
        rest = after;
        i64::from_str_radix(word, 16).ok()
    };
    let (vma, lma, size) = (hex()?, hex()?, hex()?);
    let (_align, column) = rest.trim_start().split_once(' ')?;
    let text = column.trim_start();
    (!text.is_empty()).then_some(Line { vma, lma, size, indent: column.len() - text.len(), text })
}

fn input_name(text: &str) -> Option<&str> {
    text.rsplit_once(":(")?.1.strip_suffix(')')
}

pub fn parse(map: &str) -> Vec<Out<'_>> {
    let mut outs: Vec<Out> = Vec::new();
    for l in map.lines().filter_map(line) {
        if l.indent < 8 {
            if !l.text.contains(' ') {
                outs.push(Out { name: l.text, vma: l.vma, lma: l.lma, size: l.size, inputs: Vec::new() });
            }
        } else if l.indent < 16 {
            if let (Some(o), Some(name)) = (outs.last_mut(), input_name(l.text)) {
                o.inputs.push(In { name, size: l.size, symbols: Vec::new() });
            }
        } else if let Some(i) = outs.last_mut().and_then(|o| o.inputs.last_mut()) {
            i.symbols.push((l.text, l.size));
        }
    }
    outs
}

fn ident(s: &str) -> Option<(&str, &str)> {
    let s = match s.strip_prefix('s') {
        Some(disambiguator) => disambiguator.split_once('_')?.1,
        None => s,
    };
    let s = s.strip_prefix('u').unwrap_or(s);
    let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let n: usize = s[..digits].parse().ok()?;
    let name = s[digits..].strip_prefix('_').unwrap_or(&s[digits..]);
    Some((name.get(..n)?, name.get(n..)?))
}

pub fn v0_modules(mangled: &str) -> Option<Vec<&str>> {
    let mut s = mangled.strip_prefix("_R")?;
    let mut spaces: Vec<char> = Vec::new();
    loop {
        let mut it = s.chars();
        match it.next()? {
            'N' => spaces.push(it.next()?),
            'M' | 'X' | 'Y' | 'I' => spaces.clear(),
            'C' => break,
            's' => it = it.as_str().split_once('_')?.1.chars(),
            _ => return None,
        }
        s = it.as_str();
    }
    let (krate, mut rest) = ident(&s[1..])?;
    let mut modules = vec![krate];
    for _ in spaces.iter().rev().take_while(|ns| **ns == 't') {
        let (module, after) = ident(rest)?;
        modules.push(module);
        rest = after;
    }
    Some(modules)
}

pub fn shown_modules(symbol: &str) -> Vec<&str> {
    let path = symbol.trim_start_matches('<');
    let end = path.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':')).unwrap_or(path.len());
    let mut segments: Vec<&str> = path[..end].split("::").collect();
    segments.pop();
    segments
}

pub fn bucket(modules: &[&str]) -> String {
    match modules {
        ["zigbee", "stack", ..] => modules.iter().take(3).copied().collect::<Vec<_>>().join("::"),
        ["zigbee_light", ..] => modules.iter().take(2).copied().collect::<Vec<_>>().join("::"),
        [krate, ..] => krate.to_string(),
        [] => OTHER.to_string(),
    }
}

fn mangled(section: &str) -> Option<&str> {
    section.split('.').find(|part| part.starts_with("_R"))
}

fn shares(i: &In) -> Vec<(String, i64)> {
    match mangled(i.name).and_then(v0_modules) {
        Some(modules) => vec![(bucket(&modules), i.size)],
        None => i.symbols.iter().map(|(name, size)| (bucket(&shown_modules(name)), *size)).collect(),
    }
}

pub fn account(outs: &[Out]) -> Buckets {
    let known: Vec<(&Out, [bool; 3])> = outs.iter().filter_map(|o| SECTIONS.iter().find(|(name, _)| *name == o.name).map(|(_, cols)| (o, *cols))).collect();
    let inside = known.iter().flat_map(|(o, cols)| {
        let named: Vec<(String, i64)> = o.inputs.iter().flat_map(shares).collect();
        let rest = o.size - named.iter().map(|n| n.1).sum::<i64>();
        named.into_iter().chain([(OTHER.to_string(), rest)]).map(|(name, octets)| (name, Sizes::of(cols.map(|on| octets * i64::from(on)))))
    });
    let gaps = ADDRESS.iter().enumerate().map(|(k, address)| {
        let column: Vec<&Out> = known.iter().filter(|(_, cols)| cols[k]).map(|(o, _)| *o).collect();
        let gap: i64 = column.windows(2).map(|w| address(w[1]) - address(w[0]) - w[0].size).sum();
        (OTHER.to_string(), Sizes::of(std::array::from_fn(|i| gap * i64::from(i == k))))
    });
    inside.chain(gaps).fold(Buckets::new(), |mut buckets, (name, sizes)| {
        let b = buckets.entry(name).or_default();
        *b = b.with(sizes, |x, y| x + y);
        buckets
    })
}

pub fn total(b: &Buckets) -> Sizes {
    b.values().fold(Sizes::default(), |sum, s| sum.with(*s, |x, y| x + y))
}

pub fn symbol(table: &str, name: &str) -> Option<i64> {
    table.lines().find_map(|l| {
        let mut words = l.split_whitespace();
        let value = words.next()?;
        (words.last()? == name).then(|| i64::from_str_radix(value, 16).ok()).flatten()
    })
}

pub fn measure(map: &str, symbols: &str, board: &str, profile: &str) -> Result<Report> {
    let buckets = account(&parse(map));
    let totals = total(&buckets);
    let at = |name: &str| symbol(symbols, name).ok_or_else(|| anyhow!("no symbol {name} in the image"));
    let (bin, data, bss, stack) = (at("_bin_size_")?, at("_start_data_")?, at("_end_bss_")?, at("_stack_end_")?);
    if (totals.flash, totals.ram) != (bin, bss - data) {
        bail!(
            "the sections of the linker map add up to {} B of flash and {} B of RAM, the image has {bin} B and {} B: a section that xtask/src/size.rs does not know?",
            totals.flash,
            totals.ram,
            bss - data
        );
    }
    let margins = Margins { flash: ota::IMAGE_LIMIT as i64 - bin, stack: stack - bss };
    Ok(Report { board: board.into(), profile: profile.into(), totals, margins, buckets })
}

fn rows(b: &Buckets) -> Vec<(&String, &Sizes)> {
    let mut rows: Vec<_> = b.iter().collect();
    rows.sort_by_key(|(_, s)| Reverse(s.flash));
    rows
}

pub fn tsv(r: &Report) -> String {
    rows(&r.buckets).iter().fold(String::from("bucket\tflash\tram_code\tram\n"), |mut s, (name, b)| {
        let _ = writeln!(s, "{name}\t{}\t{}\t{}", b.flash, b.ram_code, b.ram);
        s
    })
}

fn table(title: &str, b: &Buckets, sum: Sizes, cell: fn(i64) -> String) -> String {
    let row = |name: &str, s: Sizes| format!("| {name} | {} |\n", s.cols().map(cell).join(" | "));
    let head = format!("### {title}\n\n| bucket | flash | RAM code | RAM |\n|---|---:|---:|---:|\n");
    rows(b).iter().fold(head, |text, (name, s)| text + &row(name, **s)) + &row("**total**", sum)
}

pub fn render(r: &Report) -> String {
    format!(
        "{}\n{} B of flash left for an OTA image ({} B at most), {} B of RAM for the main stack. {NOTE}\n\n",
        table(&format!("Size of {} ({}), octets", r.board, r.profile), &r.buckets, r.totals, |n| n.to_string()),
        r.margins.flash,
        ota::IMAGE_LIMIT,
        r.margins.stack
    )
}

pub fn delta(now: &Buckets, was: &Buckets) -> Buckets {
    let of = |b: &Buckets, name: &String| b.get(name).copied().unwrap_or_default();
    now.keys().chain(was.keys()).map(|name| (name.clone(), of(now, name).with(of(was, name), |x, y| x - y))).collect()
}

pub fn render_delta(r: &Report, was: &Report) -> String {
    let all = delta(&r.buckets, &was.buckets);
    let sum = total(&all);
    let shown: Buckets = all.into_iter().filter(|(_, d)| d.cols().iter().any(|c| c.abs() >= SHOWN)).collect();
    let title = format!("{} ({}) against {} ({}), octets", r.board, r.profile, was.board, was.profile);
    table(&title, &shown, sum, |n| format!("{n:+}")) + &format!("\nBuckets that differ by less than {SHOWN} octets are not listed. {NOTE}\n\n")
}

pub type Budget = BTreeMap<(String, String), Buckets>;

pub fn parse_budget(s: &str) -> Result<Budget> {
    let mut budget = Budget::new();
    for (i, l) in s.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#') && !l.starts_with("board\t")) {
        let bad = || anyhow!("{BUDGET} line {}: expected board, profile, bucket, flash, ram_code, ram", i + 1);
        let [board, profile, name, flash, ram_code, ram] = l.split('\t').collect::<Vec<_>>()[..] else { return Err(bad()) };
        let octets = |n: &str| n.parse::<i64>().map_err(|_| bad());
        let sizes = Sizes { flash: octets(flash)?, ram_code: octets(ram_code)?, ram: octets(ram)? };
        budget.entry((board.to_string(), profile.to_string())).or_default().insert(name.to_string(), sizes);
    }
    Ok(budget)
}

pub fn format_budget(b: &Budget) -> String {
    b.iter().flat_map(|((board, profile), buckets)| rows(buckets).into_iter().map(move |(name, s)| (board, profile, name, s))).fold(
        String::from(BUDGET_HEADER),
        |mut text, (board, profile, name, s)| {
            let _ = writeln!(text, "{board}\t{profile}\t{name}\t{}\t{}\t{}", s.flash, s.ram_code, s.ram);
            text
        },
    )
}

pub fn over(now: &Buckets, allowed: &Buckets) -> Vec<String> {
    let grown = delta(now, allowed);
    let (is, may) = (total(now).cols(), total(allowed).cols());
    COLUMNS
        .iter()
        .enumerate()
        .filter(|(k, (_, tolerance))| is[*k] - may[*k] > *tolerance)
        .flat_map(|(k, (label, tolerance))| {
            let most = grown.iter().map(|(name, d)| (d.cols()[k], name)).max();
            most.map(|(by, name)| {
                format!("{label}: {} B, {} B more than the {} B of {BUDGET} (tolerance {tolerance} B); {name} grew most, by {by} B", is[k], is[k] - may[k], may[k])
            })
        })
        .collect()
}

pub fn write(c: &mut Ctx, llvm: &Path, board: &str, profile: &str, out: &Path) -> Result<()> {
    let symbols = sh::output(c.sh, Command::new(llvm.join("llvm-objdump")).arg("-t").arg(out.join("bulb-tc32.elf")))?;
    let map = std::fs::read_to_string(out.join("bulb-tc32.map"))?;
    let r = measure(&map, &symbols, board, profile)?;
    std::fs::write(out.join("size.tsv"), tsv(&r))?;
    std::fs::write(out.join("size.json"), serde_json::to_string_pretty(&r)? + "\n")?;
    println!(
        "{}: flash {} B ({} B left), code in RAM {} B, static RAM {} B ({} B left for the main stack)",
        out.join("size.tsv").display(),
        r.totals.flash,
        r.margins.flash,
        r.totals.ram_code,
        r.totals.ram,
        r.margins.stack
    );
    statics::write(out, &parse(&map))
}

fn read(json: &Path) -> Result<Report> {
    let text = std::fs::read_to_string(json).with_context(|| format!("{}: no size report (`cargo xtask build` writes it)", json.display()))?;
    serde_json::from_str(&text).with_context(|| json.display().to_string())
}

fn show(env: Env, text: &str) -> Result<()> {
    print!("{text}");
    match env("GITHUB_STEP_SUMMARY") {
        Some(summary) => {
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(summary)?;
            Ok(f.write_all(text.as_bytes())?)
        }
        None => Ok(()),
    }
}

pub fn run(a: Args) -> Result<()> {
    build::with_real(|c| run_in(c, &a))
}

pub fn run_in(c: &mut Ctx, a: &Args) -> Result<()> {
    let board = a.board.as_deref().unwrap_or(build::DEFAULT_BOARD);
    let dir = match &a.dir {
        Some(d) => d.clone(),
        None => c.root.join("target").join(format!("{}{}", build::dir_name(board), a.choice.variant()?.suffix())),
    };
    let r = read(&dir.join("size.json"))?;
    let text = match &a.against {
        Some(other) => render_delta(&r, &read(other)?),
        None => render(&r),
    };
    show(c.env, &text)?;
    let path = c.root.join(BUDGET);
    let key = (r.board.clone(), r.profile.clone());
    match (a.budget, a.update) {
        (false, false) => Ok(()),
        (_, true) => {
            let other_rustc = build::other_rustc(c)?;
            if !other_rustc.is_empty() {
                bail!("{BUDGET} is written only with the pinned rustc (in `nix develop`); this one: {}", other_rustc.join(", "));
            }
            let mut budget = std::fs::read_to_string(&path).map_or_else(|_| Ok(Budget::new()), |s| parse_budget(&s))?;
            budget.insert(key, r.buckets);
            std::fs::write(&path, format_budget(&budget))?;
            println!("written to {}", path.display());
            Ok(())
        }
        (true, false) => {
            let budget = parse_budget(&std::fs::read_to_string(&path).with_context(|| path.display().to_string())?)?;
            let allowed = budget.get(&key).ok_or_else(|| anyhow!("no lines for {} {} in {BUDGET} (`cargo xtask size --update` writes them)", key.0, key.1))?;
            let (held, over_limit) = statics::judge(&statics::read(&dir)?, &r.profile);
            held.iter().for_each(|h| println!("{h}"));
            let more = [over(&r.buckets, allowed), over_limit].concat();
            match more.is_empty() {
                true => {
                    println!("{} {}: within the budget of {BUDGET}", key.0, key.1);
                    Ok(())
                }
                false => verdict(&more, &build::other_rustc(c)?),
            }
        }
    }
}

pub fn verdict(more: &[String], other_rustc: &[String]) -> Result<()> {
    more.iter().for_each(|m| eprintln!("{m}"));
    match other_rustc.is_empty() {
        false => {
            eprintln!("WARNING: not the pinned rustc ({}), so the image is not held to {BUDGET}", other_rustc.join(", "));
            Ok(())
        }
        true => bail!("the image is over its budget. Make it smaller, or declare the growth with `cargo xtask size --update` and say why in the commit"),
    }
}

mod statics;

#[cfg(test)]
mod tests;
