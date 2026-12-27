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

fn environment_set_by(steps: &str, scratch: &Path) -> Vec<(String, String)> {
    let github_env = scratch.join("github_env");
    std::fs::write(&github_env, "").unwrap();
    for script in steps.lines().filter_map(|l| l.trim().strip_prefix("run: ")).filter(|s| s.contains("GITHUB_ENV")) {
        let status = Command::new("bash").args(["-e", "-c", script]).env("GITHUB_ENV", &github_env).env("GITHUB_ACTION_PATH", action_dir()).status().unwrap();
        assert!(status.success(), "{script}");
    }
    let set = std::fs::read_to_string(&github_env).unwrap();
    set.lines().map(|l| l.split_once('=').unwrap()).map(|(k, v)| (k.to_string(), v.to_string())).collect()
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
    let scratch = std::env::temp_dir().join(format!("xtask-nix-shell-action-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let action = std::fs::read_to_string(action_dir().join("action.yml")).unwrap();
    let (before, after) = action.split_once(INSTALL_NIX).unwrap();

    let during_install = environment_set_by(before, &scratch);
    let package = scratch.join("nix.tar.xz");
    let as_the_installer_does = Command::new("curl")
        .args(["--fail", "-L", &server_that_breaks_connections(2), "-o"])
        .arg(&package)
        .env("CURL_HOME", &scratch)
        .env("NO_PROXY", "127.0.0.1")
        .envs(during_install)
        .output()
        .unwrap();
    let downloaded = std::fs::read_to_string(&package).unwrap_or_default();
    let after_install = environment_set_by(after, &scratch);
    std::fs::remove_dir_all(&scratch).unwrap();

    assert!(as_the_installer_does.status.success(), "{}", String::from_utf8_lossy(&as_the_installer_does.stderr));
    assert_eq!(downloaded, PACKAGE);
    assert_eq!(after_install, [("CURL_HOME".to_string(), String::new())], "later steps use curl as they would without this action");
}
