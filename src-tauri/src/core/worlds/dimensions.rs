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

    pub fn copy_to_save(&self, world_root: Option<&Path>, dst: &Path) -> Result<(), String> {
        // A dimensions-only group has no shared metadata directory. The selected
        // split folder can still be copied if it supplies its own level.dat.
        let metadata_root = world_root.unwrap_or(&self.root);
        if let Storage::Embedded(dir) = self.storage {
            // Preserve DIM-1/DIM1 under the new save, not region/ at the surface.
            copy_dir_recursive(&self.root.join(dir), &dst.join(dir))?;
            for name in ["level.dat", "level.dat_old", "icon.png"] {
                copy_file_if_present(&self.root.join(name), &dst.join(name))?;
            }
        } else {
            copy_dir_except(&self.root, dst, &self.exclusions())?;
        }
        if !dst.join("datapacks").exists() && real_dir(&metadata_root.join("datapacks")) {
            copy_dir_recursive(&metadata_root.join("datapacks"), &dst.join("datapacks"))?;
        }
        // Some split roots have no level.dat. Prefer the selected folder's own
        // metadata, then the parent world's. Never copy another dimension's terrain.
        let dat = dst.join("level.dat");
        if !dat.is_file()
            && !copy_file_if_present(&dst.join("level.dat_old"), &dat)?
            && !copy_file_if_present(&metadata_root.join("level.dat"), &dat)?
            && !copy_file_if_present(&metadata_root.join("level.dat_old"), &dat)?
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

// Read actual child names; probing a guessed spelling is case-insensitive on Windows.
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

// The group key is an identifier, not necessarily a directory: a complementary
// pair can exist even when its surface is absent or unrecognised. Only return a
// root actually observed as part of this map (including a standalone split).
pub(super) fn world_root<'a>(key: &str, parts: &'a [Part]) -> Option<&'a Path> {
    parts
        .iter()
        .map(|p| p.root.as_path())
        .find(|p| p.file_name().is_some_and(|name| name == key))
}

struct Root {
    path: PathBuf,
    embedded: Vec<Extra>,
    split: Option<(String, DimensionKind)>,
}

impl Root {
    fn has_embedded(&self, kind: DimensionKind) -> bool {
        self.embedded.iter().any(|&(found, _, _)| found == kind)
    }
}

// Before chunks are generated, a Bukkit sibling can have just save metadata.
// Never interpret terrain, subdirectories, links or unreadable entries as such.
fn metadata_only(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    let mut has_level = false;
    for entry in entries {
        let Ok(entry) = entry else { return false };
        if !entry.file_type().is_ok_and(|ty| ty.is_file()) {
            return false;
        }
        match entry.file_name().to_str() {
            Some("level.dat" | "level.dat_old") => has_level = true,
            Some("session.lock" | "uid.dat" | "icon.png" | "paper-world.yml") => (),
            _ => return false,
        }
    }
    has_level
}

// Weaker evidence is for listing/selection only, never the replacement plan.
// Require *both* conventional siblings of the configured level, and don't infer
// a missing dimension that is already present inside a recognised primary.
fn recognize_metadata_pair(roots: &mut BTreeMap<String, Root>, configured: &str) {
    if configured.is_empty() || reserved_root(configured) {
        return;
    }
    let pair = EXTRA.map(|(kind, suffix, _)| (kind, format!("{configured}{suffix}")));
    let primary = roots.get(configured);
    for (kind, folder) in &pair {
        let Some(sibling) = roots.get(folder) else {
            return;
        };
        if sibling.split.is_none()
            && (primary.is_some_and(|p| p.has_embedded(*kind)) || !metadata_only(&sibling.path))
        {
            return;
        }
    }
    for (kind, folder) in pair {
        roots.get_mut(&folder).expect("pair checked above").split = Some((configured.to_owned(), kind));
    }
}

fn can_join(roots: &BTreeMap<String, Root>, base: &str, kind: DimensionKind, configured: &str) -> bool {
    if let Some(primary) = roots.get(base) {
        return primary.split.is_none() && !primary.has_embedded(kind);
    }
    // No primary. Require both complementary splits of this exact base. Never
    // resurrect a legacy copy, or invent an unusable/ambiguous selection key.
    super::safe_world_folder(base) == Ok(base)
        && !reserved_root(base)
        && !super::legacy_transfer_copy(base, configured)
        && EXTRA.iter().all(|(_, suffix, _)| {
            roots
                .get(&format!("{base}{suffix}"))
                .is_some_and(|r| r.split.is_some())
        })
}

pub(super) fn layouts(server_dir: &Path, configured: &str) -> BTreeMap<String, Vec<Part>> {
    let mut groups: BTreeMap<String, Vec<Part>> = BTreeMap::new();
    let Ok(entries) = fs::read_dir(server_dir) else {
        return groups;
    };
    let mut roots = BTreeMap::new();
    for entry in entries.flatten() {
        let Ok(folder) = entry.file_name().into_string() else {
            continue;
        };
        let path = entry.path();
        if reserved_root(&folder)
            || super::legacy_transfer_copy(&folder, configured)
            || !entry.file_type().is_ok_and(|t| t.is_dir())
            || !is_world_dir(&path)
        {
            continue;
        }
        let embedded = embedded_dirs(&path).unwrap_or_default();
        let split = split_parent(&folder, &path, &embedded)
            .filter(|_| folder != configured)
            .map(|(base, kind)| (base.to_owned(), kind));
        roots.insert(
            folder,
            Root {
                path,
                embedded,
                split,
            },
        );
    }
    recognize_metadata_pair(&mut roots, configured);

    // Resolve against the whole server inventory, never a partially built group
    // or another server. A lone orphan and a conflicting split remain independent.
    for (folder, root) in &roots {
        if let Some((base, kind)) = &root.split {
            let key = if can_join(&roots, base, *kind, configured) {
                base
            } else {
                folder
            };
            groups
                .entry(key.clone())
                .or_default()
                .push(Part::folder(*kind, root.path.clone()));
        } else {
            let parts = groups.entry(folder.clone()).or_default();
            parts.push(Part {
                kind: DimensionKind::Overworld,
                root: root.path.clone(),
                storage: Storage::Primary,
            });
            parts.extend(root.embedded.iter().map(|&(kind, _, dir)| Part {
                kind,
                root: root.path.clone(),
                storage: Storage::Embedded(dir),
            }));
        }
    }
    for parts in groups.values_mut() {
        parts.sort_by_key(|p| p.kind);
    }
    groups
}
