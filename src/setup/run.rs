//! Starting things from the installer: the install engine (with its output
//! read on a thread and handed to the window), a terminal, the network tools.

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::thread;

use abora_installer::live;

use crate::DryRun;

pub enum Event {
    Line(String),
    Finished(i32),
}

/// The pretend engine for dry runs: the real engine's stages, a few seconds
/// each, and the batch file (with the password hash hidden) in its log.
const FAKE_ENGINE: &str = r#"
set -u
printf '[batch] Starting Abora OS installation (DRY RUN: no disk is touched)\n'
sed 's/^\(user_password_hash\|root_password_hash\)=.*/\1=<hidden>/' "$1"
step() { printf '  ████░░░░  %3d%%  %s\n' "$1" "$2"; sleep "${3:-1}"; }
doing() { printf '  ·  %s…\n' "$1"; }
done_() { printf '  ✓  %s\n' "$1"; }
step 5 Starting
doing "Running final safety checks"; doing "Preparing target disk"
step 20 "Disk ready"; done_ "Disk partitioned"; doing "Mounting target system"
step 32 "Target mounted"; done_ "Mounted"; doing "Generating NixOS configuration"
step 45 "Configuration written"; done_ "Configuration written"; doing "Validating generated configuration"
step 55 "Configuration validated"; done_ "Configuration validated"; doing "Installing the system"
for i in 1 2 3 4 5; do printf "building '/nix/store/%s-pretend-%s.drv'...\n" "$i$i$i" "$i"; sleep 0.5; done
if [[ "${ABORA_SETUP_DRY_RUN:-}" == fail ]]; then
  printf "error: builder for '/nix/store/555-pretend-5.drv' failed with exit code 1\n"
  printf 'ERROR: nixos-install failed (dry run asked for a failure)\n' >&2
  exit 1
fi
step 70 "Building system" 2
done_ "System installed"
step 90 "System installed"
step 100 Complete 0
printf 'done!\n'
"#;

/// Write the batch file where only root and this user can read it (it holds
/// the password hash).
pub fn write_batch_file(text: &str) -> Result<PathBuf, String> {
    let base = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/tmp".into());
    let dir = PathBuf::from(base).join(format!("abora-setup-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
    let path = dir.join("answers.sh");
    let _ = fs::remove_file(&path);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("Can't write {}: {e}", path.display()))?;
    use std::io::Write;
    file.write_all(text.as_bytes())
        .map_err(|e| format!("Can't write {}: {e}", path.display()))?;
    Ok(path)
}

/// Start the install on `batch_file`; its output (stdout and stderr) comes
/// back line by line, then how it ended.
pub fn start_install(batch_file: &PathBuf, dry_run: DryRun) -> Result<Receiver<Event>, String> {
    let mut command = match dry_run {
        DryRun::No => {
            let script = live::installer_script()
                .ok_or("The install engine (abora-installer.sh) isn't on this system.")?;
            live::install_command(&script, batch_file)
        }
        DryRun::Works | DryRun::Fails => {
            let mut fake = Command::new("bash");
            fake.args(["-c", FAKE_ENGINE, "fake-engine"])
                .arg(batch_file);
            fake
        }
    };
    let (reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let writer_copy = writer.try_clone().map_err(|e| e.to_string())?;
    command
        .stdin(Stdio::null())
        .stdout(writer_copy)
        .stderr(writer);
    let mut child = command
        .spawn()
        .map_err(|e| format!("Couldn't start the installer: {e}"))?;
    // The Command holds the pipe's write ends; without dropping it, reading never ends.
    drop(command);

    let (send, receive) = channel();
    thread::spawn(move || {
        for line in BufReader::new(reader).split(b'\n').map_while(Result::ok) {
            if send
                .send(Event::Line(String::from_utf8_lossy(&line).into_owned()))
                .is_err()
            {
                break;
            }
        }
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
        let _ = send.send(Event::Finished(code));
    });
    Ok(receive)
}

/// The last `count` lines of the engine's own log.
pub fn install_log_tail(count: usize) -> String {
    let text = fs::read_to_string("/tmp/abora-install.log").unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].join("\n")
}

const TERMINALS: [(&str, &[&str]); 11] = [
    ("kgx", &["--"]),
    ("ptyxis", &["--"]),
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("cosmic-term", &["-e"]),
    ("xfce4-terminal", &["-x"]),
    ("alacritty", &["-e"]),
    ("kitty", &[]),
    ("foot", &[]),
    ("wezterm", &["start", "--"]),
    ("xterm", &["-e"]),
];

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
        .unwrap_or(false)
}

/// Open a terminal, running `program` in it if one is given.
pub fn open_terminal(program: Option<&[&str]>) -> Result<(), String> {
    for (terminal, run_flag) in TERMINALS {
        if !on_path(terminal) {
            continue;
        }
        let mut command = Command::new(terminal);
        if let Some(words) = program {
            command.args(run_flag).args(words);
        }
        return command
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Couldn't open {terminal}: {e}"));
    }
    Err("No terminal app was found on this system.".into())
}

/// The network settings: NetworkManager's editor if there is one, else nmtui.
pub fn open_network_settings() -> Result<(), String> {
    if on_path("nm-connection-editor") {
        return Command::new("nm-connection-editor")
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    open_terminal(Some(&["nmtui"]))
}

/// A partition editor (GParted, or KDE Partition Manager), if the ISO has one.
pub fn open_partition_editor() -> Result<(), String> {
    for editor in ["gparted", "partitionmanager"] {
        if on_path(editor) {
            return Command::new(editor)
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string());
        }
    }
    open_terminal(Some(&["cfdisk"]))
}

pub fn reboot() -> Result<(), String> {
    Command::new("systemctl")
        .arg("reboot")
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
