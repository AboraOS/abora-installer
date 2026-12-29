//! The parts of the installer the graphical front end (`abora-installer-gui`) uses:
//! the answers and the batch file they become, disk discovery, the desktop
//! list, what the live system says, and reading the engine's progress.
#![forbid(unsafe_code)]

pub mod answers;
pub mod desktops;
pub mod discover;
pub mod live;
pub mod progress;
