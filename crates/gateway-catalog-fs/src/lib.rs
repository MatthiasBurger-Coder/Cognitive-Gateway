//! Filesystem adapter for operator-selected, stable catalog trees.
#![cfg_attr(
    not(test),
    forbid(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)
)]
use gateway_domain::catalog_source::{CatalogKind, DiscoveryError, RegistrySource};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub struct FileCatalog;

impl RegistrySource for FileCatalog {
    fn discover(&self, root: &Path, kind: CatalogKind) -> Result<Vec<PathBuf>, DiscoveryError> {
        let mut files = Vec::new();
        let mut pending = vec![root.to_owned()];
        while let Some(path) = pending.pop() {
            let fail = |source| DiscoveryError {
                path: path.clone(),
                source,
            };
            let metadata = fs::symlink_metadata(&path).map_err(fail)?;
            if is_link(&metadata) {
                if path == root || kind == CatalogKind::Processes {
                    return Err(fail(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "catalog link refused",
                    )));
                }
                continue;
            }
            if metadata.is_dir() {
                let mut children = fs::read_dir(&path)
                    .map_err(fail)?
                    .map(|entry| entry.map(|e| e.path()))
                    .collect::<io::Result<Vec<_>>>()
                    .map_err(fail)?;
                children.sort();
                pending.extend(children.into_iter().rev());
            } else if path == root && kind == CatalogKind::Definitions {
                return Err(fail(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    "registry root is not a directory",
                )));
            } else if metadata.is_file() {
                let extension = match kind {
                    CatalogKind::Definitions => "json",
                    CatalogKind::Processes => "feature",
                };
                if path.extension().is_some_and(|ext| ext == extension) {
                    files.push(path);
                }
            } else if kind == CatalogKind::Processes {
                return Err(fail(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "catalog root is neither file nor directory",
                )));
            }
        }
        Ok(files)
    }

    fn read(&self, path: &Path) -> io::Result<String> {
        fs::read_to_string(path)
    }
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn links_cannot_escape_or_cycle_back_into_catalog() {
        let root = std::env::temp_dir().join(format!("catalog-links-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let link = root.join("loop");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        assert!(
            FileCatalog
                .discover(&root, CatalogKind::Definitions)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            FileCatalog
                .discover(&root, CatalogKind::Processes)
                .unwrap_err()
                .path,
            link
        );
        assert!(
            FileCatalog
                .discover(&link, CatalogKind::Definitions)
                .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }
}
