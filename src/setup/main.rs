//! abora-installer-gui: the Abora OS graphical installer (GTK4 + libadwaita).
//!
//! It asks the same questions as the TUI, one page each, and keeps the
//! answers when you go back. "Install" writes them to a batch file and runs
//! the install engine on it (`abora-installer.sh --batch FILE`), showing its
//! progress and log. If the install fails, the answers stay: try again,
//! change something, or open a terminal.
//!
//! For trying it out without touching a disk:
//!   ABORA_SETUP_DRY_RUN=1          run a pretend engine instead of the real one
//!   ABORA_SETUP_DRY_RUN=fail       ... one that fails halfway
//!   ABORA_SETUP_FAKE_LSBLK=FILE    read the disks from saved `lsblk -J` output
//!                                  (this always means a dry run)
//!   ABORA_SETUP_PAGE=review        in a dry run, start on that page with sample answers
#![forbid(unsafe_code)]

mod pages;
mod run;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use abora_installer::answers::Answers;
use abora_installer::discover::{self, Disk};
use abora_installer::{desktops, live};

/// Everything the pages share.
pub struct Setup {
    pub window: adw::ApplicationWindow,
    pub nav: adw::NavigationView,
    pub toasts: adw::ToastOverlay,
    pub answers: RefCell<Answers>,
    pub disks: RefCell<Vec<Disk>>,
    pub timezones: Vec<String>,
    pub stable_branch: Option<String>,
    pub detected_gpu: String,
    pub dry_run: DryRun,
}

#[derive(Clone, Copy, PartialEq)]
pub enum DryRun {
    No,
    Works,
    Fails,
}

pub type Shared = Rc<Setup>;

impl Setup {
    pub fn toast(&self, message: &str) {
        self.toasts.add_toast(adw::Toast::new(message));
    }

    /// Read the disks again (after plugging one in or editing partitions).
    pub fn rescan_disks(&self) {
        let disks = match std::env::var("ABORA_SETUP_FAKE_LSBLK") {
            Ok(file) => discover::parse(&std::fs::read_to_string(file).unwrap_or_default()),
            Err(_) => discover::disks(),
        };
        *self.disks.borrow_mut() = disks;
    }
}

fn dry_run_mode() -> DryRun {
    match std::env::var("ABORA_SETUP_DRY_RUN")
        .unwrap_or_default()
        .as_str()
    {
        "fail" => DryRun::Fails,
        "" | "0" | "no" => {
            if std::env::var_os("ABORA_SETUP_FAKE_LSBLK").is_some() {
                DryRun::Works
            } else {
                DryRun::No
            }
        }
        _ => DryRun::Works,
    }
}

fn build(app: &adw::Application) {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Install Abora OS")
        .default_width(880)
        .default_height(680)
        .build();
    let nav = adw::NavigationView::new();
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&nav));
    window.set_content(Some(&toasts));

    let detected_gpu = live::detect_gpu();
    let mut answers = Answers {
        desktop: desktops::recommended(),
        gpu: detected_gpu.clone(),
        ..Answers::default()
    };
    if let Some(zone) = live::detect_timezone() {
        answers.timezone = zone;
    }
    if let Some(keymap) = live::detect_keymap() {
        answers.keyboard = keymap;
    }

    let setup: Shared = Rc::new(Setup {
        window: window.clone(),
        nav: nav.clone(),
        toasts,
        answers: RefCell::new(answers),
        disks: RefCell::new(Vec::new()),
        timezones: live::timezones(),
        stable_branch: live::stable_nixos_branch(),
        detected_gpu,
        dry_run: dry_run_mode(),
    });
    setup.rescan_disks();
    nav.push(&pages::welcome(&setup));
    pages::jump_for_dry_run(&setup);
    window.present();
}

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("org.abora.Installer")
        .build();
    app.connect_activate(build);
    // The installer takes no arguments of its own; don't let GTK read them.
    app.run_with_args::<&str>(&[])
}
