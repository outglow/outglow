use memcap as _;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

const INSTALL_NIX: &str = "uses: cachix/install-nix-action@";
const PACKAGE: &str = "the package of Nix";

fn action_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/actions/nix-shell")
}

fn steps_of_the_action() -> Vec<String> {
    let action = std::fs::read_to_string(action_dir().join("action.yml")).unwrap();
    action.split_once("\n  steps:\n").unwrap().1.split("    - ").skip(1).map(str::to_string).collect()
}

fn environment_of(step: &str) -> Vec<(String, String)> {
    let block = step.split_once("\n      env:\n").map_or("", |(_, block)| block);
    let entries = block.lines().map_while(|l| l.strip_prefix("        ")).map(|l| l.split_once(": ").unwrap());
    entries.map(|(k, v)| (k.to_string(), v.replace("${{ github.action_path }}", action_dir().to_str().unwrap()))).collect()
}

fn server_that_breaks_connections(broken: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/nix.tar.xz", listener.local_addr().unwrap());
    thread::spawn(move || {
        for (i, connection) in listener.incoming().enumerate() {
            let mut connection = connection.unwrap();
            let _ = connection.read(&mut [0; 4096]).unwrap();
            if i >= broken {
                write!(connection, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PACKAGE}", PACKAGE.len()).unwrap();
            }
        }
    });
    url
}

#[test]
fn the_installer_of_nix_downloads_its_package_again_after_broken_connections() {
    let steps = steps_of_the_action();
    let installation = steps.iter().find(|s| s.starts_with(INSTALL_NIX)).unwrap();
    let scratch = std::env::temp_dir().join(format!("xtask-nix-shell-action-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let package = scratch.join("nix.tar.xz");
    let as_the_installer_does = Command::new("curl")
        .args(["--fail", "-L", &server_that_breaks_connections(2), "-o"])
        .arg(&package)
        .env("CURL_HOME", &scratch)
        .env("NO_PROXY", "127.0.0.1")
        .envs(environment_of(installation))
        .output()
        .unwrap();
    let downloaded = std::fs::read_to_string(&package).unwrap_or_default();
    std::fs::remove_dir_all(&scratch).unwrap();

    assert!(as_the_installer_does.status.success(), "{}", String::from_utf8_lossy(&as_the_installer_does.stderr));
    assert_eq!(downloaded, PACKAGE);
}

#[test]
fn only_the_installation_of_nix_changes_the_configuration_of_curl() {
    let steps = steps_of_the_action();
    let changing: Vec<&String> = steps.iter().filter(|s| s.contains("CURL_HOME") || s.contains("curlrc")).collect();
    assert_eq!(changing.len(), 1, "{changing:?}");
    assert!(changing[0].starts_with(INSTALL_NIX), "{changing:?}");
    assert!(!changing[0].contains("GITHUB_ENV"), "a job-wide variable outlives a failed installation: {changing:?}");
    assert_eq!(environment_of(changing[0]).iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["CURL_HOME"]);
}
