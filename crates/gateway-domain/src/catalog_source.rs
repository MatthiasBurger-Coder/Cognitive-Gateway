//! Read-only catalog boundary. The caller selects a trusted root.
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogKind {
    Definitions,
    Processes,
}

#[derive(Debug)]
pub struct DiscoveryError {
    pub path: PathBuf,
    pub source: io::Error,
}

/// Discovery returns paths under the supplied root. Only process catalogs
/// may name a single file. Reads are lazy so the first invalid document wins.
pub trait RegistrySource {
    fn discover(&self, root: &Path, kind: CatalogKind) -> Result<Vec<PathBuf>, DiscoveryError>;
    fn read(&self, path: &Path) -> io::Result<String>;
}

/// Reject escaped entries before asking the source to read any document.
/// Parent components in the operator-selected root itself remain valid.
pub fn catalog_paths(
    source: &dyn RegistrySource,
    root: &Path,
    kind: CatalogKind,
) -> Result<Vec<PathBuf>, DiscoveryError> {
    let paths = source.discover(root, kind)?;
    for path in &paths {
        if !path.strip_prefix(root).is_ok_and(|relative| {
            relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
                && (kind == CatalogKind::Processes || !relative.as_os_str().is_empty())
        }) {
            return Err(DiscoveryError {
                path: path.clone(),
                source: io::Error::new(io::ErrorKind::InvalidInput, "entry outside catalog"),
            });
        }
    }
    Ok(paths)
}
