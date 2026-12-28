use std::fs::{self, File};
use std::io::Write;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Fixtures stay next to the test executable (inside Cargo's target directory).
pub struct Input(PathBuf);
impl Input {
    pub fn new(extension: &str, bytes: &[u8]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::current_exe().unwrap().with_file_name(format!(
            "exchange-test-{}-{id}.{extension}",
            std::process::id()
        ));
        let mut file = File::create_new(&path).unwrap();
        let input = Self(path);
        file.write_all(bytes).unwrap();
        input
    }
}

impl Deref for Input {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
