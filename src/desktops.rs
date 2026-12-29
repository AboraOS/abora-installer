//! The desktops Abora can install, from the main repo's
//! `scripts/config/abora-desktop-profiles.sh` (`abora_supported_desktop_profiles`
//! and `abora_sync_desktop_label`). Keep the two in step.

/// (id, label), in the Shell's order.
pub const DESKTOPS: [(&str, &str); 25] = [
    ("none", "No desktop"),
    ("gnome", "GNOME"),
    ("plasma", "Plasma"),
    ("hyprland", "Hyprland"),
    ("sway", "Sway"),
    ("xfce", "XFCE"),
    ("cinnamon", "Cinnamon"),
    ("mate", "MATE"),
    ("budgie", "Budgie"),
    ("lxqt", "LXQt"),
    ("pantheon", "Pantheon"),
    ("i3", "i3"),
    ("awesome", "AwesomeWM"),
    ("openbox", "Openbox"),
    ("niri", "Niri"),
    ("river", "River"),
    ("qtile", "Qtile"),
    ("bspwm", "BSPWM"),
    ("fluxbox", "Fluxbox"),
    ("icewm", "IceWM"),
    ("herbstluftwm", "Herbstluftwm"),
    ("cosmic", "COSMIC"),
    ("mangowm", "MangoWM"),
    ("lumina", "Lumina"),
    ("calide", "CaliDE (BETA)"),
];

/// Tiling window managers and minimal compositors (`abora_tiling_wm_profiles`).
pub const TILING: [&str; 13] = [
    "hyprland",
    "mangowm",
    "sway",
    "i3",
    "niri",
    "river",
    "bspwm",
    "qtile",
    "awesome",
    "herbstluftwm",
    "openbox",
    "fluxbox",
    "icewm",
];

/// The light desktops offered first for a minimal install (`minimal_desktop_profiles`).
pub const LIGHT: [&str; 9] = [
    "none", "icewm", "lxqt", "xfce", "lumina", "niri", "sway", "fluxbox", "openbox",
];

pub fn is_known(id: &str) -> bool {
    DESKTOPS.iter().any(|(known, _)| *known == id)
}

pub fn label(id: &str) -> String {
    match DESKTOPS.iter().find(|(known, _)| *known == id) {
        Some((_, label)) => label.to_string(),
        None => id.to_string(),
    }
}

/// The desktop this ISO was made for (ABORA_DEFAULT_DESKTOP, else ABORA_EDITION).
pub fn recommended() -> String {
    let wanted = std::env::var("ABORA_DEFAULT_DESKTOP")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| {
            std::env::var("ABORA_EDITION")
                .ok()
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_else(|| "cosmic".into());
    let wanted = if wanted == "kde" {
        "plasma".to_string()
    } else {
        wanted
    };
    if is_known(&wanted) {
        wanted
    } else {
        "cosmic".into()
    }
}

/// Every desktop, in the order to offer them: the tiling ones first on the
/// Hyprland and "other" editions, as the Shell installer does.
pub fn ordered() -> Vec<&'static str> {
    let edition = std::env::var("ABORA_EDITION").unwrap_or_default();
    let mut order: Vec<&str> = Vec::new();
    if edition == "hyprland" || edition == "other" {
        order.extend(TILING);
    }
    for (id, _) in DESKTOPS {
        if !order.contains(&id) {
            order.push(id);
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When the main repo is next to this one (or ABORA_OS_DIR names it),
    /// the list must match its Shell list exactly.
    #[test]
    fn matches_the_shell_list_when_available() {
        let dir = std::env::var("ABORA_OS_DIR").unwrap_or_else(|_| "../Abora-OS".into());
        let lib = format!("{dir}/scripts/config/abora-desktop-profiles.sh");
        if !std::path::Path::new(&lib).is_file() {
            return;
        }
        let script = format!(
            "source '{lib}'; for p in $(abora_supported_desktop_profiles); do abora_sync_desktop_label \"$p\"; printf '%s|%s\\n' \"$p\" \"$desktop_label\"; done; echo --; abora_tiling_wm_profiles"
        );
        let out = std::process::Command::new("bash")
            .args(["-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        let (desktops, tiling) = text.split_once("--\n").unwrap();
        let ours: Vec<String> = DESKTOPS
            .iter()
            .map(|(id, label)| format!("{id}|{label}"))
            .collect();
        assert_eq!(desktops.lines().collect::<Vec<_>>(), ours);
        assert_eq!(tiling.lines().collect::<Vec<_>>(), TILING.to_vec());
    }

    #[test]
    fn labels() {
        assert_eq!(label("calide"), "CaliDE (BETA)");
        assert!(is_known("cosmic") && !is_known("kde"));
    }
}
