//! [`HostPlatform`] as [`StateStorage`].

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::application::StateStorage;
use crate::infrastructure::{HostPlatform, os, private};

impl StateStorage for HostPlatform {
    fn state_directory(&self) -> Option<PathBuf> {
        os::state_directory()
    }

    fn create_private_directory(&self, directory: &Path) -> io::Result<()> {
        private::create_directory(directory)
    }

    fn open_private_file(&self, path: &Path) -> io::Result<File> {
        private::open_file(path)
    }

    fn create_private_file(&self, path: &Path) -> io::Result<File> {
        private::create_file(path)
    }

    fn sync_directory(&self, directory: &Path) -> io::Result<()> {
        private::sync_directory(directory)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::io::{Read as _, Write as _};
    use std::path::PathBuf;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("platform-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn a_private_file_keeps_its_content_and_is_not_created_twice() {
        let directory = scratch("private").join("nested");
        let path = directory.join("file");
        let host = HostPlatform::new();
        host.create_private_directory(&directory).unwrap();

        host.create_private_file(&path)
            .unwrap()
            .write_all(b"kept")
            .unwrap();
        let mut text = String::new();
        host.open_private_file(&path)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();

        assert_eq!(text, "kept");
        assert!(host.create_private_file(&path).is_err());
        host.sync_directory(&directory).unwrap();
        fs::remove_dir_all(directory.parent().unwrap()).unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn only_the_owner_can_read_what_is_kept() {
        use std::os::unix::fs::PermissionsExt as _;

        let directory = scratch("modes");
        fs::create_dir_all(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
        let (new, old) = (directory.join("new"), directory.join("old"));
        fs::write(&old, b"").unwrap();
        fs::set_permissions(&old, fs::Permissions::from_mode(0o644)).unwrap();
        let host = HostPlatform::new();

        host.create_private_directory(&directory).unwrap();
        drop(host.create_private_file(&new).unwrap());
        drop(host.open_private_file(&old).unwrap());

        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&directory), 0o700);
        assert_eq!(mode(&new), 0o600);
        assert_eq!(mode(&old), 0o600);
        fs::remove_dir_all(&directory).unwrap();
    }
}
