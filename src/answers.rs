//! What the user chose in the graphical installer, the checks on it, and the
//! batch file that hands it to the install engine.
//!
//! The install engine (`abora-installer.sh --batch FILE`) reads the batch file
//! with bash's `source`, so every value is written single-quoted, and only
//! the names below are ever written. The checks match the Shell installer's
//! `safe_*` functions.

use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DiskMode {
    /// Wipe the whole disk and lay out Abora's partitions.
    Erase,
    /// Format one existing partition, reuse the disk's EFI partition, keep the rest.
    Existing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gaming {
    Off,
    /// Steam, 32-bit graphics, GameMode, MangoHud, Vulkan tools.
    Desktop,
    /// Also a controller-friendly Steam launcher.
    DesktopBigPicture,
    /// Also a Gamescope login session for TV/controller use.
    Console,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NixosRelease {
    Unstable,
    Stable,
}

#[derive(Clone, Debug)]
pub struct Answers {
    pub disk: String,
    pub disk_mode: DiskMode,
    pub target_partition: String,
    pub target_esp: String,
    pub hostname: String,
    pub username: String,
    /// A `$6$` (SHA-512 crypt) hash; the password itself is never kept.
    pub password_hash: String,
    pub locale: String,
    pub language_label: String,
    pub timezone: String,
    /// The console keymap (`us`, `de-latin1`, `uk`); the desktop layout follows from it.
    pub keyboard: String,
    pub minimal: bool,
    pub desktop: String,
    pub nixos: NixosRelease,
    pub gpu: String,
    pub gaming: Gaming,
    /// Install without a network (only works if the ISO has every Nix path).
    pub offline: bool,
}

impl Default for Answers {
    fn default() -> Answers {
        Answers {
            disk: String::new(),
            disk_mode: DiskMode::Erase,
            target_partition: String::new(),
            target_esp: String::new(),
            hostname: "abora".into(),
            username: String::new(),
            password_hash: String::new(),
            locale: "en_US.UTF-8".into(),
            language_label: "English (United States)".into(),
            timezone: "UTC".into(),
            keyboard: "us".into(),
            minimal: false,
            desktop: "cosmic".into(),
            nixos: NixosRelease::Unstable,
            gpu: "none".into(),
            gaming: Gaming::Off,
            offline: false,
        }
    }
}

// ── Checks (the Shell installer's safe_* functions) ───────────────────────────

fn all_chars(text: &str, allowed: impl Fn(char) -> bool) -> bool {
    text.chars().all(allowed)
}

/// `^[a-z_][a-z0-9_-]*$`, and not a name the live system uses.
pub fn username_problem(name: &str) -> Option<&'static str> {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_');
    let rest_ok = all_chars(chars.as_str(), |c| {
        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'
    });
    if name.is_empty() {
        Some("Choose a username.")
    } else if !first_ok || !rest_ok {
        Some("Use lowercase letters, numbers, underscores or hyphens, starting with a letter.")
    } else if name == "liveuser" || name == "aboraos" || name == "root" {
        Some("That name is taken by the system. Pick another.")
    } else if name.len() > 32 {
        Some("Use at most 32 characters.")
    } else {
        None
    }
}

/// `^[A-Za-z0-9][A-Za-z0-9-]{0,62}$`.
pub fn hostname_problem(name: &str) -> Option<&'static str> {
    let first_ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    let rest_ok = all_chars(name, |c| c.is_ascii_alphanumeric() || c == '-');
    if name.is_empty() {
        Some("Choose a name for this computer.")
    } else if !first_ok || !rest_ok || name.len() > 63 {
        Some("Use letters, numbers and hyphens (up to 63), starting with a letter or number.")
    } else {
        None
    }
}

/// `^[A-Za-z0-9_+.-]+$`.
pub fn keymap_ok(keymap: &str) -> bool {
    !keymap.is_empty() && all_chars(keymap, |c| c.is_ascii_alphanumeric() || "_+.-".contains(c))
}

/// `^[A-Za-z][A-Za-z0-9_.@-]*$` with a `.` in it (`en_US.UTF-8`).
pub fn locale_ok(locale: &str) -> bool {
    locale
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && all_chars(locale, |c| c.is_ascii_alphanumeric() || "_.@-".contains(c))
        && locale.contains('.')
}

/// `^[A-Za-z0-9_+./-]+$`, no `..`, not absolute.
pub fn timezone_ok(zone: &str) -> bool {
    !zone.is_empty()
        && all_chars(zone, |c| c.is_ascii_alphanumeric() || "_+./-".contains(c))
        && !zone.contains("..")
        && !zone.starts_with('/')
}

/// `/dev/` and then a plain device name: the only disks the engine is given.
pub fn device_ok(path: &str) -> bool {
    path.strip_prefix("/dev/").is_some_and(|name| {
        !name.is_empty()
            && all_chars(name, |c| c.is_ascii_alphanumeric() || "_-/.".contains(c))
            && !name.contains("..")
    })
}

/// The desktop keyboard layout for a console keymap (the Shell's
/// `console_keymap_to_xkb`).
pub fn xkb_layout(keymap: &str) -> String {
    match keymap {
        "uk" => "gb".into(),
        "jp106" => "jp".into(),
        "br-abnt2" => "br".into(),
        "sv-latin1" => "se".into(),
        "trq" => "tr".into(),
        _ => {
            for suffix in ["-latin1", "-latin9", "-lat2"] {
                if let Some(layout) = keymap.strip_suffix(suffix) {
                    return layout.into();
                }
            }
            keymap.into()
        }
    }
}

/// The languages offered, with their keymap and a timezone to suggest (the
/// Shell's `apply_language_defaults`).
pub const LANGUAGES: [(&str, &str, &str, &str); 15] = [
    ("en_US.UTF-8", "English (United States)", "us", "UTC"),
    (
        "en_GB.UTF-8",
        "English (United Kingdom)",
        "uk",
        "Europe/London",
    ),
    ("es_ES.UTF-8", "Spanish", "es", "Europe/Madrid"),
    ("fr_FR.UTF-8", "French", "fr", "Europe/Paris"),
    ("de_DE.UTF-8", "Deutsch", "de", "Europe/Berlin"),
    ("it_IT.UTF-8", "Italiano", "it", "Europe/Rome"),
    (
        "pt_BR.UTF-8",
        "Portuguese Brazil",
        "br-abnt2",
        "America/Sao_Paulo",
    ),
    (
        "pt_PT.UTF-8",
        "Portuguese Portugal",
        "pt-latin1",
        "Europe/Lisbon",
    ),
    ("nl_NL.UTF-8", "Nederlands", "us", "Europe/Amsterdam"),
    ("pl_PL.UTF-8", "Polski", "pl", "Europe/Warsaw"),
    ("ru_RU.UTF-8", "Russian", "ru", "Europe/Moscow"),
    ("tr_TR.UTF-8", "Turkish", "trq", "Europe/Istanbul"),
    ("ja_JP.UTF-8", "Japanese", "jp106", "Asia/Tokyo"),
    ("ko_KR.UTF-8", "Korean", "kr", "Asia/Seoul"),
    ("zh_CN.UTF-8", "Chinese Simplified", "us", "Asia/Shanghai"),
];

impl Answers {
    /// Choose a language: its keyboard, and its timezone if none was chosen yet.
    pub fn set_language(&mut self, locale: &str) {
        self.locale = locale.to_string();
        match LANGUAGES.iter().find(|entry| entry.0 == locale) {
            Some((_, label, keymap, zone)) => {
                self.language_label = label.to_string();
                self.keyboard = keymap.to_string();
                if self.timezone.is_empty() || self.timezone == "UTC" {
                    self.timezone = zone.to_string();
                }
            }
            None => self.language_label = locale.to_string(),
        }
    }

    /// Everything that stops the install, in the order of the pages.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if !device_ok(&self.disk) {
            problems.push("Choose the disk to install on.".to_string());
        }
        if self.disk_mode == DiskMode::Existing {
            if !device_ok(&self.target_partition) {
                problems.push("Choose the partition to install on.".into());
            }
            if !device_ok(&self.target_esp) {
                problems.push("This disk has no EFI partition to reuse.".into());
            }
        }
        if let Some(problem) = hostname_problem(&self.hostname) {
            problems.push(problem.into());
        }
        if let Some(problem) = username_problem(&self.username) {
            problems.push(problem.into());
        }
        if !self.password_hash.starts_with("$6$") {
            problems.push("Set a password.".into());
        }
        if !locale_ok(&self.locale) {
            problems.push("Choose a language.".into());
        }
        if !timezone_ok(&self.timezone) {
            problems.push("Choose a timezone.".into());
        }
        if !keymap_ok(&self.keyboard) {
            problems.push("Choose a keyboard layout.".into());
        }
        if !crate::desktops::is_known(&self.desktop) {
            problems.push("Choose a desktop.".into());
        }
        if ![
            "none",
            "nouveau",
            "nvidia",
            "nvidia-open",
            "amdgpu",
            "intel",
        ]
        .contains(&self.gpu.as_str())
        {
            problems.push("Choose a graphics driver.".into());
        }
        problems
    }

    /// What the review page says will be erased.
    pub fn erase_warning(&self) -> String {
        match self.disk_mode {
            DiskMode::Erase => format!("Everything on {} will be erased.", self.disk),
            DiskMode::Existing => format!(
                "{} will be erased. The rest of {} stays, and its EFI partition {} is reused as it is.",
                self.target_partition, self.disk, self.target_esp
            ),
        }
    }

    /// The review page: (what, choice) rows.
    pub fn summary(&self) -> Vec<(String, String)> {
        let disk = match self.disk_mode {
            DiskMode::Erase => format!("{} (whole disk)", self.disk),
            DiskMode::Existing => format!("{} on {}", self.target_partition, self.disk),
        };
        let gaming = match self.gaming {
            Gaming::Off => "None",
            Gaming::Desktop => "Desktop gaming",
            Gaming::DesktopBigPicture => "Desktop gaming + Big Picture",
            Gaming::Console => "Big Picture console mode",
        };
        let nixos = match self.nixos {
            NixosRelease::Unstable => "Unstable (rolling)",
            NixosRelease::Stable => "Stable",
        };
        vec![
            ("Disk".into(), disk),
            ("Computer name".into(), self.hostname.clone()),
            ("User".into(), self.username.clone()),
            ("Language".into(), self.language_label.clone()),
            ("Timezone".into(), self.timezone.clone()),
            ("Keyboard".into(), self.keyboard.clone()),
            (
                "Install style".into(),
                if self.minimal { "Minimal" } else { "Standard" }.into(),
            ),
            ("Desktop".into(), crate::desktops::label(&self.desktop)),
            ("NixOS".into(), nixos.into()),
            ("Graphics driver".into(), self.gpu.clone()),
            ("Gaming".into(), gaming.into()),
        ]
    }

    /// The batch file for `abora-installer.sh --batch`. Refuses answers that
    /// don't pass `problems()`.
    pub fn batch_file(&self) -> Result<String, Vec<String>> {
        let problems = self.problems();
        if !problems.is_empty() {
            return Err(problems);
        }
        let yes_no = |on: bool| if on { "yes" } else { "no" };
        let (gaming, big_picture, gamescope) = match self.gaming {
            Gaming::Off => (false, false, false),
            Gaming::Desktop => (true, false, false),
            Gaming::DesktopBigPicture => (true, true, false),
            Gaming::Console => (true, true, true),
        };
        let mut values: Vec<(&str, String)> = vec![
            ("config_source", "abora".into()),
            ("disk", self.disk.clone()),
            (
                "install_disk_mode",
                if self.disk_mode == DiskMode::Erase {
                    "erase"
                } else {
                    "existing"
                }
                .into(),
            ),
            ("hostname_value", self.hostname.clone()),
            ("username_value", self.username.clone()),
            ("user_password_hash", self.password_hash.clone()),
            ("root_password_mode", "same".into()),
            ("root_password_hash", self.password_hash.clone()),
            ("locale_value", self.locale.clone()),
            ("language_label", self.language_label.clone()),
            ("timezone_value", self.timezone.clone()),
            ("keyboard_value", self.keyboard.clone()),
            ("xkb_layout_value", xkb_layout(&self.keyboard)),
            ("install_minimal", yes_no(self.minimal).into()),
            ("desktop_profile", self.desktop.clone()),
            ("desktop_label", crate::desktops::label(&self.desktop)),
            ("desktop_variant_id", self.desktop.clone()),
            (
                "nixos_release",
                if self.nixos == NixosRelease::Stable {
                    "stable"
                } else {
                    "unstable"
                }
                .into(),
            ),
            ("gpu_value", self.gpu.clone()),
            ("gaming_enabled", yes_no(gaming).into()),
        ];
        // The gaming parts, as the Shell's gaming menu sets them.
        for name in [
            "gaming_steam",
            "gaming_vulkan",
            "gaming_controller",
            "gaming_mangohud",
            "gaming_gamemode",
            "gaming_launchers",
        ] {
            values.push((name, yes_no(gaming).into()));
        }
        values.push(("gaming_big_picture", yes_no(big_picture).into()));
        values.push(("gaming_gamescope", yes_no(gamescope).into()));
        values.push(("gaming_autostart", "no".into()));
        // Starter apps are set up on first boot, not during the install.
        values.push(("starter_apps_bundle", "none".into()));
        values.push(("starter_apps_label", "None".into()));
        values.push(("install_apps_during_setup", "no".into()));
        values.push(("labs_enabled", "no".into()));
        if self.disk_mode == DiskMode::Existing {
            values.push(("target_partition", self.target_partition.clone()));
            values.push(("target_esp", self.target_esp.clone()));
        }

        let mut text = String::from("# Written by the Abora OS graphical installer.\n");
        for (name, value) in values {
            let _ = writeln!(text, "{name}={}", shell_quote(&value));
        }
        if self.offline {
            text.push_str("export ABORA_ALLOW_OFFLINE_INSTALL=1\n");
        }
        Ok(text)
    }
}

/// A value bash reads back exactly: in single quotes, each `'` as `'\''`.
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn complete() -> Answers {
        Answers {
            disk: "/dev/nvme0n1".into(),
            username: "sam".into(),
            password_hash: "$6$salt$hash".into(),
            gpu: "amdgpu".into(),
            ..Answers::default()
        }
    }

    #[test]
    fn checks_match_the_shell() {
        assert!(username_problem("sam").is_none());
        assert!(username_problem("_x-1").is_none());
        assert!(username_problem("Sam").is_some());
        assert!(username_problem("1sam").is_some());
        assert!(username_problem("liveuser").is_some());
        assert!(hostname_problem("my-pc").is_none());
        assert!(hostname_problem("-pc").is_some());
        assert!(hostname_problem("my pc").is_some());
        assert!(hostname_problem(&"a".repeat(64)).is_some());
        assert!(locale_ok("en_US.UTF-8") && !locale_ok("en_US") && !locale_ok("x;y.z"));
        assert!(timezone_ok("America/New_York") && !timezone_ok("../etc") && !timezone_ok("/UTC"));
        assert!(
            device_ok("/dev/sda")
                && device_ok("/dev/nvme0n1p2")
                && !device_ok("/dev/")
                && !device_ok("sda")
        );
        assert!(!device_ok("/dev/sda; rm -rf /") && !device_ok("/dev/../etc"));
        assert_eq!(xkb_layout("de-latin1"), "de");
        assert_eq!(xkb_layout("uk"), "gb");
        assert_eq!(xkb_layout("us"), "us");
    }

    #[test]
    fn language_brings_keyboard_and_timezone() {
        let mut answers = Answers::default();
        answers.set_language("de_DE.UTF-8");
        assert_eq!(
            (answers.keyboard.as_str(), answers.timezone.as_str()),
            ("de", "Europe/Berlin")
        );
        answers.set_language("fr_FR.UTF-8");
        assert_eq!(answers.timezone, "Europe/Berlin", "a chosen timezone stays");
    }

    #[test]
    fn incomplete_answers_write_nothing() {
        let problems = Answers::default().batch_file().unwrap_err();
        assert!(problems.iter().any(|p| p.contains("disk")));
        assert!(problems.iter().any(|p| p.contains("password")));
        let mut existing = complete();
        existing.disk_mode = DiskMode::Existing;
        assert!(existing.batch_file().is_err());
    }

    /// bash reads back exactly what was written, even for awkward values.
    #[test]
    fn bash_reads_the_batch_file_back() {
        let mut answers = complete();
        answers.language_label = "it's \"odd\" $(touch /tmp/x) `id` \\ ;".into();
        answers.gaming = Gaming::Console;
        let file = answers.batch_file().unwrap();
        let script = format!(
            "{file}\nprintf '%s\\n' \"$language_label\" \"$disk\" \"$gaming_gamescope\" \"$gaming_autostart\" \"$user_password_hash\""
        );
        let out = Command::new("bash").args(["-c", &script]).output().unwrap();
        let printed = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            printed,
            format!(
                "{}\n/dev/nvme0n1\nyes\nno\n$6$salt$hash\n",
                answers.language_label
            )
        );
    }

    #[test]
    fn existing_partition_mode_names_both_partitions() {
        let mut answers = complete();
        answers.disk_mode = DiskMode::Existing;
        answers.target_partition = "/dev/nvme0n1p3".into();
        answers.target_esp = "/dev/nvme0n1p1".into();
        let file = answers.batch_file().unwrap();
        assert!(file.contains("install_disk_mode='existing'\n"));
        assert!(file.contains("target_partition='/dev/nvme0n1p3'\n"));
        assert!(file.contains("target_esp='/dev/nvme0n1p1'\n"));
        assert!(answers
            .erase_warning()
            .contains("/dev/nvme0n1p3 will be erased"));
    }
}
