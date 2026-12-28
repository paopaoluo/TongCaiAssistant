//! Desktop services. The caller owns scheduling, UI, exit and installation.
mod files;
mod preferences;
mod system;
mod update;

pub use preferences::{Preferences, load_preferences, save_preferences, set_startup};
pub use system::{memory_mib, open_link, uninstaller, uninstaller_for};
pub use update::feed::UpdateSource;
pub use update::{
    Release, check_update, check_update_cancellable, download_update, verify_digest, verify_ready,
};
