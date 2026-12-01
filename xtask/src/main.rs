#[cfg(test)]
use memcap as _;
use clap::{Parser, Subcommand};

mod boards;
mod build;
mod clippy;
mod comments;
mod compare;
mod coverage;
mod emu;
mod image_hash;
mod index;
mod licenses;
mod matrix;
mod mutants;
mod mutants_report;
mod notes;
mod profiles;
mod sh;
mod size;
mod toolchain;
mod web;
mod web_assets;

#[derive(Parser)]
#[command(name = "cargo xtask")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    #[doc = " Build the firmware of a board (crates/bulb-tc32); in `nix develop` (its pinned rustc) the image is the one CI builds"]
    Build(build::Args),
    #[doc = " The board table from the stock profiles (analysis/profiles/)"]
    Boards(boards::Args),
    #[doc = " The website's comparison data: the conformance tests on the original firmware and on Outglow"]
    Compare(compare::Args),
    Coverage(coverage::Args),
    #[doc = " The SHA-256 of a bulb image built with a fixed version and no touchlink key; --check compares with xtask/image.lock"]
    ImageHash(image_hash::Args),
    #[doc = " The Zigbee2MQTT OTA index and the web flasher's release list from built images"]
    Index(index::Args),
    #[doc = " Hand-written mutation tests (xtask/src/mutants/): break the code on purpose, the tests must notice"]
    Mutants(mutants::Args),
    MutantsReport(mutants_report::Args),
    #[doc = " The top of a release's notes: how to install, the files of every board"]
    ReleaseNotes(notes::Args),
    #[doc = " Flash and RAM of a built image by crate and by module of the Zigbee stack (size.json of its build); --budget holds it to xtask/size.tsv"]
    Size(size::Args),
    #[doc = " Download the prebuilt llvm-tc32 compiler (or say how to build it)"]
    Toolchain(toolchain::Args),
    #[doc = " Rust sources carry no comments: list them, or remove them with --fix"]
    Comments(comments::Args),
    #[doc = " Clippy with warnings as errors, crate by crate (the stack with each profile), for the firmware with each feature set of CI and for the emulator's workspace and the website's emulator (emulator/rs/web)"]
    Clippy,
    TestProfiles(matrix::TestArgs),
    #[doc = " cargo check of the Zigbee stack for the chip (thumbv4t-none-eabi, build-std as the build) for every profile, none, every feature alone, all at once and the table sizes of CHECKED_LIMITS"]
    CheckProfiles,
    #[doc = " The website's emulator (emulator/rs/web) for wasm32-unknown-unknown, through wasm-opt -O3; no imports, and no larger than xtask/web-size.tsv allows"]
    Web(web::Args),
    #[doc = " The emulator's assets for the site, before they are published: the module and only our own images, each with the manifest"]
    #[doc = " of this commit and our board tag; no original firmware, nothing under or pointing to original/"]
    WebAssets(web_assets::Args),
}

fn main() -> anyhow::Result<()> {
    if let Some(code) = build::rustc_wrapper(&sh::process_env, std::env::args_os().collect()) {
        std::process::exit(code);
    }
    match Cli::parse().task {
        Task::Build(a) => build::run(a),
        Task::Boards(a) => boards::run(a),
        Task::Compare(a) => compare::run(a),
        Task::Coverage(a) => coverage::run(a),
        Task::ImageHash(a) => image_hash::run(a),
        Task::Index(a) => index::run(a),
        Task::Mutants(a) => mutants::run(a),
        Task::MutantsReport(a) => mutants_report::run(a),
        Task::ReleaseNotes(a) => notes::run(a),
        Task::Size(a) => size::run(a),
        Task::Toolchain(a) => toolchain::run(a),
        Task::Comments(a) => comments::run(&a),
        Task::Clippy => clippy::run(),
        Task::TestProfiles(a) => matrix::test_run(a),
        Task::CheckProfiles => matrix::check_run(),
        Task::Web(a) => web::run(a),
        Task::WebAssets(a) => web_assets::run(a),
    }
}

pub fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}
