//! The batch file the graphical installer writes, read by the real install
//! engine: `abora-installer.sh` is loaded without its last line (`main "$@"`),
//! so only its functions are defined, then the batch file is sourced and the
//! engine's own `_print_summary` says what it understood. Nothing is
//! installed and no root is needed.
//!
//! Needs a checkout of the main repo: ABORA_OS_DIR, or ../Abora-OS next to
//! this repo. Skipped (with a note) when there is none.

use std::path::PathBuf;
use std::process::Command;

use abora_installer::answers::{Answers, DiskMode, Gaming, NixosRelease};

fn main_repo() -> Option<PathBuf> {
    let given = std::env::var("ABORA_OS_DIR").ok();
    let dir = PathBuf::from(given.clone().unwrap_or_else(|| "../Abora-OS".into()));
    if dir.join("scripts/install/abora-installer.sh").is_file() {
        return Some(dir);
    }
    // Named but wrong (as CI names it): fail, so the test can't quietly skip.
    assert!(
        given.is_none(),
        "ABORA_OS_DIR={} has no scripts/install/abora-installer.sh",
        dir.display()
    );
    eprintln!("skipped: no Abora-OS checkout (set ABORA_OS_DIR)");
    None
}

fn engine_summary(repo: &PathBuf, answers: &Answers) -> String {
    // One folder per test: the tests run at the same time in one process.
    let dir = std::env::temp_dir().join(format!(
        "abora-batch-test-{}-{}",
        std::process::id(),
        answers.username
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let batch = dir.join("answers.sh");
    std::fs::write(&batch, answers.batch_file().expect("complete answers")).unwrap();
    let script = format!(
        "source <(sed '$d' scripts/install/abora-installer.sh) && source '{}' && _print_summary && printf 'gpu=%s nixos=%s offline=%s\\n' \"$gpu_value\" \"$nixos_release\" \"${{ABORA_ALLOW_OFFLINE_INSTALL:-}}\"",
        batch.display()
    );
    let output = Command::new("bash")
        .args(["-c", &script])
        .current_dir(repo)
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("TERM", "dumb")
        .env("HOME", &dir)
        .env(
            "ABORA_DESKTOP_PROFILES_LIB",
            repo.join("scripts/config/abora-desktop-profiles.sh"),
        )
        .env(
            "ABORA_APP_CATALOG_LIB",
            repo.join("scripts/abora-app-catalog.sh"),
        )
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    // Drop colour codes and collapse the column padding.
    let mut plain = String::new();
    let mut in_escape = false;
    for c in text.chars() {
        if c == '\x1b' {
            in_escape = true;
        } else if in_escape {
            if c.is_ascii_alphabetic() {
                in_escape = false;
            }
        } else {
            plain.push(c);
        }
    }
    plain
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn engine_reads_an_erase_install() {
    let Some(repo) = main_repo() else { return };
    let mut answers = Answers {
        disk: "/dev/sda".into(),
        username: "sam".into(),
        hostname: "my-pc".into(),
        password_hash: "$6$salt$hash".into(),
        gpu: "amdgpu".into(),
        desktop: "gnome".into(),
        ..Answers::default()
    };
    answers.set_language("en_GB.UTF-8");
    let summary = engine_summary(&repo, &answers);
    for expected in [
        "Disk: /dev/sda ← will be erased",
        "Hostname: my-pc",
        "Username: sam",
        "Language: English (United Kingdom) (en_GB.UTF-8)",
        "Timezone: Europe/London",
        "Keyboard: uk / gb",
        "Desktop: GNOME (gnome)",
        "GPU: amdgpu",
        "Apps: None",
        "Gaming: off",
        "Abora Labs: no",
        "Root: same",
        "gpu=amdgpu nixos=unstable offline=",
    ] {
        assert!(
            summary.contains(expected),
            "missing {expected:?} in:\n{summary}"
        );
    }
    assert!(
        !summary.contains("Style:"),
        "a standard install:\n{summary}"
    );
}

#[test]
fn engine_reads_a_dual_boot_minimal_gaming_install() {
    let Some(repo) = main_repo() else { return };
    let mut answers = Answers {
        disk: "/dev/nvme0n1".into(),
        disk_mode: DiskMode::Existing,
        target_partition: "/dev/nvme0n1p3".into(),
        target_esp: "/dev/nvme0n1p1".into(),
        username: "alex".into(),
        password_hash: "$6$salt$hash".into(),
        minimal: true,
        desktop: "xfce".into(),
        gpu: "nvidia".into(),
        gaming: Gaming::Console,
        nixos: NixosRelease::Stable,
        offline: true,
        ..Answers::default()
    };
    answers.set_language("de_DE.UTF-8");
    answers.keyboard = "de-latin1".into();
    let summary = engine_summary(&repo, &answers);
    for expected in [
        "Disk: /dev/nvme0n1 (only /dev/nvme0n1p3 will be erased)",
        "EFI partition: /dev/nvme0n1p1 ← reused as-is, not reformatted",
        "Language: Deutsch (de_DE.UTF-8)",
        "Keyboard: de-latin1 / de",
        "Desktop: XFCE (xfce)",
        "Gaming: enabled, Big Picture, Gamescope session, Vulkan tools",
        "Style: Minimal",
        "gpu=nvidia nixos=stable offline=1",
    ] {
        assert!(
            summary.contains(expected),
            "missing {expected:?} in:\n{summary}"
        );
    }
}
