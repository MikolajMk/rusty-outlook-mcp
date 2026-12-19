//! Only the shared HTTP worker owns a reusable Chrome data directory.
//! Chrome manages its own sign-in data. Neither the panel nor MCP reads it.
use crate::menu::private_dir;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const MARKER: &str = ".outlook-mcp-profile-v1";

pub(crate) struct Profile {
    dir: PathBuf,
    lock: File,
}

fn private_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !owned_file(&file.metadata()?) {
        return Err(io::Error::other("Unsafe profile control file"));
    }
    Ok(file)
}

fn owned_file(meta: &fs::Metadata) -> bool {
    // SAFETY: geteuid has no preconditions.
    meta.is_file()
        && meta.uid() == unsafe { libc::geteuid() }
        && meta.mode() & 0o777 == 0o600
        && meta.nlink() == 1
        && meta.len() == 0
}

impl Profile {
    pub fn acquire(home: &Path) -> io::Result<Self> {
        let root = private_dir(home)?;
        let lock = private_file(&root.join("profile.lock"))?;
        lock.try_lock()
            .map_err(|_| io::Error::other("Profile in use"))?;
        Ok(Self {
            dir: root.join("outlook-profile"),
            lock,
        })
    }

    pub fn exists(&self) -> io::Result<bool> {
        // The lock must still belong to this private directory, including
        // when an owner asks to forget a profile long after service startup.
        let root = self.dir.parent().expect("profile root");
        let parent = root.symlink_metadata()?;
        let lock = self.lock.metadata()?;
        let current = root.join("profile.lock").symlink_metadata()?;
        if !parent.is_dir()
            || parent.mode() & 0o077 != 0
            || parent.uid() != lock.uid()
            || !owned_file(&current)
            || current.dev() != lock.dev()
            || current.ino() != lock.ino()
        {
            return Err(io::Error::other("Outlook profile directory changed"));
        }
        let meta = match self.dir.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        // SAFETY: geteuid has no preconditions.
        if !meta.is_dir()
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.mode() & 0o777 != 0o700
            || !owned_file(&self.dir.join(MARKER).symlink_metadata()?)
        {
            return Err(io::Error::other("Unsafe Outlook profile"));
        }
        Ok(true)
    }

    pub fn prepare(&self) -> io::Result<&Path> {
        if !self.exists()? {
            fs::DirBuilder::new().mode(0o700).create(&self.dir)?;
            private_file(&self.dir.join(MARKER))?;
            if !self.exists()? {
                return Err(io::Error::other("Profile disappeared"));
            }
        }
        Ok(&self.dir)
    }

    // Only after a local owner confirmation and the dedicated Chrome exiting.
    // Never delete an unmarked directory, follow a link, or remove the MCP token.
    pub fn forget(&self) -> io::Result<()> {
        if !self.exists()? {
            return Ok(());
        }
        match self.dir.join("SingletonLock").symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(io::Error::other("Chrome profile may still be open")),
        }
        fs::remove_dir_all(&self.dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn exclusive_persistent_directory_and_scoped_removal() {
        let home = tempfile::tempdir().unwrap();
        let p = Profile::acquire(home.path()).unwrap();
        assert!(!p.exists().unwrap());
        assert!(Profile::acquire(home.path()).is_err());
        let path = p.prepare().unwrap();
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o700);
        let unrelated = path.parent().unwrap().join("http.token");
        fs::write(&unrelated, "fixture").unwrap();
        fs::write(path.join("state"), "fixture").unwrap();
        symlink(&unrelated, path.join("link")).unwrap();
        drop(p);
        let p = Profile::acquire(home.path()).unwrap();
        assert!(p.exists().unwrap());
        assert_eq!(
            fs::read_to_string(p.prepare().unwrap().join("state")).unwrap(),
            "fixture"
        );
        let busy = p.dir.join("SingletonLock");
        symlink("fixture", &busy).unwrap();
        assert!(p.forget().is_err());
        fs::remove_file(busy).unwrap();
        p.forget().unwrap();
        assert!(!p.exists().unwrap());
        assert_eq!(fs::read_to_string(unrelated).unwrap(), "fixture");
    }

    #[test]
    fn changed_control_directory_cannot_redirect_removal() {
        let home = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let first = Profile::acquire(home.path()).unwrap();
        let second = Profile::acquire(other.path()).unwrap();
        first.prepare().unwrap();
        let protected = second.prepare().unwrap();
        let root = first.dir.parent().unwrap();
        fs::rename(root, home.path().join("previous")).unwrap();
        symlink(second.dir.parent().unwrap(), root).unwrap();
        assert!(first.forget().is_err() && first.prepare().is_err());
        assert!(protected.is_dir());
    }

    #[test]
    fn refuses_unsafe_or_unrecognized_profiles() {
        let home = tempfile::tempdir().unwrap();
        let p = Profile::acquire(home.path()).unwrap();
        let other = tempfile::tempdir().unwrap();
        symlink(other.path(), &p.dir).unwrap();
        assert!(p.prepare().is_err() && p.forget().is_err());
        fs::remove_file(&p.dir).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&p.dir).unwrap();
        assert!(p.prepare().is_err() && p.forget().is_err());
        let marker = p.dir.join(MARKER);
        symlink(other.path(), &marker).unwrap();
        assert!(p.prepare().is_err() && p.forget().is_err());
        fs::remove_file(&marker).unwrap();
        private_file(&marker).unwrap();
        fs::set_permissions(&p.dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(p.prepare().is_err() && p.forget().is_err());
        assert!(other.path().is_dir());
    }
}
