//! Operator-controlled files. Never reopen a validated path to read its bytes.
use std::{fs::File, io, path::Path};

#[derive(Clone, Copy)]
pub(crate) enum Policy {
    Private,
    PinnedInput,
}

#[cfg(not(unix))]
pub(crate) fn open(_: &Path, _: Policy) -> io::Result<File> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "file ACL validation unavailable",
    ))
}

#[cfg(not(unix))]
pub(crate) fn create_private(_: &Path, _: &[u8]) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "file ACL validation unavailable",
    ))
}

#[cfg(unix)]
pub(crate) use unix::{create_directory, create_private, new_private_file, open};

#[cfg(not(unix))]
pub(crate) fn create_directory(_: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, not(unix)))]
#[test]
fn unsupported_acl_policy_refuses_existing_file() {
    let path = std::env::current_exe().unwrap();
    assert_eq!(
        open(&path, Policy::Private).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
}

#[cfg(unix)]
mod unix {
    use super::*;
    use rustix::fs::{Mode, OFlags, openat};
    use rustix::process::geteuid;
    use std::{ffi::OsStr, os::unix::fs::MetadataExt, path::Component};

    const COMMON: OFlags = OFlags::NOFOLLOW
        .union(OFlags::CLOEXEC)
        .union(OFlags::NONBLOCK)
        .union(OFlags::NOCTTY);
    const DIRECTORY: OFlags = COMMON.union(OFlags::DIRECTORY).union(OFlags::RDONLY);

    fn denied() -> io::Error {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "check file ownership, permissions and path components",
        )
    }

    fn checked_metadata(file: &File) -> io::Result<std::fs::Metadata> {
        // WSL2 exposes Windows drives via 9P. Projected POSIX bits cannot
        // establish the underlying Windows ACL.
        #[cfg(target_os = "linux")]
        if rustix::fs::fstatfs(file)?.f_type == 0x0102_1997 {
            return Err(denied());
        }
        file.metadata()
    }

    fn parent(path: &Path) -> io::Result<(File, &OsStr)> {
        let name = path.file_name().ok_or_else(denied)?;
        if !path
            .as_os_str()
            .as_encoded_bytes()
            .ends_with(name.as_encoded_bytes())
        {
            return Err(denied());
        }
        let parent = path.parent().ok_or_else(denied)?;
        let directory = walk(
            if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            },
            false,
        )?;
        Ok((directory, name))
    }

    pub(crate) fn create_directory(path: &Path) -> io::Result<()> {
        walk(path, true).map(drop)
    }

    fn walk(path: &Path, create: bool) -> io::Result<File> {
        let absolute = std::path::absolute(path)?;
        let mut components = absolute.components().peekable();
        if components.next() != Some(Component::RootDir) {
            return Err(denied());
        }
        let mut dir = File::from(rustix::fs::open("/", DIRECTORY, Mode::empty())?);
        loop {
            let metadata = checked_metadata(&dir)?;
            let uid = metadata.uid();
            let mode = metadata.mode();
            // A sticky root-owned temporary directory protects the next
            // checked directory against rename by other users.
            let shared = uid == 0 && mode & 0o1000 != 0 && components.peek().is_some();
            if (uid != 0 && uid != geteuid().as_raw()) || (mode & 0o022 != 0 && !shared) {
                return Err(denied());
            }
            match components.next() {
                None if create && (uid != geteuid().as_raw() || mode & 0o777 != 0o700) => {
                    return Err(denied());
                }
                None => return Ok(dir),
                Some(Component::Normal(part)) => {
                    if create {
                        match rustix::fs::mkdirat(&dir, part, Mode::RWXU) {
                            Ok(()) => (),
                            Err(rustix::io::Errno::EXIST) if components.peek().is_some() => (),
                            Err(error) => return Err(error.into()),
                        }
                    }
                    dir = openat(&dir, part, DIRECTORY, Mode::empty())?.into()
                }
                _ => return Err(denied()),
            }
        }
    }

    fn allowed(uid: u32, mode: u32, policy: Policy) -> bool {
        uid == geteuid().as_raw()
            && match policy {
                Policy::Private => matches!(mode & 0o7777, 0o400 | 0o600),
                Policy::PinnedInput => mode & 0o022 == 0,
            }
    }

    fn open_in(dir: File, name: &OsStr, policy: Policy) -> io::Result<File> {
        let file = File::from(openat(dir, name, COMMON | OFlags::RDONLY, Mode::empty())?);
        let metadata = checked_metadata(&file)?;
        if !metadata.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if !allowed(metadata.uid(), metadata.mode(), policy) {
            return Err(denied());
        }
        Ok(file)
    }

    pub(crate) fn open(path: &Path, policy: Policy) -> io::Result<File> {
        let (dir, name) = parent(path)?;
        open_in(dir, name, policy)
    }

    pub(crate) fn create_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
        use io::Write;
        new_private_file(path)?.write_all(bytes)
    }

    pub(crate) fn new_private_file(path: &Path) -> io::Result<File> {
        let (dir, name) = parent(path)?;
        let flags = COMMON | OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY;
        let file = File::from(openat(dir, name, flags, Mode::RUSR | Mode::WUSR)?);
        let metadata = checked_metadata(&file)?;
        if !allowed(metadata.uid(), metadata.mode(), Policy::Private) {
            return Err(denied());
        }
        Ok(file)
    }

    #[cfg(test)]
    mod tests {
        include!("trusted_file_tests.rs");
    }
}

/// A single, create-only segment. Rotation needs a fresh path and explicit restart.
pub(crate) struct PrivateMirror {
    #[cfg(unix)]
    path: std::path::PathBuf,
    #[cfg(unix)]
    file: File,
    #[cfg(unix)]
    written: u64,
    #[cfg(unix)]
    records: u32,
}
impl PrivateMirror {
    #[cfg(unix)]
    pub(crate) fn new(path: std::path::PathBuf) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let file = new_private_file(&path)?;
        Ok(Self {
            path,
            file,
            written: 0,
            records: 0,
        })
    }
    #[cfg(unix)]
    pub(crate) fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        use std::{io::Write, os::unix::fs::MetadataExt};
        let current = open(&self.path, Policy::Private)?.metadata()?;
        let original = self.file.metadata()?;
        if original.nlink() != 1
            || original.dev() != current.dev()
            || original.ino() != current.ino()
            || original.mode() & 0o7777 != 0o600
            || original.len() != self.written
            || self.written.saturating_add(bytes.len() as u64) > 1024 * 1024
            || self.records >= 4096
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.file.write_all(bytes)?;
        self.written += bytes.len() as u64;
        self.records += 1;
        Ok(())
    }
    #[cfg(not(unix))]
    pub(crate) fn new(_: std::path::PathBuf) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
    #[cfg(not(unix))]
    pub(crate) fn append(&mut self, _: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
