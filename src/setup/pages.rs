//! The installer's pages, in order. Each `fn` builds one page; its Continue
//! button checks the page and builds the next one, so going back and
//! changing an answer always shows up on the pages after it.

use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use abora_installer::answers::{self, DiskMode, Gaming, NixosRelease};
use abora_installer::{desktops, live, progress};

use crate::run::{self, Event};
use crate::{DryRun, Shared};

// ── Building blocks ───────────────────────────────────────────────────────────

/// A page: a header bar (with a Terminal button), the content, and a
/// Continue button at the bottom that runs `next` when pressed.
fn page(
    setup: &Shared,
    title: &str,
    tag: &str,
    content: &impl IsA<gtk::Widget>,
    next_label: &str,
    next: impl Fn() + 'static,
) -> adw::NavigationPage {
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header(setup));
    toolbar.set_content(Some(content));

    let next_button = gtk::Button::builder()
        .label(next_label)
        .css_classes(["suggested-action", "pill"])
        .halign(gtk::Align::Center)
        .margin_top(12)
        .margin_bottom(18)
        .build();
    next_button.connect_clicked(move |_| next());
    toolbar.add_bottom_bar(&next_button);

    adw::NavigationPage::builder()
        .title(title)
        .tag(tag)
        .child(&toolbar)
        .build()
}

/// The header bar every page has: a Terminal button on the right, so a
/// terminal is always one click away.
fn header(setup: &Shared) -> adw::HeaderBar {
    let bar = adw::HeaderBar::new();
    let terminal = gtk::Button::builder()
        .icon_name("utilities-terminal-symbolic")
        .tooltip_text("Open a terminal")
        .build();
    let setup = setup.clone();
    terminal.connect_clicked(move |_| {
        if let Err(problem) = run::open_terminal(None) {
            setup.toast(&problem);
        }
    });
    bar.pack_end(&terminal);
    bar
}

fn group(title: &str, description: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title(title);
    if !description.is_empty() {
        group.set_description(Some(description));
    }
    group
}

/// A row with a radio button in front. `first` is the group's first radio, or
/// None for the first row itself.
fn choice_row(
    title: &str,
    subtitle: &str,
    first: Option<&gtk::CheckButton>,
    active: bool,
) -> (adw::ActionRow, gtk::CheckButton) {
    let check = gtk::CheckButton::new();
    if let Some(first) = first {
        check.set_group(Some(first));
    }
    check.set_active(active);
    let row = adw::ActionRow::builder()
        .title(title)
        .activatable(true)
        .use_markup(false)
        .build();
    if !subtitle.is_empty() {
        row.set_subtitle(subtitle);
    }
    row.add_prefix(&check);
    row.set_activatable_widget(Some(&check));
    (row, check)
}

/// A list of choices as radio rows; `on_pick` gets the chosen index.
fn choices(
    group: &adw::PreferencesGroup,
    options: &[(String, String)],
    selected: usize,
    on_pick: impl Fn(usize) + 'static,
) {
    let on_pick = std::rc::Rc::new(on_pick);
    let mut first: Option<gtk::CheckButton> = None;
    for (index, (title, subtitle)) in options.iter().enumerate() {
        let (row, check) = choice_row(title, subtitle, first.as_ref(), index == selected);
        let on_pick = on_pick.clone();
        check.connect_toggled(move |check| {
            if check.is_active() {
                on_pick(index);
            }
        });
        group.add(&row);
        if first.is_none() {
            first = Some(check);
        }
    }
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

// ── 1. Welcome ────────────────────────────────────────────────────────────────

pub fn welcome(setup: &Shared) -> adw::NavigationPage {
    let mut description = String::from(
        "Pick the disk, your account and a desktop. Nothing on your disks changes until you confirm on the last page.",
    );
    if setup.dry_run != DryRun::No {
        description.push_str(
            "\n\nDRY RUN: no disk will be touched, and a pretend installer runs instead.",
        );
    }
    let status = adw::StatusPage::builder()
        .icon_name("system-software-install-symbolic")
        .title("Install Abora OS")
        .description(description)
        .build();
    let setup_next = setup.clone();
    page(setup, "Welcome", "welcome", &status, "Start", move || {
        setup_next.nav.push(&network(&setup_next));
    })
}

type PageBuilder = fn(&Shared) -> adw::NavigationPage;

/// For trying the installer in a dry run: walk forward to the page named by
/// ABORA_SETUP_PAGE (disk, user, ..., review, installing), with sample
/// answers. Does nothing outside a dry run.
pub fn jump_for_dry_run(setup: &Shared) {
    if setup.dry_run == DryRun::No {
        return;
    }
    let Ok(target) = std::env::var("ABORA_SETUP_PAGE") else {
        return;
    };
    {
        let mut answers = setup.answers.borrow_mut();
        answers.username = "sam".into();
        answers.password_hash = "$6$dryrun$notarealhash".into();
    }
    let builders: [(&str, PageBuilder); 9] = [
        ("network", network),
        ("disk", disk),
        ("user", user),
        ("region", region),
        ("style", style),
        ("desktop", desktop),
        ("graphics", graphics),
        ("gaming", gaming),
        ("review", review),
    ];
    let known = target == "installing" || builders.iter().any(|(name, _)| *name == target);
    if !known {
        return;
    }
    for (name, build) in builders {
        setup.nav.push(&build(setup));
        if name == target {
            return;
        }
    }
    if target == "installing" {
        start_install(setup);
    }
}

// ── 2. Network ────────────────────────────────────────────────────────────────

fn network(setup: &Shared) -> adw::NavigationPage {
    let connected = live::network_connected();
    let status = adw::StatusPage::builder()
        .icon_name(if connected { "network-wireless-symbolic" } else { "network-offline-symbolic" })
        .title(if connected { "Connected" } else { "Not connected" })
        .description(if connected {
            "The installer can download what it needs."
        } else {
            "Connect to the internet to install. Without it, the install only works if this ISO already has every package it needs."
        })
        .build();

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    buttons.set_halign(gtk::Align::Center);
    let settings = gtk::Button::builder()
        .label("Network settings")
        .css_classes(["pill"])
        .build();
    let again = gtk::Button::builder()
        .label("Check again")
        .css_classes(["pill"])
        .build();
    buttons.append(&settings);
    buttons.append(&again);
    status.set_child(Some(&buttons));
    {
        let setup = setup.clone();
        settings.connect_clicked(move |_| {
            if let Err(problem) = run::open_network_settings() {
                setup.toast(&problem);
            }
        });
    }
    {
        let setup = setup.clone();
        again.connect_clicked(move |_| {
            // Show the page again with what the network says now.
            setup.nav.pop();
            setup.nav.push(&network(&setup));
        });
    }

    let setup_next = setup.clone();
    let label = if connected {
        "Continue"
    } else {
        "Continue offline"
    };
    page(setup, "Network", "network", &status, label, move || {
        setup_next.answers.borrow_mut().offline = !connected;
        setup_next.nav.push(&disk(&setup_next));
    })
}

// ── 3. Disk ───────────────────────────────────────────────────────────────────

fn disk(setup: &Shared) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    let disks = setup.disks.borrow().clone();

    let disk_group = group(
        "Disk",
        "Where Abora OS goes. The USB stick you started from isn't listed.",
    );
    let rescan = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text("Look for disks again")
        .css_classes(["flat"])
        .build();
    disk_group.set_header_suffix(Some(&rescan));
    {
        let setup = setup.clone();
        rescan.connect_clicked(move |_| {
            setup.rescan_disks();
            setup.nav.pop();
            setup.nav.push(&disk(&setup));
        });
    }
    content.add(&disk_group);

    if disks.is_empty() {
        let row = adw::ActionRow::builder()
            .title("No disks found")
            .subtitle("Plug one in, or check it in a terminal (lsblk), then look again.")
            .build();
        disk_group.add(&row);
    }
    {
        let mut answers = setup.answers.borrow_mut();
        if !disks.iter().any(|d| d.path == answers.disk) {
            answers.disk = disks.first().map(|d| d.path.clone()).unwrap_or_default();
        }
    }
    let chosen = setup.answers.borrow().disk.clone();
    let options: Vec<(String, String)> = disks
        .iter()
        .map(|d| (format!("{}  {}", d.path, d.size), d.model.clone()))
        .collect();
    let selected = disks.iter().position(|d| d.path == chosen).unwrap_or(0);

    let mode_group = group("How to use it", "");
    content.add(&mode_group);
    let partition_group = group(
        "Partition",
        "The partition to format for Abora. The disk's EFI partition is reused as it is.",
    );
    content.add(&partition_group);

    // The mode and partition rows depend on the disk, so they're filled in
    // by this, now and whenever another disk is picked.
    let fill = {
        let setup = setup.clone();
        let mode_group = mode_group.clone();
        let partition_group = partition_group.clone();
        let disks = disks.clone();
        std::rc::Rc::new(move || {
            clear(&mode_group);
            clear(&partition_group);
            let answers = setup.answers.borrow().clone();
            let Some(current) = disks.iter().find(|d| d.path == answers.disk) else {
                partition_group.set_visible(false);
                return;
            };
            let can_reuse = current.esp.is_some() && !current.partitions.is_empty();
            let reuse_subtitle = if can_reuse {
                "Format one partition and keep everything else (for dual-boot)".to_string()
            } else if current.esp.is_none() {
                "Not possible here: this disk has no EFI partition to reuse".to_string()
            } else {
                "Not possible here: no free partition (they are in use, or there are none)"
                    .to_string()
            };
            let existing = answers.disk_mode == DiskMode::Existing && can_reuse;
            let (erase_row, erase_check) = choice_row(
                "Erase the whole disk",
                "Delete everything on it and use all of it",
                None,
                !existing,
            );
            let (reuse_row, reuse_check) = choice_row(
                "Use an existing partition",
                &reuse_subtitle,
                Some(&erase_check),
                existing,
            );
            reuse_row.set_sensitive(can_reuse);
            mode_group.add(&erase_row);
            mode_group.add(&reuse_row);

            let edit = adw::ActionRow::builder()
                .title("Edit partitions…")
                .subtitle("Create, resize or delete partitions first, then look again")
                .activatable(true)
                .build();
            edit.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            {
                let setup = setup.clone();
                edit.connect_activated(move |_| {
                    if let Err(problem) = run::open_partition_editor() {
                        setup.toast(&problem);
                    }
                });
            }
            mode_group.add(&edit);

            {
                let setup = setup.clone();
                erase_check.connect_toggled(move |check| {
                    if check.is_active() {
                        setup.answers.borrow_mut().disk_mode = DiskMode::Erase;
                    }
                });
            }
            let partition_group_for_toggle = partition_group.clone();
            {
                let setup = setup.clone();
                reuse_check.connect_toggled(move |check| {
                    partition_group_for_toggle.set_visible(check.is_active());
                    if check.is_active() {
                        setup.answers.borrow_mut().disk_mode = DiskMode::Existing;
                    }
                });
            }

            // The partitions to choose from.
            partition_group.set_visible(existing);
            {
                let mut answers = setup.answers.borrow_mut();
                answers.target_esp = current.esp.clone().unwrap_or_default();
                if !current
                    .partitions
                    .iter()
                    .any(|p| p.path == answers.target_partition)
                {
                    answers.target_partition = current
                        .partitions
                        .first()
                        .map(|p| p.path.clone())
                        .unwrap_or_default();
                }
            }
            let chosen_partition = setup.answers.borrow().target_partition.clone();
            let options: Vec<(String, String)> = current
                .partitions
                .iter()
                .map(|p| (p.path.clone(), p.description.clone()))
                .collect();
            let selected = current
                .partitions
                .iter()
                .position(|p| p.path == chosen_partition)
                .unwrap_or(0);
            let partitions = current.partitions.clone();
            let setup = setup.clone();
            choices(&partition_group, &options, selected, move |index| {
                setup.answers.borrow_mut().target_partition = partitions[index].path.clone();
            });
        })
    };

    {
        let setup = setup.clone();
        let disks = disks.clone();
        let fill = fill.clone();
        choices(&disk_group, &options, selected, move |index| {
            setup.answers.borrow_mut().disk = disks[index].path.clone();
            fill();
        });
    }
    fill();

    let setup_next = setup.clone();
    page(setup, "Disk", "disk", &content, "Continue", move || {
        let answers = setup_next.answers.borrow().clone();
        if !answers::device_ok(&answers.disk) {
            setup_next.toast("Choose a disk first.");
            return;
        }
        if answers.disk_mode == DiskMode::Existing && !answers::device_ok(&answers.target_partition)
        {
            setup_next.toast("Choose the partition to install on.");
            return;
        }
        setup_next.nav.push(&user(&setup_next));
    })
}

/// Remove every row of a group (a group has no `remove_all`).
fn clear(group: &adw::PreferencesGroup) {
    let mut rows = Vec::new();
    let mut found = Vec::new();
    collect_rows(group.upcast_ref(), &mut found);
    for row in found {
        rows.push(row);
    }
    for row in rows {
        group.remove(&row);
    }
}

fn collect_rows(widget: &gtk::Widget, found: &mut Vec<gtk::Widget>) {
    let mut child = widget.first_child();
    while let Some(current) = child {
        if current.is::<adw::PreferencesRow>() {
            found.push(current.clone());
        } else {
            collect_rows(&current, found);
        }
        child = current.next_sibling();
    }
}

// ── 4. User ───────────────────────────────────────────────────────────────────

fn user(setup: &Shared) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    let answers = setup.answers.borrow().clone();

    let account = group(
        "Your account",
        "You use this password to log in, and for administrator tasks.",
    );
    let username = adw::EntryRow::builder()
        .title("Username")
        .text(&answers.username)
        .build();
    let password = adw::PasswordEntryRow::builder().title("Password").build();
    let confirm = adw::PasswordEntryRow::builder()
        .title("Password again")
        .build();
    account.add(&username);
    account.add(&password);
    account.add(&confirm);
    content.add(&account);

    let computer = group("This computer", "");
    let hostname = adw::EntryRow::builder()
        .title("Computer name")
        .text(&answers.hostname)
        .build();
    computer.add(&hostname);
    content.add(&computer);

    // Mark a field red while what's in it can't be used.
    let mark = |row: &adw::EntryRow, problem: Option<&str>| {
        if problem.is_some() {
            row.add_css_class("error");
        } else {
            row.remove_css_class("error");
        }
        row.set_tooltip_text(problem);
    };
    username.connect_changed(move |row| mark(row, answers::username_problem(&row.text())));
    hostname.connect_changed(move |row| mark(row, answers::hostname_problem(&row.text())));

    let setup_next = setup.clone();
    page(setup, "User", "user", &content, "Continue", move || {
        let name = username.text().to_string();
        let host = hostname.text().to_string();
        if let Some(problem) = answers::username_problem(&name) {
            setup_next.toast(problem);
            return;
        }
        if let Some(problem) = answers::hostname_problem(&host) {
            setup_next.toast(problem);
            return;
        }
        let first = password.text().to_string();
        let have_hash = setup_next.answers.borrow().password_hash.starts_with("$6$");
        // Coming back to this page: an empty password keeps the one set before.
        if !(first.is_empty() && have_hash) {
            if first.is_empty() {
                setup_next.toast("Choose a password.");
                return;
            }
            if first != confirm.text().as_str() {
                setup_next.toast("The two passwords are different.");
                return;
            }
            let Some(hash) = live::hash_password(&first) else {
                setup_next.toast("Couldn't hash the password (no openssl or mkpasswd).");
                return;
            };
            setup_next.answers.borrow_mut().password_hash = hash;
            password.set_text("");
            confirm.set_text("");
        }
        {
            let mut answers = setup_next.answers.borrow_mut();
            answers.username = name;
            answers.hostname = host;
        }
        setup_next.nav.push(&region(&setup_next));
    })
}

// ── 5. Region ─────────────────────────────────────────────────────────────────

fn string_combo(title: &str, items: &[String], selected: usize, searchable: bool) -> adw::ComboRow {
    let refs: Vec<&str> = items.iter().map(String::as_str).collect();
    let model = gtk::StringList::new(&refs);
    let combo = adw::ComboRow::builder()
        .title(title)
        .model(&model)
        .selected(selected as u32)
        .build();
    if searchable {
        combo.set_enable_search(true);
        combo.set_expression(Some(gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            None::<&gtk::Expression>,
            "string",
        )));
    }
    combo
}

fn region(setup: &Shared) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    let answers = setup.answers.borrow().clone();
    let region_group = group("Language and region", "");
    content.add(&region_group);

    let labels: Vec<String> = answers::LANGUAGES
        .iter()
        .map(|(locale, label, _, _)| format!("{label}  ({locale})"))
        .collect();
    let language_index = answers::LANGUAGES
        .iter()
        .position(|entry| entry.0 == answers.locale)
        .unwrap_or(0);
    let language = string_combo("Language", &labels, language_index, false);
    let zone_index = setup
        .timezones
        .iter()
        .position(|z| *z == answers.timezone)
        .unwrap_or(0);
    let timezone = string_combo("Timezone", &setup.timezones, zone_index, true);
    let keyboard = adw::EntryRow::builder()
        .title("Keyboard layout (us, uk, de-latin1, fr…)")
        .text(&answers.keyboard)
        .build();
    region_group.add(&language);
    region_group.add(&timezone);
    region_group.add(&keyboard);

    // A new language brings its keyboard and (if none was picked) its timezone.
    {
        let setup = setup.clone();
        let timezone = timezone.clone();
        let keyboard = keyboard.clone();
        language.connect_selected_notify(move |combo| {
            let locale = answers::LANGUAGES[combo.selected() as usize].0;
            let mut answers = setup.answers.borrow_mut();
            answers.set_language(locale);
            keyboard.set_text(&answers.keyboard);
            if let Some(index) = setup.timezones.iter().position(|z| *z == answers.timezone) {
                timezone.set_selected(index as u32);
            }
        });
    }

    let setup_next = setup.clone();
    page(setup, "Region", "region", &content, "Continue", move || {
        let keymap = keyboard.text().trim().to_string();
        if !answers::keymap_ok(&keymap) {
            setup_next.toast("Type a keyboard layout like us, uk, de-latin1 or fr.");
            return;
        }
        let zone = setup_next
            .timezones
            .get(timezone.selected() as usize)
            .cloned()
            .unwrap_or_else(|| "UTC".into());
        {
            let mut answers = setup_next.answers.borrow_mut();
            let locale = answers::LANGUAGES[language.selected() as usize].0;
            if answers.locale != locale {
                answers.set_language(locale);
            }
            answers.keyboard = keymap;
            answers.timezone = zone;
        }
        setup_next.nav.push(&style(&setup_next));
    })
}

// ── 6. Install style and NixOS release ────────────────────────────────────────

fn style(setup: &Shared) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    let answers = setup.answers.borrow().clone();

    let style_group = group("How much to install", "");
    content.add(&style_group);
    let setup_style = setup.clone();
    choices(
        &style_group,
        &pairs(&[
            (
                "Standard",
                "Recommended: Zen browser, Flatpak, the Welcome and Settings apps, wallpapers",
            ),
            (
                "Minimal",
                "A light desktop and Abora's commands only: no browser, no Flatpak, one wallpaper",
            ),
        ]),
        if answers.minimal { 1 } else { 0 },
        move |index| {
            let mut answers = setup_style.answers.borrow_mut();
            let was_minimal = answers.minimal;
            answers.minimal = index == 1;
            // A minimal install suggests a light desktop.
            if answers.minimal
                && !was_minimal
                && !desktops::LIGHT.contains(&answers.desktop.as_str())
            {
                answers.desktop = "xfce".into();
            } else if !answers.minimal && was_minimal {
                answers.desktop = desktops::recommended();
            }
        },
    );

    match &setup.stable_branch {
        Some(stable) => {
            let nixos_group = group(
                "NixOS release",
                "Which package set this system follows. Switch later with: anix nixos",
            );
            content.add(&nixos_group);
            let version = stable.trim_start_matches("nixos-").to_string();
            let setup_nixos = setup.clone();
            choices(
                &nixos_group,
                &[
                    (
                        "Unstable (rolling)".into(),
                        "Newest software and desktops. The ISO carries it, so it installs offline"
                            .into(),
                    ),
                    (
                        format!("Stable {version}"),
                        "Steadier: security and bug fixes only. Needs internet while installing"
                            .into(),
                    ),
                ],
                if answers.nixos == NixosRelease::Stable {
                    1
                } else {
                    0
                },
                move |index| {
                    setup_nixos.answers.borrow_mut().nixos = if index == 1 {
                        NixosRelease::Stable
                    } else {
                        NixosRelease::Unstable
                    };
                },
            );
        }
        None => setup.answers.borrow_mut().nixos = NixosRelease::Unstable,
    }

    let setup_next = setup.clone();
    page(
        setup,
        "Install style",
        "style",
        &content,
        "Continue",
        move || {
            setup_next.nav.push(&desktop(&setup_next));
        },
    )
}

// ── 7. Desktop ────────────────────────────────────────────────────────────────

fn desktop(setup: &Shared) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    let answers = setup.answers.borrow().clone();
    let recommended = desktops::recommended();

    // The recommended (or, for a minimal install, the light) desktops first.
    let mut order: Vec<&str> = Vec::new();
    if answers.minimal {
        order.extend(desktops::LIGHT);
    } else {
        order.push(recommended.as_str());
    }
    for id in desktops::ordered() {
        if !order.contains(&id) {
            order.push(id);
        }
    }
    let options: Vec<(String, String)> = order
        .iter()
        .map(|id| {
            let note = if *id == recommended && !answers.minimal {
                "Recommended for this ISO"
            } else if desktops::TILING.contains(id) {
                "Tiling window manager"
            } else if *id == "none" {
                "A console only"
            } else {
                ""
            };
            (desktops::label(id), note.to_string())
        })
        .collect();
    let selected = order
        .iter()
        .position(|id| *id == answers.desktop)
        .unwrap_or(0);
    let desktop_group = group("Desktop", "You can install more desktops later.");
    content.add(&desktop_group);
    let ids: Vec<String> = order.iter().map(|id| id.to_string()).collect();
    let setup_pick = setup.clone();
    choices(&desktop_group, &options, selected, move |index| {
        setup_pick.answers.borrow_mut().desktop = ids[index].clone();
    });
    // The first choice is the default when nothing was picked yet.
    if !order.contains(&answers.desktop.as_str()) {
        setup.answers.borrow_mut().desktop = order[0].to_string();
    }

    let setup_next = setup.clone();
    page(
        setup,
        "Desktop",
        "desktop",
        &content,
        "Continue",
        move || {
            setup_next.nav.push(&graphics(&setup_next));
        },
    )
}

// ── 8. Graphics driver ────────────────────────────────────────────────────────

fn graphics(setup: &Shared) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    let detected = setup.detected_gpu.clone();
    let current = setup.answers.borrow().gpu.clone();
    let (description, options): (&str, Vec<(&str, &str, &str)>) = match detected.as_str() {
        "nouveau" => (
            "An NVIDIA graphics card was found.",
            vec![
                (
                    "nouveau",
                    "Open-source (nouveau)",
                    "Recommended: works out of the box, no license to accept",
                ),
                (
                    "nvidia",
                    "Proprietary (nvidia)",
                    "Best performance and features on most NVIDIA cards",
                ),
                (
                    "nvidia-open",
                    "NVIDIA open kernel modules",
                    "For Turing (2018) and newer cards only",
                ),
            ],
        ),
        "amdgpu" => (
            "An AMD graphics card was found; the open-source amdgpu driver is used.",
            vec![("amdgpu", "AMD (amdgpu)", "")],
        ),
        "intel" => (
            "Intel graphics were found; the open-source Intel driver is used.",
            vec![("intel", "Intel", "")],
        ),
        _ => (
            "No graphics card was recognised. Pick one, or let NixOS choose.",
            vec![
                ("none", "Let NixOS choose", "The kernel's default driver"),
                ("nouveau", "NVIDIA (nouveau, open-source)", ""),
                ("nvidia", "NVIDIA (proprietary)", ""),
                ("nvidia-open", "NVIDIA (open kernel modules)", ""),
                ("amdgpu", "AMD (amdgpu)", ""),
                ("intel", "Intel", ""),
            ],
        ),
    };
    let gpu_group = group("Graphics driver", description);
    content.add(&gpu_group);
    let ids: Vec<String> = options.iter().map(|(id, _, _)| id.to_string()).collect();
    let selected = ids.iter().position(|id| *id == current).unwrap_or(0);
    setup.answers.borrow_mut().gpu = ids[selected].clone();
    let rows: Vec<(String, String)> = options
        .iter()
        .map(|(_, title, note)| (title.to_string(), note.to_string()))
        .collect();
    let setup_pick = setup.clone();
    choices(&gpu_group, &rows, selected, move |index| {
        setup_pick.answers.borrow_mut().gpu = ids[index].clone();
    });

    let setup_next = setup.clone();
    page(
        setup,
        "Graphics",
        "graphics",
        &content,
        "Continue",
        move || {
            setup_next.nav.push(&gaming(&setup_next));
        },
    )
}

// ── 9. Gaming ─────────────────────────────────────────────────────────────────

fn gaming(setup: &Shared) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    let gaming_group = group("Gaming", "Optional, with any desktop. Skipping keeps the install smaller and faster; add it later with anix.");
    content.add(&gaming_group);
    let all = [
        Gaming::Off,
        Gaming::Desktop,
        Gaming::DesktopBigPicture,
        Gaming::Console,
    ];
    let current = setup.answers.borrow().gaming;
    let selected = all.iter().position(|g| *g == current).unwrap_or(0);
    let setup_pick = setup.clone();
    choices(
        &gaming_group,
        &pairs(&[
            ("No gaming setup", "The smallest install"),
            (
                "Desktop gaming",
                "Steam, 32-bit graphics, GameMode, MangoHud, Vulkan tools",
            ),
            (
                "Desktop gaming + Big Picture",
                "Also a controller-friendly Steam launcher",
            ),
            (
                "Big Picture console mode",
                "Also a Gamescope login session for TV and controller use",
            ),
        ]),
        selected,
        move |index| setup_pick.answers.borrow_mut().gaming = all[index],
    );

    let setup_next = setup.clone();
    page(setup, "Gaming", "gaming", &content, "Continue", move || {
        setup_next.nav.push(&review(&setup_next));
    })
}

// ── 10. Review ────────────────────────────────────────────────────────────────

fn review(setup: &Shared) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    let answers = setup.answers.borrow().clone();

    let warning = group("", "");
    let banner = adw::ActionRow::builder()
        .title(answers.erase_warning())
        .use_markup(false)
        .css_classes(["error"])
        .build();
    banner.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    warning.add(&banner);
    content.add(&warning);

    let summary = group("Your choices", "Go back to change any of them.");
    for (what, choice) in answers.summary() {
        let row = adw::ActionRow::builder()
            .title(what)
            .subtitle(choice)
            .use_markup(false)
            .css_classes(["property"])
            .build();
        summary.add(&row);
    }
    content.add(&summary);

    let setup_next = setup.clone();
    page(
        setup,
        "Review",
        "review",
        &content,
        "Install…",
        move || {
            let answers = setup_next.answers.borrow().clone();
            let problems = answers.problems();
            if let Some(first) = problems.first() {
                setup_next.toast(first);
                return;
            }
            let target = match answers.disk_mode {
                DiskMode::Erase => answers.disk.clone(),
                DiskMode::Existing => answers.target_partition.clone(),
            };
            let dialog = adw::AlertDialog::new(
                Some(&format!("Erase {target} and install?")),
                Some(&answers.erase_warning()),
            );
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("install", "Erase and install");
            dialog.set_response_appearance("install", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");
            let setup_install = setup_next.clone();
            dialog.connect_response(None, move |_, response| {
                if response == "install" {
                    start_install(&setup_install);
                }
            });
            dialog.present(Some(&setup_next.window));
        },
    )
}

// ── 11. Installing, then done or failed ───────────────────────────────────────

fn start_install(setup: &Shared) {
    let answers = setup.answers.borrow().clone();
    let text = match answers.batch_file() {
        Ok(text) => text,
        Err(problems) => {
            setup.toast(&problems.join(" "));
            return;
        }
    };
    let batch = match run::write_batch_file(&text) {
        Ok(path) => path,
        Err(problem) => {
            setup.toast(&problem);
            return;
        }
    };
    let events = match run::start_install(&batch, setup.dry_run) {
        Ok(events) => events,
        Err(problem) => {
            setup.toast(&problem);
            return;
        }
    };

    // Top to bottom: the bar, the step running now, the steps done so far,
    // and the engine's full output, closed unless you open Details.
    let bar = gtk::ProgressBar::builder()
        .show_text(true)
        .text("Starting")
        .build();
    let spinner = gtk::Spinner::builder().spinning(true).build();
    let now = gtk::Label::builder()
        .label("Starting")
        .xalign(0.0)
        .wrap(true)
        .hexpand(true)
        .build();
    let now_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    now_row.append(&spinner);
    now_row.append(&now);

    let steps = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .valign(gtk::Align::Start)
        .build();
    let steps_scroller = gtk::ScrolledWindow::builder()
        .child(&steps)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();

    let output = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(12)
        .right_margin(12)
        .top_margin(8)
        .bottom_margin(8)
        .build();
    let output_scroller = gtk::ScrolledWindow::builder()
        .child(&output)
        .min_content_height(220)
        .build();
    output_scroller.add_css_class("card");
    let details = gtk::Expander::builder()
        .label("Details")
        .child(&output_scroller)
        .build();

    let column = gtk::Box::new(gtk::Orientation::Vertical, 18);
    column.set_margin_top(24);
    column.set_margin_bottom(24);
    column.set_margin_start(24);
    column.set_margin_end(24);
    let heading = gtk::Label::builder()
        .label("Installing Abora OS")
        .css_classes(["title-1"])
        .build();
    let note = gtk::Label::builder()
        .label("This takes a while. Keep the computer plugged in.")
        .css_classes(["dim-label"])
        .wrap(true)
        .build();
    column.append(&heading);
    column.append(&note);
    column.append(&bar);
    column.append(&now_row);
    column.append(&steps_scroller);
    column.append(&details);
    let clamp = adw::Clamp::builder().maximum_size(720).child(&column).build();

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header(setup));
    toolbar.set_content(Some(&clamp));
    let installing = adw::NavigationPage::builder()
        .title("Installing")
        .tag("installing")
        .child(&toolbar)
        .build();
    installing.set_can_pop(false);
    setup.nav.push(&installing);

    let buffer = output.buffer();
    let setup = setup.clone();
    let mut last_lines: Vec<String> = Vec::new();
    glib::timeout_add_local(Duration::from_millis(150), move || loop {
        match events.try_recv() {
            Ok(Event::Line(line)) => {
                let plain = progress::plain(&line);
                match progress::classify(&line) {
                    progress::Line::Progress(percent, stage) => {
                        bar.set_fraction(f64::from(percent) / 100.0);
                        bar.set_text(Some(&format!("{percent}%  {stage}")));
                    }
                    progress::Line::Step(step) => now.set_label(&step),
                    progress::Line::Done(text) => add_step(&steps, "object-select-symbolic", &text),
                    progress::Line::Warning(text) => {
                        add_step(&steps, "dialog-warning-symbolic", &text)
                    }
                    progress::Line::Error(text) => add_step(&steps, "dialog-error-symbolic", &text),
                    progress::Line::Other => {}
                }
                // The details get every line except the progress bars.
                if progress::parse(&line).is_none() {
                    let mut end = buffer.end_iter();
                    buffer.insert(&mut end, &format!("{plain}\n"));
                    if details.is_expanded() {
                        let mark = buffer.create_mark(None, &buffer.end_iter(), false);
                        output.scroll_mark_onscreen(&mark);
                        buffer.delete_mark(&mark);
                    }
                }
                last_lines.push(plain);
                if last_lines.len() > 40 {
                    last_lines.remove(0);
                }
            }
            Ok(Event::Finished(code)) => {
                spinner.set_spinning(false);
                let next = if code == 0 {
                    done(&setup)
                } else {
                    failed(&setup, code, &last_lines.join("\n"))
                };
                setup.nav.push(&next);
                return glib::ControlFlow::Break;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                spinner.set_spinning(false);
                setup.nav.push(&failed(&setup, 1, &last_lines.join("\n")));
                return glib::ControlFlow::Break;
            }
        }
    });
}

/// One finished step (or warning, or error) on the progress page, newest
/// last, and scrolled into view.
fn add_step(steps: &gtk::ListBox, icon: &str, text: &str) {
    let row = adw::ActionRow::builder().title(glib::markup_escape_text(text)).build();
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    steps.append(&row);
    if let Some(scroller) = steps.ancestor(gtk::ScrolledWindow::static_type()) {
        if let Ok(scroller) = scroller.downcast::<gtk::ScrolledWindow>() {
            let adjustment = scroller.vadjustment();
            glib::idle_add_local_once(move || adjustment.set_value(adjustment.upper()));
        }
    }
}

fn done(setup: &Shared) -> adw::NavigationPage {
    let status = adw::StatusPage::builder()
        // Not emblem-ok-symbolic: Adwaita 50 no longer has it.
        .icon_name("object-select-symbolic")
        .title("Abora OS is installed")
        .description(
            "Restart to start using it. Remove the USB stick when the screen goes dark.",
        )
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header(setup));
    toolbar.set_content(Some(&status));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    buttons.set_halign(gtk::Align::Center);
    buttons.set_margin_bottom(18);
    let stay = gtk::Button::builder()
        .label("Close")
        .css_classes(["pill"])
        .build();
    let restart = gtk::Button::builder()
        .label("Restart now")
        .css_classes(["suggested-action", "pill"])
        .build();
    buttons.append(&stay);
    buttons.append(&restart);
    toolbar.add_bottom_bar(&buttons);
    {
        let window = setup.window.clone();
        stay.connect_clicked(move |_| window.close());
    }
    {
        let setup = setup.clone();
        restart.connect_clicked(move |_| {
            if setup.dry_run != DryRun::No {
                setup.toast("Dry run: not restarting.");
            } else if let Err(problem) = run::reboot() {
                setup.toast(&problem);
            }
        });
    }
    let page = adw::NavigationPage::builder()
        .title("Done")
        .tag("done")
        .child(&toolbar)
        .build();
    page.set_can_pop(false);
    page
}

fn failed(setup: &Shared, code: i32, last_output: &str) -> adw::NavigationPage {
    let log = run::install_log_tail(60);
    let mut details = String::from(last_output);
    if !log.is_empty() {
        details.push_str("\n\n── /tmp/abora-install.log (last lines) ──\n");
        details.push_str(&log);
    }
    let text = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(12)
        .right_margin(12)
        .top_margin(8)
        .build();
    text.buffer().set_text(&details);
    // Open at the end, where the error is.
    {
        let text_view = text.clone();
        text.connect_map(move |_| {
            let text_view = text_view.clone();
            glib::idle_add_local_once(move || {
                let buffer = text_view.buffer();
                let mark = buffer.create_mark(None, &buffer.end_iter(), false);
                text_view.scroll_to_mark(&mark, 0.0, true, 0.0, 1.0);
                buffer.delete_mark(&mark);
            });
        });
    }
    let scroller = gtk::ScrolledWindow::builder()
        .child(&text)
        .min_content_height(260)
        .vexpand(true)
        .build();
    scroller.add_css_class("card");
    let status = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title("The install didn't finish")
        .description(format!(
            "The installer stopped (exit code {code}). Your answers are kept: try again, go back and change something, or look into it in a terminal. The full log is /tmp/abora-install.log."
        ))
        .child(&scroller)
        .build();

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header(setup));
    toolbar.set_content(Some(&status));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    buttons.set_halign(gtk::Align::Center);
    buttons.set_margin_bottom(18);
    let back = gtk::Button::builder()
        .label("Change answers")
        .css_classes(["pill"])
        .build();
    let log_button = gtk::Button::builder()
        .label("Open the log")
        .css_classes(["pill"])
        .build();
    let again = gtk::Button::builder()
        .label("Try again")
        .css_classes(["suggested-action", "pill"])
        .build();
    buttons.append(&back);
    buttons.append(&log_button);
    buttons.append(&again);
    toolbar.add_bottom_bar(&buttons);
    {
        let setup = setup.clone();
        back.connect_clicked(move |_| {
            // Back past the progress page, to the review.
            setup.nav.pop_to_tag("review");
        });
    }
    {
        let setup = setup.clone();
        log_button.connect_clicked(move |_| {
            if let Err(problem) =
                run::open_terminal(Some(&["less", "+G", "/tmp/abora-install.log"]))
            {
                setup.toast(&problem);
            }
        });
    }
    {
        let setup = setup.clone();
        again.connect_clicked(move |_| {
            setup.nav.pop_to_tag("review");
            start_install(&setup);
        });
    }
    let page = adw::NavigationPage::builder()
        .title("Install failed")
        .tag("failed")
        .child(&toolbar)
        .build();
    page.set_can_pop(false);
    page
}
