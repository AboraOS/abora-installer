//! What the graphical installer asks the live system: the network, the GPU,
//! the timezone and keymap it booted with, the timezones there are, and how
//! to start the install engine. Ported from the Shell installer.

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn succeeds(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        None
    }
}

/// `net_connected`: NetworkManager says so, or the internet answers.
pub fn network_connected() -> bool {
    if let Some(state) = output("nmcli", &["-t", "networking", "connectivity", "check"]) {
        if matches!(state.trim(), "full" | "limited") {
            return true;
        }
    }
    if let Some(devices) = output("nmcli", &["-t", "-f", "DEVICE,STATE", "device", "status"]) {
        if devices.lines().any(|line| line.ends_with(":connected")) {
            return true;
        }
    }
    succeeds("ping", &["-c", "1", "-W", "3", "1.1.1.1"])
        || succeeds(
            "curl",
            &["-fsI", "--connect-timeout", "5", "https://cache.nixos.org"],
        )
}

/// `detect_gpu`: the driver to suggest from the first display controller.
pub fn detect_gpu() -> String {
    let listing = output("lspci", &[]).unwrap_or_default();
    gpu_from_lspci(&listing)
}

pub fn gpu_from_lspci(listing: &str) -> String {
    let line = listing
        .lines()
        .find(|l| {
            let lower = l.to_lowercase();
            lower.contains("vga compatible controller")
                || lower.contains("3d controller")
                || lower.contains("display controller")
        })
        .unwrap_or("");
    if line.contains("NVIDIA") || line.contains("nvidia") {
        "nouveau".into()
    } else if line.contains("AMD") || line.contains("ATI") || line.contains("amd") {
        "amdgpu".into()
    } else if line.contains("Intel") || line.contains("intel") {
        "intel".into()
    } else {
        "none".into()
    }
}

/// The timezone the live system is set to, if any.
pub fn detect_timezone() -> Option<String> {
    let zone = output("timedatectl", &["show", "--property=Timezone", "--value"])?;
    let zone = zone.trim().to_string();
    if crate::answers::timezone_ok(&zone) {
        Some(zone)
    } else {
        None
    }
}

/// The console keymap the live system uses, if it's a plain name.
pub fn detect_keymap() -> Option<String> {
    let status = output("localectl", &["status"])?;
    for line in status.lines() {
        if let Some(rest) = line.trim().strip_prefix("VC Keymap:") {
            let keymap = rest.trim().to_string();
            let ok = keymap
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_lowercase())
                && keymap
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
            return if ok { Some(keymap) } else { None };
        }
    }
    None
}

fn zoneinfo_dir() -> PathBuf {
    for candidate in [
        env::var("ABORA_ZONEINFO_PATH").unwrap_or_default(),
        "/run/current-system/sw/share/zoneinfo".into(),
        "/usr/share/zoneinfo".into(),
    ] {
        if !candidate.is_empty() && Path::new(&candidate).is_dir() {
            return PathBuf::from(candidate);
        }
    }
    PathBuf::from("/usr/share/zoneinfo")
}

/// Every `Area/City` timezone (and UTC), sorted.
pub fn timezones() -> Vec<String> {
    let dir = zoneinfo_dir();
    let mut zones = vec!["UTC".to_string()];
    let Ok(areas) = fs::read_dir(&dir) else {
        return zones;
    };
    for area in areas.flatten() {
        let area_name = area.file_name().to_string_lossy().into_owned();
        let first_upper = area_name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase());
        if !first_upper
            || [
                "Etc", "SystemV", "US", "Brazil", "Canada", "Chile", "Mexico",
            ]
            .contains(&area_name.as_str())
        {
            continue;
        }
        let Ok(cities) = fs::read_dir(area.path()) else {
            continue;
        };
        for city in cities.flatten() {
            let path = city.path();
            let name = city.file_name().to_string_lossy().into_owned();
            if path.is_file() {
                zones.push(format!("{area_name}/{name}"));
            } else if path.is_dir() {
                // America/Argentina/Buenos_Aires
                for inner in fs::read_dir(&path).into_iter().flatten().flatten() {
                    if inner.path().is_file() {
                        zones.push(format!(
                            "{area_name}/{name}/{}",
                            inner.file_name().to_string_lossy()
                        ));
                    }
                }
            }
        }
    }
    zones.sort();
    zones.dedup();
    zones
}

/// The stable NixOS branch this Abora release names (`nixos-26.05`), if any.
pub fn stable_nixos_branch() -> Option<String> {
    let file =
        env::var("ABORA_NIXOS_STABLE_FILE").unwrap_or_else(|_| "/etc/abora/nixos-stable".into());
    let text = fs::read_to_string(file).ok()?;
    let branch: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let version = branch.strip_prefix("nixos-")?.as_bytes().to_vec();
    let ok = version.len() == 5
        && version[0].is_ascii_digit()
        && version[1].is_ascii_digit()
        && version[2] == b'.'
        && version[3].is_ascii_digit()
        && version[4].is_ascii_digit();
    if ok {
        Some(branch)
    } else {
        None
    }
}

/// `hash_password`: a SHA-512 crypt hash, with the password going in on
/// stdin (never on a command line, where `ps` would show it). openssl, then
/// mkpasswd, as the Shell installer tries them.
pub fn hash_password(password: &str) -> Option<String> {
    if password.is_empty() {
        return None;
    }
    let tries: [(&str, &[&str]); 2] = [
        ("openssl", &["passwd", "-6", "-stdin"]),
        ("mkpasswd", &["-m", "sha-512", "-s"]),
    ];
    for (program, args) in tries {
        let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(stdin, "{password}");
        }
        let Ok(out) = child.wait_with_output() else {
            continue;
        };
        let hash = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && hash.starts_with("$6$") && !hash.contains('\n') {
            return Some(hash);
        }
    }
    None
}

/// The Shell install engine, where the ISO keeps it (as the ISO's `abora-setup` launcher looks).
pub fn installer_script() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(path) = env::var("ABORA_INSTALLER") {
        candidates.push(path);
    }
    candidates.extend(
        [
            "/etc/abora/installer.sh",
            "/etc/abora/abora-installer.sh",
            "/run/current-system/sw/bin/abora-installer",
        ]
        .map(String::from),
    );
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

fn is_root() -> bool {
    // The effective user id, from /proc (no unsafe libc call).
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|l| l.strip_prefix("Uid:"))
                .and_then(|ids| ids.split_whitespace().nth(1).map(|id| id == "0"))
        })
        .unwrap_or(false)
}

/// The command that runs the install engine on `batch_file` as root: directly
/// when this is root, else through sudo (the live user has it without a
/// password), else pkexec. With the environment the `abora-setup` launcher gives it.
pub fn install_command(script: &Path, batch_file: &Path) -> Command {
    let environment = [
        "TERM=dumb".to_string(),
        format!(
            "ABORA_DESKTOP_PROFILES_LIB={}",
            env::var("ABORA_DESKTOP_PROFILES_LIB")
                .unwrap_or_else(|_| "/etc/abora/desktop-profiles.sh".into())
        ),
        format!(
            "ABORA_APP_CATALOG_LIB={}",
            env::var("ABORA_APP_CATALOG_LIB")
                .unwrap_or_else(|_| "/etc/abora/app-catalog.sh".into())
        ),
        format!("ABORA_ZONEINFO_PATH={}", zoneinfo_dir().display()),
    ];
    let mut words: Vec<String> = Vec::new();
    if !is_root() {
        if Path::new("/run/wrappers/bin/sudo").exists() {
            words.push("/run/wrappers/bin/sudo".into());
            words.push("-n".into());
        } else if succeeds("sh", &["-c", "command -v sudo"]) {
            words.push("sudo".into());
            words.push("-n".into());
        } else {
            words.push("pkexec".into());
        }
    }
    words.push("env".into());
    words.extend(environment);
    // Pass on what names this release (ABORA_VERSION, ABORA_EDITION, ...).
    for (name, value) in env::vars() {
        if name.starts_with("ABORA_") && !name.starts_with("ABORA_SETUP_") {
            words.push(format!("{name}={value}"));
        }
    }
    words.push("bash".into());
    words.push(script.display().to_string());
    words.push("--batch".into());
    words.push(batch_file.display().to_string());
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_detection() {
        let nvidia = "00:02.0 VGA compatible controller: Intel Corporation UHD 630\n01:00.0 3D controller: NVIDIA Corporation TU117M";
        assert_eq!(
            gpu_from_lspci(nvidia),
            "intel",
            "the first display controller, as the Shell reads it"
        );
        assert_eq!(
            gpu_from_lspci("01:00.0 VGA compatible controller: NVIDIA Corporation GA104"),
            "nouveau"
        );
        assert_eq!(
            gpu_from_lspci(
                "03:00.0 VGA compatible controller: Advanced Micro Devices, Inc. [AMD/ATI] Navi 22"
            ),
            "amdgpu"
        );
        assert_eq!(gpu_from_lspci("00:1f.3 Audio device: Intel"), "none");
    }

    #[test]
    fn hashes_have_the_right_shape() {
        if let Some(hash) = hash_password("correct horse") {
            assert!(hash.starts_with("$6$"));
        }
        assert!(hash_password("").is_none());
    }
}
