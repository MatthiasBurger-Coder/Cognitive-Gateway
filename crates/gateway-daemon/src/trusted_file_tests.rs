use super::*;
use std::fs;
use std::io::Read;
use std::os::unix::fs::{PermissionsExt, symlink};

#[test]
fn private_input_rejects_foreign_owner_and_unsafe_modes() {
    let uid = geteuid().as_raw();
    for policy in [Policy::Private, Policy::PinnedInput] {
        assert!(!allowed(uid ^ 1, 0o600, policy));
        assert!(!allowed(uid, 0o620, policy));
    }
    assert!(allowed(uid, 0o644, Policy::PinnedInput));
    assert!(allowed(uid, 0o400, Policy::Private));
    for mode in [0o000, 0o604, 0o640, 0o644, 0o700, 0o4600] {
        assert!(!allowed(uid, mode, Policy::Private));
    }
}

#[test]
fn checked_parent_survives_swap_and_reopen_revalidates() {
    let root = std::env::temp_dir().join(format!("cg-trust-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("operator");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("config");
    create_private(&path, b"original").unwrap();
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    assert!(create_private(&path, b"replace").is_err());
    let read = |p: &Path| open(p, Policy::Private);
    assert!(read(&dir).is_err());
    assert!(read(&dir.join("../operator/config")).is_err());
    let link = dir.join("link");
    symlink(&path, &link).unwrap();
    assert!(read(&link).is_err());
    let fifo = dir.join("fifo");
    rustix::fs::mkfifoat(rustix::fs::CWD, &fifo, Mode::RUSR | Mode::WUSR).unwrap();
    assert!(read(&fifo).is_err());
    for (target, mode, restore) in [
        (&path, 0o644, 0o600),
        (&path, 0o620, 0o600),
        (&dir, 0o770, 0o700),
        (&root, 0o777, 0o700),
    ] {
        fs::set_permissions(target, fs::Permissions::from_mode(mode)).unwrap();
        assert!(read(&path).is_err());
        fs::set_permissions(target, fs::Permissions::from_mode(restore)).unwrap();
    }
    if geteuid().is_root() {
        for target in [&path, &dir] {
            std::os::unix::fs::chown(target, Some(1234), None).unwrap();
            assert!(read(&path).is_err());
            std::os::unix::fs::chown(target, Some(0), None).unwrap();
        }
    }
    let (checked, name) = parent(&path).unwrap();
    let saved = root.join("saved");
    fs::rename(&dir, &saved).unwrap();
    let other = root.join("other");
    fs::create_dir(&other).unwrap();
    create_private(&other.join("config"), b"replacement").unwrap();
    symlink(&other, &dir).unwrap();
    let mut bytes = Vec::new();
    open_in(checked, name, Policy::Private)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, b"original");
    assert!(read(&path).is_err());
    fs::remove_dir_all(root).unwrap();
}
