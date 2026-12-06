//! Only import/pack evidence is authoritative. Never turn a launch history,
//! a directory listing taken after the crash, or a Java class name into a lock.
use super::super::{
    catalog::load_content_meta,
    fs_ops::sha1_file,
    mod_repair::{client_jar_ids, jar_name, physical_directory},
    pack_archive::{safe_rel_path, MrpackFile},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Read},
    path::Path,
};

pub(super) const BUNDLED: &str = "hostdeck-bundled-jars";
const LOCK_NAME: &str = "hostdeck-client-pack.json"; // beside .minecraft, never extracted from overrides
const MAX_LIST: u64 = 16 << 20;

pub(super) fn sha1(s: &str) -> Option<String> {
    (s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Pin {
    pub sha1: Option<String>,
    pub fingerprint: Option<u32>,
    pub mod_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_as: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
}

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct PackBaseline {
    mc: String,
    loader: String,
    files: BTreeMap<String, Pin>,
    excluded: BTreeSet<String>,
}

// Keep embedded/private JARs locally where hard links are supported. This costs
// no second copy of a large pack, survives deleting a file from mods, and is
// removed with the profile. Never trust the link's contents without rehashing.
fn keep_link(src: &Path, dir: &Path, name: &str) {
    let _ = fs::create_dir(dir);
    if physical_directory(dir) {
        let _ = fs::hard_link(src, dir.join(name));
    }
}

pub(crate) fn clone_pack_data(src: &Path, dest: &Path) -> Result<(), String> {
    if src.join(LOCK_NAME).is_file() {
        fs::copy(src.join(LOCK_NAME), dest.join(LOCK_NAME)).map_err(|e| e.to_string())?;
    }
    if physical_directory(&src.join(BUNDLED)) {
        for e in fs::read_dir(src.join(BUNDLED))
            .map_err(|e| e.to_string())?
            .flatten()
        {
            let name = e.file_name().to_string_lossy().into_owned();
            if jar_name(&name).is_ok() && e.file_type().is_ok_and(|t| t.is_file()) {
                keep_link(&e.path(), &dest.join(BUNDLED), &name);
            }
        }
    }
    Ok(())
}

impl PackBaseline {
    /// Called in a fresh import staging directory, before remote downloads.
    pub(crate) fn from_bundled(mc_dir: &Path, mc: &str, loader: &str) -> Result<Self, String> {
        let mut pack = Self {
            mc: mc.into(),
            loader: loader.into(),
            ..Self::default()
        };
        if let Some(rd) = optional(fs::read_dir(mc_dir.join("mods")))? {
            for ent in rd {
                let ent = ent.map_err(|e| e.to_string())?;
                let name = ent.file_name().to_string_lossy().into_owned();
                if jar_name(&name).is_ok() && ent.file_type().map_err(|e| e.to_string())?.is_file()
                {
                    if let Some(profile) = mc_dir.parent() {
                        keep_link(&ent.path(), &profile.join(BUNDLED), &name);
                    }
                    pack.files.insert(
                        name,
                        Pin {
                            sha1: Some(sha1_file(&ent.path())?),
                            ..Pin::default()
                        },
                    );
                }
            }
        }
        Ok(pack)
    }

    pub(crate) fn record_mrpack(&mut self, entry: &MrpackFile) {
        let Some(rel) = safe_rel_path(&entry.path) else {
            return;
        };
        let Some(name) = rel
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| jar_name(n).is_ok())
        else {
            return;
        };
        if rel.parent() != Some(Path::new("mods")) {
            return;
        }
        if matches!(
            entry.env.as_ref().and_then(|e| e.client.as_deref()),
            Some("optional" | "unsupported")
        ) {
            self.excluded.insert(name.to_ascii_lowercase());
        } else {
            self.files.insert(
                name.into(),
                Pin {
                    sha1: entry.hashes.get("sha1").and_then(|s| sha1(s)),
                    urls: entry
                        .downloads
                        .iter()
                        .filter(|s| super::remote::pack_url(s))
                        .take(8)
                        .cloned()
                        .collect(),
                    ..Pin::default()
                },
            );
        }
    }

    pub(crate) fn record_cf(&mut self, name: &str, hash: Option<&str>, fingerprint: Option<u64>) {
        if jar_name(name).is_ok() {
            self.files.insert(
                name.into(),
                Pin {
                    sha1: hash.and_then(sha1),
                    fingerprint: fingerprint.and_then(|n| n.try_into().ok()),
                    ..Pin::default()
                },
            );
        }
    }

    pub(crate) fn note_installed_name(&mut self, expected: &str, installed: &str) {
        if expected != installed && jar_name(installed).is_ok() {
            if let Some(pin) = self.files.get_mut(expected) {
                pin.installed_as = Some(installed.to_owned());
            }
        }
    }

    pub(crate) fn save(mut self, profile: &Path) -> Result<(), String> {
        let mods = profile.join(".minecraft/mods");
        // Remember an identity for an installed file so a subsequent version or
        // disabled replacement doesn't require network access to recognize it.
        for (name, pin) in &mut self.files {
            pin.mod_id = client_jar_ids(&mods.join(name), &self.loader)
                .ok()
                .and_then(|v| v.into_iter().next());
        }
        super::super::dirs::save_json_atomic(&profile.join(LOCK_NAME), &self)
    }
}

fn optional<T>(result: std::io::Result<T>) -> Result<Option<T>, String> {
    match result {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn read_text(path: &Path, limit: u64) -> Result<Option<String>, String> {
    let Some(meta) = optional(path.symlink_metadata())? else {
        return Ok(None);
    };
    if !meta.is_file() || meta.len() > limit {
        return Err(format!("Недопустимый файл списка: {}", path.display()));
    }
    let Some(f) = optional(fs::File::open(path))? else {
        return Ok(None);
    };
    let mut text = String::new();
    f.take(limit + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if text.len() as u64 > limit {
        return Err(format!("Слишком большой файл: {}", path.display()));
    }
    Ok(Some(text))
}

fn crash_assistant(mc_dir: &Path) -> Result<BTreeMap<String, Pin>, String> {
    let dir = mc_dir.join("config/crash_assistant");
    let mut out = BTreeMap::new();
    if !physical_directory(&mc_dir.join("config")) || !physical_directory(&dir) {
        return Ok(out);
    }
    let Some(config) = read_text(&dir.join("config.toml"), 1 << 20)? else {
        return Ok(out);
    };
    // Same distinction as Crash Assistant: default support link = personal
    // installation. In particular, never read local/crash_assistant history.
    let Ok(config) = toml::from_str::<Value>(config.trim_start_matches('\u{feff}')) else {
        return Ok(out);
    };
    if !config
        .pointer("/general/help_link")
        .and_then(Value::as_str)
        .is_some_and(|s| !matches!(s.trim(), "" | "CHANGE_ME" | "https://discord.gg/moddedmc"))
        || config
            .pointer("/modpack_modlist/enabled")
            .and_then(Value::as_bool)
            == Some(false)
    {
        return Ok(out);
    }
    let Some(list) = read_text(&dir.join("modlist.json"), MAX_LIST)? else {
        return Ok(out);
    };
    let list: Value = serde_json::from_str(list.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Crash Assistant modlist.json: {e}"))?;
    match list {
        Value::Object(map) => {
            for (name, v) in map {
                if jar_name(&name).is_ok() {
                    out.insert(
                        name,
                        Pin {
                            mod_id: v["modId"].as_str().map(str::to_owned),
                            sha1: v["modrinthHash"].as_str().and_then(sha1),
                            fingerprint: v["curseForgeHash"]
                                .as_u64()
                                .and_then(|n| n.try_into().ok()),
                            ..Pin::default()
                        },
                    );
                }
            }
        }
        Value::Array(arr) => {
            for v in arr {
                if let Some(name) = v.as_str().filter(|s| jar_name(s).is_ok()) {
                    out.insert(name.into(), Pin::default());
                }
            }
        }
        _ => return Err("Некорректный modlist.json Crash Assistant".into()),
    }
    Ok(out)
}

pub(super) fn expected(
    profile: &Path,
    mc: &str,
    loader: &str,
    mut warn: impl FnMut(&str),
) -> Result<BTreeMap<String, Pin>, String> {
    let mc_dir = profile.join(".minecraft");
    let saved = read_text(&profile.join(LOCK_NAME), MAX_LIST)?;
    let mut pack = if let Some(s) = saved {
        let pack: PackBaseline =
            serde_json::from_str(&s).map_err(|e| format!("{LOCK_NAME}: {e}"))?;
        if pack.mc != mc || pack.loader != loader {
            return Ok(BTreeMap::new());
        }
        pack
    } else {
        PackBaseline::default()
    };
    pack.files.retain(|n, p| {
        p.sha1 = p.sha1.as_deref().and_then(sha1);
        jar_name(n).is_ok()
    });
    let ca = crash_assistant(&mc_dir).unwrap_or_else(|e| {
        warn(&format!("Список Crash Assistant пропущен: {e}"));
        BTreeMap::new()
    });
    let track = load_content_meta(&mc_dir);
    if !ca.is_empty() {
        // Old .mrpack imports kept client environment flags but not file hashes.
        for (name, meta) in &track {
            if matches!(
                meta.client_side.as_deref(),
                Some("optional" | "unsupported")
            ) {
                pack.excluded.insert(name.to_ascii_lowercase());
            }
        }
        let mut spelling: BTreeMap<_, _> = pack
            .files
            .keys()
            .map(|n| (n.to_ascii_lowercase(), n.clone()))
            .collect();
        for (name, ca_pin) in ca {
            let name = spelling.entry(name.to_ascii_lowercase()).or_insert(name);
            let pin = pack.files.entry(name.clone()).or_default();
            // The import manifest wins over a stale bundled modlist.
            if pin.sha1.is_some() && ca_pin.sha1.is_some() && pin.sha1 != ca_pin.sha1 {
                continue;
            }
            pin.sha1 = pin.sha1.take().or(ca_pin.sha1);
            pin.mod_id = pin.mod_id.take().or(ca_pin.mod_id);
            pin.fingerprint = pin.fingerprint.or(ca_pin.fingerprint);
        }
    }
    // A pack (including a name-only Crash Assistant list) may know only the
    // original filename. A verified replacement, even disabled, satisfies it.
    let replaced: BTreeMap<_, _> = track
        .iter()
        .filter_map(|(now, m)| Some((m.pack_file.as_deref()?.to_ascii_lowercase(), now)))
        .collect();
    for (name, pin) in &mut pack.files {
        let installed = pin.installed_as.as_deref().unwrap_or(name);
        if let Some(now) = replaced.get(&installed.to_ascii_lowercase()) {
            pin.installed_as = Some((*now).clone());
        }
    }
    pack.files.retain(|n, _| {
        let low = n.to_ascii_lowercase();
        !pack.excluded.contains(&low)
            && !matches!(
                low.as_str(),
                "hostdeck-companion.jar" | "hostdeck-companion-fabric.jar"
            )
    });
    Ok(pack.files)
}
