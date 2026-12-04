//! Recognise physical dimension folders, scoped to *one* Java server. The same
//! layout is used for listing and for resolving a selection before a disk operation.
use super::{is_world_dir, size_mb};
use crate::core::fs_ops::{copy_dir_except, copy_dir_recursive, dir_size_except};
use crate::models::{DimensionKind, ServerWorldDimension};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

type Extra = (DimensionKind, &'static str, &'static str);
const EXTRA: [Extra; 2] = [
    (DimensionKind::Nether, "_nether", "DIM-1"),
    (DimensionKind::End, "_the_end", "DIM1"),
];
const SKIP_DIRS: &[&str] = &[
    "backups",
    "logs",
    "libraries",
    "mods",
    "plugins",
    "config",
    "versions",
    "cache",
    "crash-reports",
    "bundler",
    ".fabric",
    "defaultconfigs",
    "kubejs",
];

pub(super) fn real_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

#[derive(Clone, Copy)]
enum Storage {
    Folder,
    Primary, // omit the separately selectable DIM-1 and DIM1 subtrees
    Embedded(&'static str),
}

pub(super) struct Part {
    kind: DimensionKind,
    root: PathBuf,
    storage: Storage,
}

impl Part {
    pub fn folder(kind: DimensionKind, root: PathBuf) -> Self {
        Self {
            kind,
            root,
            storage: Storage::Folder,
        }
    }

    pub fn path(&self) -> PathBuf {
        match self.storage {
            Storage::Embedded(dir) => self.root.join(dir),
            _ => self.root.clone(),
        }
    }

    // Relative folder as advertised to the UI; it is an identifier, never a path
    // to join to the server directory when a selection comes back over IPC.
    pub fn id(&self, server_dir: &Path) -> String {
        self.path()
            .strip_prefix(server_dir)
            .expect("part inside server")
            .to_string_lossy()
            .into_owned()
    }

    pub fn exclusions(&self) -> Vec<PathBuf> {
        match self.storage {
            Storage::Primary => EXTRA.iter().map(|(_, _, d)| self.root.join(d)).collect(),
            _ => Vec::new(),
        }
    }

    pub fn describe(&self, server_dir: &Path) -> (ServerWorldDimension, u64) {
        let path = self.path();
        let bytes = dir_size_except(&path, &self.exclusions());
        (
            ServerWorldDimension {
                kind: self.kind,
                folder: self.id(server_dir),
                path: path.to_string_lossy().into_owned(),
                size_mb: size_mb(bytes),
            },
            bytes,
        )
    }

    pub fn save_name(&self) -> String {
        let folder = self.root.file_name().unwrap_or_default().to_string_lossy();
        match self.storage {
            Storage::Embedded("DIM-1") => format!("{folder}_nether"),
            Storage::Embedded(_) => format!("{folder}_the_end"),
            _ => folder.into_owned(),
        }
    }

    pub fn copy_to_save(&self, main_root: &Path, dst: &Path) -> Result<(), String> {
        if let Storage::Embedded(dir) = self.storage {
            // Preserve DIM-1/DIM1 under the new save, not region/ at the surface.
            copy_dir_recursive(&self.root.join(dir), &dst.join(dir))?;
            for name in ["level.dat", "level.dat_old", "icon.png"] {
                copy_file_if_present(&self.root.join(name), &dst.join(name))?;
            }
        } else {
            copy_dir_except(&self.root, dst, &self.exclusions())?;
        }
        if !dst.join("datapacks").exists() && real_dir(&main_root.join("datapacks")) {
            copy_dir_recursive(&main_root.join("datapacks"), &dst.join("datapacks"))?;
        }
        // Some split roots have no level.dat. Prefer the selected folder's own
        // metadata, then the parent world's. Never copy another dimension's terrain.
        let dat = dst.join("level.dat");
        if !dat.is_file()
            && !copy_file_if_present(&dst.join("level.dat_old"), &dat)?
            && !copy_file_if_present(&main_root.join("level.dat"), &dat)?
            && !copy_file_if_present(&main_root.join("level.dat_old"), &dat)?
        {
            return Err("Нет level.dat для одиночного сохранения. Можно сделать бэкап папки.".into());
        }
        Ok(())
    }
}

fn copy_file_if_present(src: &Path, dst: &Path) -> Result<bool, String> {
    if src.symlink_metadata().is_ok_and(|m| m.is_file()) {
        fs::copy(src, dst).map_err(|e| format!("Копирование {}: {e}", src.display()))?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub(super) fn reserved_root(name: &str) -> bool {
    SKIP_DIRS.iter().any(|s| name.eq_ignore_ascii_case(s))
}

fn embedded_dirs(root: &Path) -> std::io::Result<Vec<Extra>> {
    let mut embedded = Vec::new();
    for child in fs::read_dir(root)? {
        let child = child?;
        if let Some(dim) = EXTRA.iter().find(|(_, _, dir)| child.file_name() == *dir) {
            if child.file_type()?.is_dir() {
                embedded.push(*dim);
            }
        }
    }
    Ok(embedded)
}

fn split_parent<'a>(
    folder: &'a str,
    root: &Path,
    embedded: &[Extra],
) -> Option<(&'a str, DimensionKind)> {
    let &[(kind, suffix, _)] = embedded else {
        return None;
    };
    let base = folder.strip_suffix(suffix).filter(|s| !s.is_empty())?;
    (!root.join("region").exists()).then_some((base, kind))
}

// Even if a previous import left embedded AND split dimensions, show the exact
// displaced roots in the confirmation. A similarly named overworld is not one.
pub(super) fn split_sibling(folder: &str, root: &Path, level: &str) -> std::io::Result<bool> {
    if !EXTRA
        .iter()
        .any(|(_, suffix, _)| folder.strip_prefix(level) == Some(*suffix))
    {
        return Ok(false);
    }
    Ok(split_parent(folder, root, &embedded_dirs(root)?).is_some_and(|(parent, _)| parent == level))
}

pub(super) fn layouts(server_dir: &Path, configured: &str) -> BTreeMap<String, Vec<Part>> {
    let mut groups = BTreeMap::new();
    let mut split = Vec::new();
    let Ok(entries) = fs::read_dir(server_dir) else {
        return groups;
    };
    for entry in entries.flatten() {
        let Ok(folder) = entry.file_name().into_string() else {
            continue;
        };
        let root = entry.path();
        if reserved_root(&folder)
            || super::legacy_transfer_copy(&folder, configured)
            || !entry.file_type().is_ok_and(|t| t.is_dir())
            || !is_world_dir(&root)
        {
            continue;
        }

        // A suffix, level display name or shared seed alone is not evidence that
        // two saves belong together. Require a matching Bukkit dimension layout.
        // Use actual directory entries, not successful probes for a differently
        // cased filename on Windows. Listing and exclusion must agree exactly.
        let embedded = embedded_dirs(&root).unwrap_or_default();
        if folder != configured {
            if let Some((base, kind)) = split_parent(&folder, &root, &embedded) {
                split.push((base.to_owned(), folder, Part::folder(kind, root)));
                continue;
            }
        }
        let mut parts = vec![Part {
            kind: DimensionKind::Overworld,
            root: root.clone(),
            storage: Storage::Primary,
        }];
        parts.extend(embedded.into_iter().map(|(kind, _, dir)| Part {
            kind,
            root: root.clone(),
            storage: Storage::Embedded(dir),
        }));
        groups.insert(folder, parts);
    }
    for (base, folder, part) in split {
        match groups.get_mut(&base) {
            Some(parts)
                if parts[0].kind == DimensionKind::Overworld
                    && !parts.iter().any(|p| p.kind == part.kind) =>
            {
                parts.push(part)
            }
            // Keep orphaned or ambiguous split saves accessible as their own card.
            _ => {
                groups.insert(folder, vec![part]);
            }
        }
    }
    for parts in groups.values_mut() {
        parts.sort_by_key(|p| p.kind);
    }
    groups
}
