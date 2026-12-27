//! Discord client discovery and lifecycle on Windows.
//!
//! The upstream payload only works inside the Discord desktop client, and this
//! app talks to a client that was started with `--remote-debugging-port`.
//! These helpers find the installed client, tell whether it is running, and
//! (only when the user asks) relaunch it with the debug port enabled.

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const FLAVORS: [&str; 3] = ["Discord", "DiscordPTB", "DiscordCanary"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub exe: Option<PathBuf>,
}

/// All Discord client processes currently alive.
pub fn running_processes() -> Vec<Proc> {
    let mut sys = match sysinfo::System::new() {
        Ok(sys) => sys,
        Err(_) => return Vec::new(),
    };
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes()
        .iter()
        .filter_map(|(pid, p)| {
            let name = p.name().to_string_lossy().into_owned();
            if FLAVORS
                .iter()
                .any(|f| name.eq_ignore_ascii_case(&format!("{f}.exe")))
            {
                Some(Proc {
                    pid: pid.as_u32(),
                    name,
                    exe: p.exe().map(Path::to_path_buf),
                })
            } else {
                None
            }
        })
        .collect()
}

pub fn discord_running() -> bool {
    !running_processes().is_empty()
}

fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(test)]
fn version_key(dir: &str) -> Vec<u64> {
    dir.trim_start_matches("app-")
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

/// Pick the newest `<prefix><version>/<Flavor>.exe` under an install root.
/// Classic Electron clients use `app-<version>`; the newer native client uses
/// `phoenix-<version>` and exposes no DevTools endpoint.
fn newest_with_prefix(root: &Path, flavor: &str, prefix: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut best: Option<(Vec<u64>, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(prefix) else {
            continue;
        };
        let key: Vec<u64> = rest.split('.').map(|p| p.parse().unwrap_or(0)).collect();
        let exe = entry.path().join(format!("{flavor}.exe"));
        if !exe.is_file() {
            continue;
        }
        if best.as_ref().is_none_or(|(k, _)| key > *k) {
            best = Some((key, exe));
        }
    }
    best.map(|(_, p)| p)
}

/// Electron client first, then the phoenix client, for one install root.
pub fn newest_app_exe(root: &Path, flavor: &str) -> Option<PathBuf> {
    newest_with_prefix(root, flavor, "app-").or_else(|| newest_with_prefix(root, flavor, "phoenix-"))
}

/// Installed Discord client. The Electron build (`app-*`) is preferred because
/// it is the one that can open a DevTools port for the farm; the native
/// `phoenix-*` client is only used when no Electron build is present.
pub fn locate_install() -> Option<PathBuf> {
    let base = local_app_data()?;
    for flavor in FLAVORS {
        if let Some(exe) = newest_with_prefix(&base.join(flavor), flavor, "app-") {
            return Some(exe);
        }
    }
    for flavor in FLAVORS {
        if let Some(exe) = newest_with_prefix(&base.join(flavor), flavor, "phoenix-") {
            return Some(exe);
        }
    }
    None
}

/// The executable to launch for farming: newest installed Electron client
/// first, then the running client's own executable.
pub fn find_exe() -> Option<PathBuf> {
    if let Some(p) = locate_install() {
        return Some(p);
    }
    running_processes()
        .into_iter()
        .find_map(|p| p.exe.filter(|e| e.is_file()))
}

/// True when something is listening on the local TCP port.
pub fn port_listening(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(350)).is_ok()
}

/// Ask every Discord flavor to close. The client hides in the tray on a plain
/// close, so `taskkill /F` is the only reliable way to clear the single
/// instance lock before relaunching with a debug port.
pub fn kill_discord() -> Result<(), String> {
    if !discord_running() {
        return Ok(());
    }
    for flavor in FLAVORS {
        let _ = Command::new("taskkill")
            .args(["/IM", &format!("{flavor}.exe"), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if !discord_running() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err("Discord did not exit within 8 seconds".into())
}

/// Start the client with the Chrome DevTools port enabled. The debug port only
/// takes effect when the flag is on the command line of the first instance.
pub fn launch_with_port(exe: &Path, port: u16) -> Result<(), String> {
    Command::new(exe)
        .arg(format!("--remote-debugging-port={port}"))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not start {}: {e}", exe.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_app_exe_picks_highest_version() {
        let dir = tempfile::tempdir().unwrap();
        for v in ["app-1.0.9", "app-1.0.10", "app-1.0.2"] {
            let d = dir.path().join(v);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("Discord.exe"), b"stub").unwrap();
        }
        std::fs::create_dir_all(dir.path().join("app-9.9.9")).unwrap();
        let found = newest_app_exe(dir.path(), "Discord").unwrap();
        assert!(found.ends_with("app-1.0.10/Discord.exe") || found.ends_with("app-1.0.10\\Discord.exe"));
        assert!(newest_app_exe(dir.path(), "DiscordCanary").is_none());
    }

    #[test]
    fn version_key_orders_numerically() {
        assert!(version_key("app-1.0.10") > version_key("app-1.0.9"));
        assert_eq!(version_key("app-2.1.3"), vec![2, 1, 3]);
    }
}
