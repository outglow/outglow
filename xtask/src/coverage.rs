use anyhow::{bail, Context, Result};
use serde::de::IgnoredAny;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::build::Ctx;
use crate::sh::{self, Env};

#[derive(clap::Args)]
#[command(about = "Line and region coverage of the host tests, bulb-tc32's on the simulated chip among them (cargo llvm-cov, in `nix develop .#coverage`)")]
pub struct Args {
    #[arg(long, help = "Also the unit tests of the emulator's workspace (emulator/rs: tc32emu, ble, zbnode, power, the scenarios' library)")]
    emulator: bool,
    #[arg(long, help = "Do not run the tests: report from the profiles of the previous run")]
    no_run: bool,
    #[arg(long, help = "Fail when a crate's line or region coverage is below its baseline in xtask/coverage.tsv")]
    check: bool,
    #[arg(long, help = "Write this run's coverage to xtask/coverage.tsv as the new baseline")]
    update: bool,
    #[arg(long, default_value_t = 15, help = "How many of the worst-covered files to list")]
    worst: usize,
    #[arg(long, value_name = "WORKSPACE:RUN", conflicts_with_all = ["parts", "no_run", "update", "check"], help = "Run only this run of one workspace (as `cargo xtask coverage --list-parts` names them) and export its coverage to target/coverage/parts/, for --parts to report with the others; CI runs them in parallel")]
    part: Option<String>,
    #[arg(long, value_name = "DIR", conflicts_with = "no_run", help = "Report from the exports of --part found in DIR instead of running the tests")]
    parts: Option<PathBuf>,
    #[arg(long, exclusive = true, help = "List the runs --part takes, one per line")]
    list_parts: bool,
}

const TOLERANCE: f64 = 0.05;

const TEST_ONLY: &str = "crates/zigbee/src/stack/link_eval(\\.rs$|/)|crates/memcap/|crates/zigbee-sim/|crates/bulb-tc32/src/sim\\.rs$|/src/(.+/)?([a-z_]+_)?tests(\\.rs$|/)";

const GLUE: &str = "crates/outglow/src/(flash/bt|diag/mqtt)\\.rs$";

struct Workspace {
    name: &'static str,
    manifest: &'static str,
    keeps: fn(&str) -> bool,
    runs: &'static [&'static [&'static str]],
    also: &'static [&'static str],
}

const HOST: Workspace = Workspace {
    name: "host",
    manifest: "Cargo.toml",
    keeps: |n| !n.starts_with("emulator/") && !matches!(n, "bulb-tc32" | "zigbee-examples" | "zigbee" | "zigbee-light"),
    runs: &[
        &["--workspace", "--exclude", "zigbee", "--exclude", "zigbee-light", "--exclude", "zigbee-bulb", "--exclude", "zigbee-examples", "--exclude", "zigbee-sense", "--exclude", "bulb-sim"],
        &["-p", "zigbee-sense"],
        &["-p", "bulb-sim"],
    ],
    also: &["zigbee", "zigbee-examples"],
};

const STACK: Workspace = Workspace {
    name: "zigbee",
    manifest: "Cargo.toml",
    keeps: |n| matches!(n, "zigbee" | "zigbee-light"),
    runs: &[
        &["-p", "zigbee", "--all-features"],
        &["-p", "zigbee-light", "--all-features"],
        &["-p", "zigbee-bulb", "--all-features"],
        &["-p", "zigbee", "-p", "zigbee-light", "--no-default-features"],
        &["-p", "zigbee", "-p", "zigbee-light", "--no-default-features", "--features", "profile-end-device"],
    ],
    also: &[],
};

const EXAMPLES: Workspace =
    Workspace { name: "zigbee-examples", manifest: "Cargo.toml", keeps: |n| n == "zigbee-examples", runs: &[&["-p", "zigbee-examples", "--all-features"]], also: &[] };

const TC32: Workspace = Workspace { name: "bulb-tc32", manifest: "crates/bulb-tc32/Cargo.toml", keeps: |n| n == "bulb-tc32", runs: &[&[]], also: &[] };

const EMULATOR: Workspace = Workspace {
    name: "emulator",
    manifest: "emulator/rs/Cargo.toml",
    keeps: |n| n.starts_with("emulator/"),
    runs: &[&["-p", "tc32emu", "-p", "ble", "-p", "zbnode", "-p", "power"], &["-p", "scenarios", "--lib"]],
    also: &[],
};

#[derive(Deserialize, Clone)]
struct Export {
    data: Vec<Data>,
}

#[derive(Deserialize, Clone)]
struct Data {
    files: Vec<File>,
    functions: Vec<Function>,
}

#[derive(Deserialize, Clone)]
struct File {
    filename: String,
    summary: Summary,
}

#[derive(Deserialize, Clone)]
struct Function {
    filenames: Vec<String>,
    regions: Vec<Region>,
}

#[derive(Deserialize, Clone)]
struct Region(u64, u64, u64, u64, u64, usize, IgnoredAny, u64);

const CODE_REGION: u64 = 0;

type Span<'a> = (Option<&'a String>, u64, u64, u64, u64);

type Spans<'a> = BTreeMap<Option<&'a String>, BTreeMap<Span<'a>, bool>>;

type Lines<'a> = BTreeMap<(Option<&'a String>, u64, u64), BTreeMap<u64, bool>>;

#[derive(Deserialize, Clone, Copy, Default)]
struct Summary {
    lines: Count,
    regions: Count,
    functions: Count,
}

#[derive(Deserialize, Clone, Copy, Default)]
struct Count {
    count: u64,
    covered: u64,
}

impl Count {
    fn add(&mut self, o: Count) {
        self.count += o.count;
        self.covered += o.covered;
    }

    fn percent(self) -> f64 {
        if self.count == 0 {
            100.0
        } else {
            100.0 * self.covered as f64 / self.count as f64
        }
    }

    fn missed(self) -> u64 {
        self.count - self.covered
    }
}

impl Summary {
    fn add(&mut self, o: Summary) {
        self.lines.add(o.lines);
        self.regions.add(o.regions);
        self.functions.add(o.functions);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floor {
    pub lines: f64,
    pub regions: f64,
}

pub fn run(a: Args) -> Result<()> {
    crate::build::with_real(|c| run_in(c, &a))
}

const SPACES: [&Workspace; 5] = [&HOST, &STACK, &EXAMPLES, &TC32, &EMULATOR];

pub fn part_names() -> Vec<String> {
    SPACES.iter().flat_map(|ws| (0..ws.runs.len()).map(move |i| format!("{}:{i}", ws.name))).collect()
}

fn read_export(json: &Path) -> Result<Export> {
    serde_json::from_slice(&std::fs::read(json)?).with_context(|| format!("reading {}", json.display()))
}

fn run_part(c: &mut Ctx, name: &str) -> Result<()> {
    let found = name.split_once(':').and_then(|(w, i)| {
        let ws = SPACES.into_iter().find(|s| s.name == w)?;
        let i = i.parse::<usize>().ok().filter(|&i| i < ws.runs.len())?;
        Some((ws, i))
    });
    let (ws, i) = found.with_context(|| format!("no run {name}: one of {}", part_names().join(", ")))?;
    let root = c.root.clone();
    let out = target_dir(c.env, &root).join("coverage");
    let file = format!("{}.{i}", ws.name);
    let manifest = root.join(ws.manifest);
    let builds = target_dir(c.env, &root).join("llvm-cov-target").join(&file);
    llvm_cov(c, &manifest, &builds, &["clean", "--workspace"])?;
    let mut args = vec!["--no-report"];
    args.extend_from_slice(ws.runs[i]);
    llvm_cov(c, &manifest, &builds, &args)?;
    let parts = out.join("parts");
    std::fs::create_dir_all(&parts)?;
    let json = parts.join(format!("{file}.json"));
    let skip = format!("{TEST_ONLY}|{GLUE}");
    let ignore = ["--ignore-filename-regex", skip.as_str()];
    llvm_cov(c, &manifest, &builds, &[&["report", "--json", "--output-path", path_str(&json)?][..], &ignore].concat())?;
    llvm_cov(c, &manifest, &builds, &[&["report", "--html", "--output-dir", path_str(&out.join(&file))?][..], &ignore].concat())?;
    println!("{}", json.display());
    Ok(())
}

fn from_parts(dir: &Path) -> Result<Vec<(&'static Workspace, Vec<Export>)>> {
    let mut found = Vec::new();
    for ws in SPACES {
        let mut exports = Vec::new();
        for i in 0..ws.runs.len() {
            let json = dir.join(format!("{}.{i}.json", ws.name));
            if json.exists() {
                exports.push(read_export(&json)?);
            }
        }
        match exports.len() {
            0 => {}
            n if n == ws.runs.len() => found.push((ws, exports)),
            n => bail!("{} of the {} runs of {} in {}", n, ws.runs.len(), ws.name, dir.display()),
        }
    }
    if found.is_empty() {
        bail!("no export of `cargo xtask coverage --part` in {}", dir.display());
    }
    Ok(found)
}

fn together(exports: Vec<Export>) -> Data {
    let mut all = Data { files: vec![], functions: vec![] };
    for d in exports.into_iter().flat_map(|e| e.data) {
        for f in d.files {
            match all.files.iter_mut().find(|g| g.filename == f.filename) {
                Some(g) => g.summary.functions.covered = g.summary.functions.covered.max(f.summary.functions.covered),
                None => all.files.push(f),
            }
        }
        all.functions.extend(d.functions);
    }
    all
}

pub fn run_in(c: &mut Ctx, a: &Args) -> Result<()> {
    if a.list_parts {
        println!("{}", part_names().join("\n"));
        return Ok(());
    }
    if let Some(name) = &a.part {
        return run_part(c, name);
    }
    let root = c.root.clone();
    let out = target_dir(c.env, &root).join("coverage");
    let mut spaces: Vec<(&Workspace, Vec<Export>)> = Vec::new();
    let mut html = Vec::new();
    if let Some(dir) = &a.parts {
        spaces = from_parts(dir)?;
    } else {
        for ws in SPACES.into_iter().filter(|ws| a.emulator || ws.name != EMULATOR.name) {
            let dir = out.join(ws.name);
            std::fs::create_dir_all(&dir)?;
            let manifest = root.join(ws.manifest);
            let builds = target_dir(c.env, &root).join("llvm-cov-target").join(ws.name);
            if !a.no_run {
                llvm_cov(c, &manifest, &builds, &["clean", "--workspace"])?;
                for r in ws.runs {
                    let mut args = vec!["--no-report"];
                    args.extend_from_slice(r);
                    llvm_cov(c, &manifest, &builds, &args)?;
                }
            }
            let json = dir.join("summary.json");
            let skip = format!("{TEST_ONLY}|{GLUE}");
            let ignore = ["--ignore-filename-regex", skip.as_str()];
            llvm_cov(c, &manifest, &builds, &[&["report", "--json", "--output-path", path_str(&json)?][..], &ignore].concat())?;
            llvm_cov(c, &manifest, &builds, &[&["report", "--html", "--output-dir", path_str(&dir)?][..], &ignore].concat())?;
            html.push(dir.join("html").join("index.html"));
            spaces.push((ws, vec![read_export(&json)?]));
        }
    }
    let mut crates: BTreeMap<String, Summary> = BTreeMap::new();
    let mut files: Vec<(String, Summary)> = Vec::new();
    for (ws, exports) in &spaces {
        let others = spaces.iter().filter(|(o, _)| ws.also.contains(&o.name)).flat_map(|(_, e)| e.iter().cloned());
        let data = together(exports.iter().cloned().chain(others).collect());
        for (filename, summary) in merged(&data) {
            let rel = Path::new(filename).strip_prefix(&root).unwrap_or(Path::new(filename)).to_string_lossy().replace('\\', "/");
            let Some(name) = crate_of(&rel).filter(|n| (ws.keeps)(n)) else {
                continue;
            };
            crates.entry(name).or_default().add(summary);
            files.push((rel, summary));
        }
    }

    let baseline_path = root.join("xtask").join("coverage.tsv");
    let baseline = match std::fs::read_to_string(&baseline_path) {
        Ok(s) => parse_baseline(&s)?,
        Err(_) => BTreeMap::new(),
    };
    let report = render(&crates, &files, &baseline, a.worst);
    print!("{report}");
    if let Some(summary) = (c.env)("GITHUB_STEP_SUMMARY") {
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(summary)?;
        f.write_all(report.as_bytes())?;
    }
    for h in &html {
        println!("HTML: {}", h.display());
    }

    if a.update {
        let mut merged = baseline.clone();
        for (name, s) in &crates {
            merged.insert(name.clone(), Floor { lines: floor2(s.lines.percent()), regions: floor2(s.regions.percent()) });
        }
        std::fs::write(&baseline_path, format_baseline(&merged))?;
        println!("baseline written to {}", baseline_path.display());
    }
    if a.check {
        let drops = drops(&crates, &baseline);
        if !drops.is_empty() {
            for d in &drops {
                eprintln!("{d}");
            }
            bail!("coverage fell below xtask/coverage.tsv (add tests; or, if the drop is intended, `cargo xtask coverage --update`)");
        }
        println!("no crate below its baseline in xtask/coverage.tsv");
    }
    Ok(())
}

pub fn target_dir(env: Env, root: &Path) -> PathBuf {
    env("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| root.join("target"))
}

fn path_str(p: &Path) -> Result<&str> {
    p.to_str().with_context(|| format!("not UTF-8: {}", p.display()))
}

fn llvm_cov(c: &mut Ctx, manifest: &Path, builds: &Path, args: &[&str]) -> Result<()> {
    let cargo = sh::var(c.env, "CARGO").unwrap_or_else(|| "cargo".into());
    let (sub, rest) = match args.first() {
        Some(&s) if s == "clean" || s == "report" => (Some(s), &args[1..]),
        _ => (None, args),
    };
    let mut cmd = Command::new(cargo);
    cmd.arg("llvm-cov");
    match sub {
        Some(s) => cmd.arg(s),
        None => cmd.arg("nextest").env("CARGO_INCREMENTAL", "1"),
    };
    cmd.env("CARGO_LLVM_COV_TARGET_DIR", builds).arg("--manifest-path").arg(manifest).args(rest);
    let status = c.sh.status(&mut cmd).context("starting cargo llvm-cov (in `nix develop .#coverage`)")?;
    if !status.success() {
        let shown = if sub.is_some() { args.join(" ") } else { format!("nextest {}", args.join(" ")) };
        bail!("cargo llvm-cov {shown} failed ({status}); it runs in `nix develop .#coverage`");
    }
    Ok(())
}

fn merged(data: &Data) -> Vec<(&str, Summary)> {
    let mut spans: Spans = BTreeMap::new();
    let mut lines: Lines = BTreeMap::new();
    for f in &data.functions {
        let main = f.filenames.first();
        let code = || f.regions.iter().filter(|r| r.7 == CODE_REGION);
        let file = spans.entry(main).or_default();
        for r in code() {
            *file.entry((f.filenames.get(r.5), r.0, r.1, r.2, r.3)).or_default() |= r.4 > 0;
        }
        let own = || code().filter(|r| r.5 == 0);
        let Some(first) = own().next() else { continue };
        let group = lines.entry((main, first.0, first.1)).or_default();
        for r in own() {
            for line in r.0..=r.2 {
                *group.entry(line).or_default() |= r.4 > 0;
            }
        }
    }
    data.files
        .iter()
        .map(|f| {
            let name = Some(&f.filename);
            let regions = spans.get(&name).map(|m| covered(m.values())).unwrap_or_default();
            let mut lines_of = Count::default();
            for (_, group) in lines.range((name, 0, 0)..=(name, u64::MAX, u64::MAX)) {
                lines_of.add(covered(group.values()));
            }
            (f.filename.as_str(), Summary { lines: lines_of, regions, functions: f.summary.functions })
        })
        .collect()
}

fn covered<'a>(v: impl ExactSizeIterator<Item = &'a bool>) -> Count {
    let count = v.len() as u64;
    Count { count, covered: v.filter(|&&c| c).count() as u64 }
}

pub fn crate_of(rel: &str) -> Option<String> {
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        ["crates", name, "src", ..] => Some((*name).to_string()),
        ["xtask", "src", ..] => Some("xtask".into()),
        ["emulator", "rs", name, "src", ..] => Some(format!("emulator/{name}")),
        _ => None,
    }
}

fn floor2(x: f64) -> f64 {
    (x * 100.0).floor() / 100.0
}

pub fn parse_baseline(s: &str) -> Result<BTreeMap<String, Floor>> {
    let mut out = BTreeMap::new();
    for (i, line) in s.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("crate\t") {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        let [name, lines, regions] = cols.as_slice() else {
            bail!("xtask/coverage.tsv line {}: expected crate, lines, regions", i + 1);
        };
        out.insert(name.to_string(), Floor { lines: lines.parse()?, regions: regions.parse()? });
    }
    Ok(out)
}

pub fn format_baseline(b: &BTreeMap<String, Floor>) -> String {
    let mut s = String::from("# cargo xtask coverage --check: no crate's line or region coverage (percent) may fall below these.\n# Checked in CI (Linux); raise them with `cargo xtask coverage --update` when tests are added.\ncrate\tlines\tregions\n");
    for (name, f) in b {
        let _ = writeln!(s, "{name}\t{:.2}\t{:.2}", f.lines, f.regions);
    }
    s
}

fn drops(crates: &BTreeMap<String, Summary>, baseline: &BTreeMap<String, Floor>) -> Vec<String> {
    let mut out = Vec::new();
    for (name, floor) in baseline {
        let Some(s) = crates.get(name) else { continue };
        let (l, r) = (s.lines.percent(), s.regions.percent());
        if l + TOLERANCE < floor.lines {
            out.push(format!("{name}: lines {l:.2} % < baseline {:.2} %", floor.lines));
        }
        if r + TOLERANCE < floor.regions {
            out.push(format!("{name}: regions {r:.2} % < baseline {:.2} %", floor.regions));
        }
    }
    out
}

fn delta(now: f64, base: Option<f64>) -> String {
    match base {
        None => "new".into(),
        Some(b) if (now - b).abs() < TOLERANCE => "=".into(),
        Some(b) => format!("{:+.2}", now - b),
    }
}

fn is_emulator(name: &str) -> bool {
    name.starts_with("emulator/")
}

fn table(s: &mut String, title: &str, crates: &BTreeMap<String, Summary>, baseline: &BTreeMap<String, Floor>, emulator: bool) {
    let rows: Vec<(&String, &Summary)> = crates.iter().filter(|(n, _)| is_emulator(n) == emulator).collect();
    if rows.is_empty() {
        return;
    }
    let _ = writeln!(s, "{title}\n");
    s.push_str("| crate | lines | line % | Δ | regions | region % | Δ | functions % |\n|---|--:|--:|--:|--:|--:|--:|--:|\n");
    let mut total = Summary::default();
    for (name, c) in rows {
        total.add(*c);
        let b = baseline.get(name);
        let _ = writeln!(
            s,
            "| {name} | {}/{} | {:.2} | {} | {}/{} | {:.2} | {} | {:.2} |",
            c.lines.covered,
            c.lines.count,
            c.lines.percent(),
            delta(c.lines.percent(), b.map(|b| b.lines)),
            c.regions.covered,
            c.regions.count,
            c.regions.percent(),
            delta(c.regions.percent(), b.map(|b| b.regions)),
            c.functions.percent()
        );
    }
    let _ = writeln!(
        s,
        "| **total** | {}/{} | {:.2} | | {}/{} | {:.2} | | {:.2} |\n",
        total.lines.covered,
        total.lines.count,
        total.lines.percent(),
        total.regions.covered,
        total.regions.count,
        total.regions.percent(),
        total.functions.percent()
    );
}

fn render(crates: &BTreeMap<String, Summary>, files: &[(String, Summary)], baseline: &BTreeMap<String, Floor>, worst: usize) -> String {
    let mut s = String::new();
    table(&mut s, "## Coverage of the host tests", crates, baseline, false);
    table(&mut s, "### The emulator's unit tests (its scenarios run whole firmware images, measured apart)", crates, baseline, true);
    s.push_str("Δ: percentage points against the baseline in `xtask/coverage.tsv`.\n\n");
    let mut by_missed: Vec<&(String, Summary)> =
        files.iter().filter(|(n, f)| f.lines.missed() > 0 && !n.starts_with("emulator/")).collect();
    by_missed.sort_by(|a, b| b.1.lines.missed().cmp(&a.1.lines.missed()).then(a.0.cmp(&b.0)));
    if worst > 0 && !by_missed.is_empty() {
        let _ = writeln!(s, "### The {} files with the most uncovered lines\n", worst.min(by_missed.len()));
        s.push_str("| file | uncovered lines | line % | region % |\n|---|--:|--:|--:|\n");
        for (name, f) in by_missed.into_iter().take(worst) {
            let _ = writeln!(s, "| `{name}` | {} | {:.2} | {:.2} |", f.lines.missed(), f.lines.percent(), f.regions.percent());
        }
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(lines: (u64, u64), regions: (u64, u64)) -> Summary {
        Summary {
            lines: Count { count: lines.0, covered: lines.1 },
            regions: Count { count: regions.0, covered: regions.1 },
            functions: Count::default(),
        }
    }

    #[test]
    fn the_host_crates_count_what_the_stack_runs_cover_and_the_stack_only_its_own() {
        assert_eq!(HOST.also, ["zigbee", "zigbee-examples"]);
        assert!(SPACES.iter().filter(|w| w.name != HOST.name).all(|w| w.also.is_empty()));
    }

    #[test]
    fn files_map_to_their_crates() {
        assert_eq!(crate_of("crates/zigbee/src/stack/net.rs").as_deref(), Some("zigbee"));
        assert_eq!(crate_of("xtask/src/main.rs").as_deref(), Some("xtask"));
        assert_eq!(crate_of("emulator/rs/tc32emu/src/cpu.rs").as_deref(), Some("emulator/tc32emu"));
        assert_eq!(crate_of("crates/zigbee-light/tests/sim.rs"), None);
        assert_eq!(crate_of("crates/zigbee-light/src/zcl.rs").as_deref(), Some("zigbee-light"));
        assert!((TC32.keeps)("bulb-tc32") && !(TC32.keeps)("zigbee"));
        assert!(!(HOST.keeps)("bulb-tc32") && (HOST.keeps)("zigbee-bulb") && !(HOST.keeps)("emulator/ble"));
        assert!(!(HOST.keeps)("zigbee") && !(HOST.keeps)("zigbee-light") && !(HOST.keeps)("zigbee-examples"));
        assert!((STACK.keeps)("zigbee") && (STACK.keeps)("zigbee-light") && !(STACK.keeps)("zigbee-bulb"));
        assert!((EXAMPLES.keeps)("zigbee-examples") && !(EXAMPLES.keeps)("zigbee"));
        assert!((EMULATOR.keeps)("emulator/ble") && !(EMULATOR.keeps)("ble"));
        assert_eq!(crate_of("/home/u/.cargo/registry/x/src/lib.rs"), None);
    }

    #[test]
    fn the_baseline_reads_back_what_it_wrote() {
        let mut b = BTreeMap::new();
        b.insert("ble".to_string(), Floor { lines: 91.5, regions: 88.25 });
        b.insert("zigbee".to_string(), Floor { lines: 87.0, regions: 85.13 });
        assert_eq!(parse_baseline(&format_baseline(&b)).unwrap(), b);
        assert!(parse_baseline("crate\tlines\tregions\nble\t1\n").is_err());
    }

    #[test]
    fn only_a_drop_beyond_the_tolerance_fails() {
        let mut base = BTreeMap::new();
        base.insert("ble".to_string(), Floor { lines: 90.0, regions: 80.0 });
        base.insert("gone".to_string(), Floor { lines: 90.0, regions: 80.0 });
        let mut now = BTreeMap::new();
        now.insert("ble".to_string(), summary((10_000, 8_996), (10_000, 8_000)));
        assert!(drops(&now, &base).is_empty());
        now.insert("ble".to_string(), summary((10_000, 8_990), (10_000, 7_990)));
        assert_eq!(drops(&now, &base).len(), 2);
    }

    #[test]
    fn an_updated_baseline_passes_its_own_run() {
        let s = summary((3, 2), (7, 5));
        let mut now = BTreeMap::new();
        now.insert("x".to_string(), s);
        let mut base = BTreeMap::new();
        base.insert("x".to_string(), Floor { lines: floor2(s.lines.percent()), regions: floor2(s.regions.percent()) });
        assert!(drops(&now, &base).is_empty());
        assert!(base["x"].lines <= s.lines.percent());
    }

    #[test]
    fn the_emulator_has_a_table_of_its_own_and_no_worst_files() {
        let mut crates = BTreeMap::new();
        crates.insert("a".to_string(), summary((10, 5), (10, 5)));
        crates.insert("emulator/e".to_string(), summary((100, 0), (100, 0)));
        let files = vec![("emulator/rs/e/src/x.rs".to_string(), summary((100, 0), (100, 0)))];
        let r = render(&crates, &files, &BTreeMap::new(), 5);
        assert!(r.contains("| **total** | 5/10 | 50.00 |"));
        assert!(r.contains("| **total** | 0/100 | 0.00 |"));
        assert!(!r.contains("x.rs"));
        assert!(r.find("| a |").unwrap() < r.find("| emulator/e |").unwrap());
    }

    use crate::sh::fake::{env, Fake, Tmp};

    fn export(root: &Path, files: &[(&str, (u64, u64))]) -> String {
        let files: Vec<(serde_json::Value, serde_json::Value)> = files
            .iter()
            .map(|(f, (n, c))| {
                let name = if f.starts_with('/') { f.to_string() } else { root.join(f).display().to_string() };
                let count = serde_json::json!({"count": n, "covered": c});
                let regions: Vec<_> = (0..*n).map(|i| serde_json::json!([i + 1, 1, i + 1, 2, u64::from(i < *c), 0, 0, 0])).collect();
                (serde_json::json!({"filename": name, "summary": {"lines": count, "regions": count, "functions": count}}), serde_json::json!({"filenames": [name], "regions": regions}))
            })
            .collect();
        let (files, functions): (Vec<_>, Vec<_>) = files.into_iter().unzip();
        serde_json::json!({"data": [{"files": files, "functions": functions}]}).to_string()
    }

    fn flags(extra: &[&str]) -> Args {
        use clap::Parser;
        #[derive(Parser)]
        struct Cli {
            #[command(flatten)]
            a: Args,
        }
        let mut v = vec!["coverage"];
        v.extend_from_slice(extra);
        Cli::try_parse_from(v).unwrap().a
    }

    fn cover(t: &Tmp, vars: &[(&str, &str)], extra: &[&str], fail: &str) -> (Result<()>, Vec<String>) {
        let root = t.0.clone();
        let e = env(vars);
        let mut fake = Fake::new(|c: &Command| {
            let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            if !fail.is_empty() && args.join(" ").contains(fail) {
                return (1, String::new());
            }
            if let Some(i) = args.iter().position(|a| a == "--output-path") {
                let ws = &args[3];
                let files: Vec<(&str, (u64, u64))> = if ws.ends_with("crates/bulb-tc32/Cargo.toml") {
                    vec![("crates/bulb-tc32/src/radio.rs", (10, 5)), ("crates/zigbee/src/x.rs", (10, 0))]
                } else if ws.ends_with("emulator/rs/Cargo.toml") {
                    vec![("emulator/rs/tc32emu/src/cpu.rs", (4, 4))]
                } else {
                    vec![("crates/zigbee/src/a.rs", (100, 90)), ("xtask/src/main.rs", (10, 1)), ("/elsewhere/lib.rs", (5, 5)), ("crates/zigbee/tests/x.rs", (1, 0))]
                };
                std::fs::write(&args[i + 1], export(&root, &files)).unwrap();
            }
            (0, String::new())
        });
        let mut c = Ctx { root: t.0.clone(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let r = run_in(&mut c, &flags(extra));
        let log = fake.log.iter().map(|l| l.replace(&t.0.display().to_string(), "ROOT")).collect();
        (r, log)
    }

    #[test]
    fn a_run_cleans_tests_and_reports_each_workspace() {
        let t = Tmp::new("cov");
        let (r, log) = cover(&t, &[], &[], "");
        r.unwrap();
        let skip = format!("{TEST_ONLY}|{GLUE}");
        let space = |name: &str, manifest: &str, runs: &[&str]| {
            let at = format!("CARGO_LLVM_COV_TARGET_DIR=ROOT/target/llvm-cov-target/{name}");
            let report = format!("{at} cargo llvm-cov report --manifest-path ROOT/{manifest}");
            let mut log = vec![format!("{at} cargo llvm-cov clean --manifest-path ROOT/{manifest} --workspace")];
            log.extend(runs.iter().map(|run| format!("CARGO_INCREMENTAL=1 {at} cargo llvm-cov nextest --manifest-path ROOT/{manifest} --no-report{run}")));
            log.push(format!("{report} --json --output-path ROOT/target/coverage/{name}/summary.json --ignore-filename-regex {skip}"));
            log.push(format!("{report} --html --output-dir ROOT/target/coverage/{name} --ignore-filename-regex {skip}"));
            log
        };
        let stack = [
            " -p zigbee --all-features",
            " -p zigbee-light --all-features",
            " -p zigbee-bulb --all-features",
            " -p zigbee -p zigbee-light --no-default-features",
            " -p zigbee -p zigbee-light --no-default-features --features profile-end-device",
        ];
        let host = [
            " --workspace --exclude zigbee --exclude zigbee-light --exclude zigbee-bulb --exclude zigbee-examples --exclude zigbee-sense --exclude bulb-sim",
            " -p zigbee-sense",
            " -p bulb-sim",
        ];
        let want = [
            space("host", "Cargo.toml", &host),
            space("zigbee", "Cargo.toml", &stack),
            space("zigbee-examples", "Cargo.toml", &[" -p zigbee-examples --all-features"]),
            space("bulb-tc32", "crates/bulb-tc32/Cargo.toml", &[""]),
        ]
        .concat();
        assert_eq!(log, want);
        assert!(!t.path("xtask/coverage.tsv").exists());
    }

    #[test]
    fn the_emulator_and_a_step_summary() {
        let t = Tmp::new("cov-emu");
        let summary = t.path("summary.md");
        let target = t.path("tgt");
        let vars = [("GITHUB_STEP_SUMMARY", summary.to_str().unwrap()), ("CARGO", "/bin/cargo"), ("CARGO_TARGET_DIR", target.to_str().unwrap())];
        let (r, log) = cover(&t, &vars, &["--emulator", "--no-run"], "");
        r.unwrap();
        assert_eq!(log.len(), 10);
        assert!(log.iter().all(|l| l.starts_with("CARGO_LLVM_COV_TARGET_DIR=ROOT/tgt/llvm-cov-target/") && l.contains(" /bin/cargo llvm-cov report ")), "{log:?}");
        assert!(log[8].contains("--output-path ROOT/tgt/coverage/emulator/summary.json"));
        let text = std::fs::read_to_string(&summary).unwrap();
        assert!(text.contains("| zigbee | 90/100 | 90.00 | new |"), "{text}");
        assert!(text.contains("| bulb-tc32 | 5/10 | 50.00 | new |"), "{text}");
        assert!(text.contains("| emulator/tc32emu | 4/4 | 100.00 | new |"), "{text}");
        assert!(text.contains("| xtask | 1/10 | 10.00 | new |"), "{text}");
        let (r, log) = cover(&t, &[("CARGO", "/bin/cargo")], &["--emulator"], "");
        r.unwrap();
        let run = "CARGO_INCREMENTAL=1 CARGO_LLVM_COV_TARGET_DIR=ROOT/target/llvm-cov-target/emulator /bin/cargo llvm-cov nextest --manifest-path ROOT/emulator/rs/Cargo.toml --no-report";
        assert!(log.contains(&format!("{run} -p tc32emu -p ble -p zbnode -p power")), "{log:?}");
        assert!(log.contains(&format!("{run} -p scenarios --lib")), "{log:?}");
        assert!(log.contains(&"CARGO_LLVM_COV_TARGET_DIR=ROOT/target/llvm-cov-target/emulator /bin/cargo llvm-cov clean --manifest-path ROOT/emulator/rs/Cargo.toml --workspace".to_string()), "{log:?}");
    }

    #[test]
    fn each_part_runs_alone_and_the_parts_are_reported_together() {
        let t = Tmp::new("cov-parts");
        t.put("xtask/coverage.tsv", "crate\tlines\tregions\nzigbee\t90.00\t90.00\n");
        let names = part_names();
        assert_eq!(names.len(), 12);
        assert_eq!(names[..4], ["host:0", "host:1", "host:2", "zigbee:0"]);
        for name in &names {
            let (r, log) = cover(&t, &[], &["--part", name], "");
            r.unwrap();
            let file = name.replace(':', ".");
            assert_eq!(log.len(), 4, "{log:?}");
            assert!(log[0].starts_with(&format!("CARGO_LLVM_COV_TARGET_DIR=ROOT/target/llvm-cov-target/{file} ")) && log[0].contains(" clean "), "{log:?}");
            assert!(log[2].contains(&format!("--output-path ROOT/target/coverage/parts/{file}.json")), "{log:?}");
            assert!(log[3].contains(&format!("--output-dir ROOT/target/coverage/{file} ")), "{log:?}");
        }
        let (_, log) = cover(&t, &[], &["--part", "zigbee:3"], "");
        assert!(log[1].ends_with("--no-report -p zigbee -p zigbee-light --no-default-features"), "{log:?}");
        for bad in ["zigbee:9", "nope:0", "zigbee"] {
            let e = cover(&t, &[], &["--part", bad], "").0.unwrap_err().to_string();
            assert_eq!(e, format!("no run {bad}: one of {}", names.join(", ")));
        }
        let parts = t.path("target/coverage/parts");
        let (r, log) = cover(&t, &[], &["--parts", parts.to_str().unwrap(), "--check"], "");
        r.unwrap();
        assert!(log.is_empty(), "{log:?}");
        std::fs::remove_file(parts.join("zigbee.2.json")).unwrap();
        let e = cover(&t, &[], &["--parts", parts.to_str().unwrap()], "").0.unwrap_err().to_string();
        assert_eq!(e, format!("4 of the 5 runs of zigbee in {}", parts.display()));
        let e = cover(&t, &[], &["--parts", t.path("none").to_str().unwrap()], "").0.unwrap_err().to_string();
        assert_eq!(e, format!("no export of `cargo xtask coverage --part` in {}", t.path("none").display()));
        cover(&t, &[], &["--list-parts"], "").0.unwrap();
    }

    #[test]
    fn ci_runs_every_part_and_reports_them_together() {
        let ci = std::fs::read_to_string(crate::root().join(".github/workflows/ci.yml")).unwrap();
        assert!(ci.contains(&format!("        part: [{}]\n", part_names().join(", "))), "the matrix of coverage-part in ci.yml");
        assert!(ci.contains("cargo xtask coverage --part ${{ matrix.part }}") && ci.contains("cargo xtask coverage --parts target/coverage/parts --check"));
    }

    #[test]
    fn a_line_covered_by_one_run_is_covered_together() {
        let f = |covered: u64| Export {
            data: vec![Data {
                files: vec![File { filename: "a.rs".into(), summary: Summary { functions: Count { count: 1, covered: covered.min(1) }, ..Summary::default() } }],
                functions: vec![Function { filenames: vec!["a.rs".into()], regions: vec![Region(1, 1, 1, 9, covered, 0, IgnoredAny, 0), Region(2, 1, 2, 9, 0, 0, IgnoredAny, 0)] }],
            }],
        };
        let all = together(vec![f(0), f(3)]);
        assert_eq!(all.files.len(), 1);
        let m = merged(&all);
        assert_eq!((m[0].1.lines.count, m[0].1.lines.covered, m[0].1.functions.covered), (2, 1, 1));
    }

    #[test]
    fn instantiations_and_copies_of_a_function_add_up() {
        let file = |n: &str| n.to_string();
        let r = |l0, c0, l1, c1, n, f, k| Region(l0, c0, l1, c1, n, f, IgnoredAny, k);
        let data = Data {
            files: vec![
                File { filename: file("a.rs"), summary: Summary { lines: Count { count: 9, covered: 9 }, regions: Count { count: 9, covered: 9 }, functions: Count { count: 2, covered: 1 } } },
                File { filename: file("c.rs"), summary: Summary::default() },
            ],
            functions: vec![
                Function { filenames: vec![file("a.rs"), file("m.rs")], regions: vec![r(1, 1, 2, 9, 2, 0, 0), r(3, 1, 3, 9, 0, 0, 0), r(4, 1, 4, 9, 0, 1, 0), r(6, 1, 6, 2, 0, 0, 3)] },
                Function { filenames: vec![file("a.rs"), file("m.rs")], regions: vec![r(1, 1, 2, 9, 0, 0, 0), r(3, 1, 3, 9, 7, 0, 0), r(4, 1, 4, 9, 0, 0, 0)] },
                Function { filenames: vec![file("a.rs")], regions: vec![r(2, 5, 2, 8, 0, 0, 0)] },
                Function { filenames: vec![file("a.rs"), file("m.rs")], regions: vec![r(9, 1, 9, 2, 3, 1, 0)] },
                Function { filenames: vec![file("b.rs")], regions: vec![r(1, 1, 1, 9, 4, 0, 0)] },
            ],
        };
        let m = merged(&data);
        let got: Vec<(&str, (u64, u64), (u64, u64), (u64, u64))> =
            m.iter().map(|(n, s)| (*n, (s.lines.count, s.lines.covered), (s.regions.count, s.regions.covered), (s.functions.count, s.functions.covered))).collect();
        assert_eq!(got, [("a.rs", (5, 3), (6, 3), (2, 1)), ("c.rs", (0, 0), (0, 0), (0, 0))]);
    }

    #[test]
    fn the_baseline_is_checked_and_raised() {
        let t = Tmp::new("cov-base");
        t.put("xtask/coverage.tsv", "crate\tlines\tregions\nzigbee\t95.00\t80.00\nold\t1.00\t1.00\n");
        let e = cover(&t, &[], &["--no-run", "--check"], "").0.unwrap_err().to_string();
        assert_eq!(e, "coverage fell below xtask/coverage.tsv (add tests; or, if the drop is intended, `cargo xtask coverage --update`)");
        cover(&t, &[], &["--no-run", "--update"], "").0.unwrap();
        let b = parse_baseline(&std::fs::read_to_string(t.path("xtask/coverage.tsv")).unwrap()).unwrap();
        assert_eq!(b["zigbee"], Floor { lines: 90.0, regions: 90.0 });
        assert_eq!(b["old"], Floor { lines: 1.0, regions: 1.0 });
        assert_eq!(b["bulb-tc32"], Floor { lines: 50.0, regions: 50.0 });
        cover(&t, &[], &["--no-run", "--check"], "").0.unwrap();
        t.put("xtask/coverage.tsv", "zigbee\tx\t1\n");
        assert!(cover(&t, &[], &["--no-run"], "").0.is_err());
    }

    #[test]
    fn a_failing_or_missing_cargo_llvm_cov() {
        let t = Tmp::new("cov-fail");
        let e = cover(&t, &[], &[], "--no-report").0.unwrap_err().to_string();
        assert!(e.starts_with("cargo llvm-cov nextest --no-report --workspace --exclude zigbee ") && e.ends_with(" failed (exit status: 1); it runs in `nix develop .#coverage`"), "{e}");
        let e = cover(&t, &[], &["--no-run"], "--html").0.unwrap_err().to_string();
        assert!(e.starts_with("cargo llvm-cov report --html --output-dir "), "{e}");
        let mut real = crate::sh::Real;
        let e = env(&[("CARGO", "/nonexistent/cargo")]);
        let mut c = Ctx { root: t.0.clone(), sh: &mut real, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let err = run_in(&mut c, &flags(&["--no-run"])).unwrap_err().to_string();
        assert_eq!(err, "starting cargo llvm-cov (in `nix develop .#coverage`)");
    }

    #[test]
    fn a_summary_that_is_not_json() {
        let t = Tmp::new("cov-json");
        let e = env(&[]);
        let mut fake = Fake::new(|c: &Command| {
            let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            if let Some(i) = args.iter().position(|a| a == "--output-path") {
                std::fs::write(&args[i + 1], "nope").unwrap();
            }
            (0, String::new())
        });
        let mut c = Ctx { root: t.0.clone(), sh: &mut fake, env: &e, exe: "/x".into(), toolchain: "/t".into() };
        let err = run_in(&mut c, &flags(&["--no-run"])).unwrap_err().to_string();
        assert_eq!(err, format!("reading {}", t.path("target/coverage/host/summary.json").display()));
    }

    #[test]
    fn paths_must_be_text() {
        use std::os::unix::ffi::OsStrExt;
        let p = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff"));
        assert_eq!(path_str(p).unwrap_err().to_string(), "not UTF-8: /tmp/\u{fffd}");
        assert_eq!(path_str(Path::new("/a")).unwrap(), "/a");
        assert_eq!(Count::default().percent(), 100.0);
        assert_eq!(Count { count: 8, covered: 6 }.missed(), 2);
        assert_eq!(delta(50.0, Some(50.04)), "=");
        assert_eq!(delta(50.0, Some(49.0)), "+1.00");
        assert_eq!(delta(50.0, Some(51.0)), "-1.00");
        assert_eq!(delta(50.0, None), "new");
        assert_eq!(delta(0.05, Some(0.0)), "+0.05");
        assert_eq!(delta(0.0, Some(0.05)), "-0.05");
        assert_eq!(floor2(12.349), 12.34);
    }

    #[test]
    fn the_worst_files_as_many_as_asked_ties_by_name() {
        let crates = BTreeMap::from([("a".to_string(), summary((30, 20), (30, 20)))]);
        let files = vec![
            ("crates/a/src/z.rs".to_string(), summary((10, 5), (10, 5))),
            ("crates/a/src/y.rs".to_string(), summary((10, 5), (10, 5))),
            ("crates/a/src/x.rs".to_string(), summary((10, 10), (10, 10))),
            ("crates/a/src/w.rs".to_string(), summary((10, 9), (10, 9))),
        ];
        let r = render(&crates, &files, &BTreeMap::new(), 2);
        assert!(r.contains("### The 2 files with the most uncovered lines\n\n| file | uncovered lines | line % | region % |\n|---|--:|--:|--:|\n| `crates/a/src/y.rs` | 5 | 50.00 | 50.00 |\n| `crates/a/src/z.rs` | 5 | 50.00 | 50.00 |\n\n"), "{r}");
        assert!(!r.contains("w.rs") && !r.contains("x.rs"));
        let r = render(&crates, &files, &BTreeMap::new(), 9);
        assert!(r.contains("### The 3 files with the most uncovered lines"), "{r}");
        assert!(r.contains("| `crates/a/src/w.rs` | 1 | 90.00 | 90.00 |\n\n"));
        assert!(!render(&crates, &files, &BTreeMap::new(), 0).contains("###"));
        assert!(!render(&crates, &[], &BTreeMap::new(), 5).contains("###"));
        let base = BTreeMap::from([("a".to_string(), Floor { lines: 60.0, regions: 66.65 })]);
        let r = render(&crates, &[], &base, 5);
        assert!(r.contains("| a | 20/30 | 66.67 | +6.67 | 20/30 | 66.67 | = | 100.00 |"), "{r}");
        assert!(r.ends_with("Δ: percentage points against the baseline in `xtask/coverage.tsv`.\n\n"));
        assert_eq!(render(&BTreeMap::new(), &[], &BTreeMap::new(), 5), "Δ: percentage points against the baseline in `xtask/coverage.tsv`.\n\n");
    }

    #[test]
    fn a_baseline_with_comments_and_blank_lines() {
        let b = parse_baseline("# note\n\ncrate\tlines\tregions\n  ble\t1.5\t2.5  \n").unwrap();
        assert_eq!(b, BTreeMap::from([("ble".to_string(), Floor { lines: 1.5, regions: 2.5 })]));
        assert_eq!(parse_baseline("a\tb\tc\td\n").unwrap_err().to_string(), "xtask/coverage.tsv line 1: expected crate, lines, regions");
        assert!(parse_baseline("a\t1\tx\n").is_err());
        let mut tot = summary((1, 1), (2, 1));
        tot.add(summary((3, 0), (2, 2)));
        assert_eq!((tot.lines.count, tot.lines.covered, tot.regions.count, tot.regions.covered), (4, 1, 4, 3));
    }

    #[test]
    fn a_drop_of_regions_alone_fails_too() {
        let base = BTreeMap::from([("ble".to_string(), Floor { lines: 50.0, regions: 50.0 })]);
        let now = BTreeMap::from([("ble".to_string(), summary((100, 60), (100, 40)))]);
        assert_eq!(drops(&now, &base), ["ble: regions 40.00 % < baseline 50.00 %"]);
        let now = BTreeMap::from([("ble".to_string(), summary((100, 40), (100, 60)))]);
        assert_eq!(drops(&now, &base), ["ble: lines 40.00 % < baseline 50.00 %"]);
        let now = BTreeMap::from([("ble".to_string(), summary((10_000, 4_995), (10_000, 4_995)))]);
        assert!(drops(&now, &base).is_empty());
        let now = BTreeMap::from([("ble".to_string(), summary((10_000, 4_994), (10_000, 4_994)))]);
        assert_eq!(drops(&now, &base).len(), 2);
        let edge = BTreeMap::from([("ble".to_string(), Floor { lines: 0.05, regions: 0.05 })]);
        let zero = BTreeMap::from([("ble".to_string(), summary((10, 0), (10, 0)))]);
        assert!(drops(&zero, &edge).is_empty());
    }

    #[test]
    fn the_report_lists_the_worst_files_first() {
        let mut crates = BTreeMap::new();
        crates.insert("a".to_string(), summary((20, 10), (20, 10)));
        let files = vec![("crates/a/src/x.rs".to_string(), summary((10, 9), (10, 9))), ("crates/a/src/y.rs".to_string(), summary((10, 1), (10, 1)))];
        let r = render(&crates, &files, &BTreeMap::new(), 5);
        let (x, y) = (r.find("x.rs").unwrap(), r.find("y.rs").unwrap());
        assert!(y < x);
        assert!(r.contains("| a | 10/20 | 50.00 | new |"));
    }
}
