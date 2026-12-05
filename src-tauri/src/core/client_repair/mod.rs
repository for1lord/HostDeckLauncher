//! Missing client pack JARs only. Not a version updater or a crash-text resolver.
mod baseline;
mod remote;
#[cfg(test)]
mod tests;

use super::{
    fs_ops::sha1_file,
    mc_meta::download_bounded,
    mod_repair::{client_jar_ids, jar_name, physical_directory},
};
use baseline::Pin;
pub(crate) use baseline::{clone_pack_data, PackBaseline};
use futures_util::{stream, StreamExt};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempPath};

const MAX_JAR: u64 = 512 << 20;

fn check_dirs(profile: &Path) -> Result<PathBuf, String> {
    let mc = profile.join(".minecraft");
    let mods = mc.join("mods");
    if !physical_directory(profile) || !physical_directory(&mc) {
        return Err("Папка профиля недоступна или перенаправлена".into());
    }
    match mods.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Ok(_) if physical_directory(&mods) => (),
        _ => return Err("mods должна быть папкой этого профиля".into()),
    }
    Ok(mods)
}

#[derive(Default)]
struct Inventory {
    names: HashSet<String>,
    ids: HashSet<String>,
    // Recheck directory entries before publication, but do not reopen hundreds
    // of unchanged JARs for every missing file. Include disabled replacements.
    cached_ids: HashMap<std::ffi::OsString, (u64, Option<std::time::SystemTime>, Vec<String>)>,
    unidentified: Vec<PathBuf>,
}
impl Inventory {
    fn refresh(&mut self, mods: &Path, loader: &str, with_ids: bool) -> Result<(), String> {
        self.names.clear();
        self.ids.clear();
        self.unidentified.clear();
        let rd = match fs::read_dir(mods) {
            Ok(rd) => rd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("Не прочитать mods: {e}")),
        };
        for ent in rd {
            let e = ent.map_err(|e| e.to_string())?;
            let filename = e.file_name();
            let low = filename.to_string_lossy().to_ascii_lowercase();
            let base = low.strip_suffix(".disabled").unwrap_or(&low);
            if jar_name(base).is_err() {
                continue;
            }
            self.names.insert(base.into());
            if with_ids && e.file_type().is_ok_and(|t| t.is_file()) {
                let meta = e.metadata().map_err(|e| e.to_string())?;
                let stamp = (meta.len(), meta.modified().ok());
                let cached = self
                    .cached_ids
                    .entry(filename)
                    .or_insert_with(|| (u64::MAX, None, Vec::new()));
                if (cached.0, cached.1) != stamp {
                    *cached = (
                        stamp.0,
                        stamp.1,
                        client_jar_ids(&e.path(), loader).unwrap_or_default(),
                    );
                }
                if cached.2.is_empty() {
                    self.unidentified.push(e.path());
                }
                self.ids.extend(cached.2.iter().cloned());
            }
        }
        Ok(())
    }
    fn has(&self, name: &str, pin: &Pin) -> bool {
        self.names.contains(&name.to_ascii_lowercase())
            || pin
                .installed_as
                .as_ref()
                .is_some_and(|n| self.names.contains(&n.to_ascii_lowercase()))
            || pin.mod_id.as_ref().is_some_and(|id| self.ids.contains(id))
    }
}

fn local_folders(profile: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let bundled = profile.join(baseline::BUNDLED);
    if physical_directory(&bundled) {
        roots.push(bundled);
    }
    for var in ["USERPROFILE", "HOME"] {
        if let Some(home) = std::env::var_os(var) {
            let downloads = PathBuf::from(home).join("Downloads");
            if downloads.is_dir() && !roots.contains(&downloads) {
                roots.push(downloads);
            }
        }
    }
    if let Some(rd) = profile.parent().and_then(|p| fs::read_dir(p).ok()) {
        for e in rd
            .flatten()
            .filter(|e| e.path() != profile && e.file_type().is_ok_and(|t| t.is_dir()))
        {
            let mods = e.path().join(".minecraft/mods");
            if physical_directory(&mods) {
                roots.push(mods);
            }
        }
    }
    roots
}

struct Attempt {
    hash: String,
    urls: Vec<String>,
}

async fn stage(
    profile: &Path,
    name: &str,
    attempt: &Attempt,
    roots: &[PathBuf],
    client: &reqwest::Client,
) -> Result<TempPath, String> {
    // No .jar extension until the verified download is ready. Same filesystem
    // as mods so publication never exposes a partial copy, including on Windows.
    let tmp = NamedTempFile::new_in(profile)
        .map_err(|e| e.to_string())?
        .into_temp_path();
    for root in roots {
        let src = root.join(name);
        if !src
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_JAR)
        {
            continue;
        }
        let copy = || -> io::Result<u64> {
            io::copy(
                &mut fs::File::open(&src)?.take(MAX_JAR + 1),
                &mut fs::File::create(&tmp)?,
            )
        };
        if copy().is_ok_and(|n| n > 0 && n <= MAX_JAR)
            && sha1_file(&tmp).is_ok_and(|h| h == attempt.hash)
        {
            return Ok(tmp);
        }
    }
    let mut why = "нет локальной копии с ожидаемой SHA-1".to_owned();
    for url in &attempt.urls {
        match download_bounded(client, url, &tmp, Some(&attempt.hash), MAX_JAR, |_| {}).await {
            Ok(()) => return Ok(tmp),
            Err(e) => why = e.replace(url, "файла сборки"),
        }
    }
    Err(why)
}

// Recheck after the async lookup/transfer. A user update, disable or second
// repair must not cause us to overwrite a file or add an older second provider.
fn publish(
    profile: &Path,
    name: &str,
    pin: &Pin,
    loader: &str,
    inventory: &mut Inventory,
    tmp: TempPath,
) -> Result<bool, String> {
    let mods = check_dirs(profile)?;
    inventory.refresh(&mods, loader, true)?;
    if inventory.has(name, pin) {
        return Ok(false);
    }
    let ids = client_jar_ids(&tmp, loader)?;
    if ids.iter().any(|id| inventory.ids.contains(id)) {
        return Ok(false);
    }
    if ids.is_empty() && !inventory.unidentified.is_empty() {
        let size = fs::metadata(&tmp).map_err(|e| e.to_string())?.len();
        let digest = sha1_file(&tmp)?;
        for path in &inventory.unidentified {
            if path.metadata().is_ok_and(|m| m.len() == size)
                && sha1_file(path).is_ok_and(|h| h == digest)
            {
                return Ok(false);
            }
        }
        return Err(
            "Есть JAR без распознанного ID; нельзя исключить дубликат. Проверьте файлы вручную"
                .into(),
        );
    }
    match fs::create_dir(&mods) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.to_string()),
    }
    let mods = check_dirs(profile)?;
    if mods
        .join(format!("{name}.disabled"))
        .symlink_metadata()
        .is_ok()
    {
        return Ok(false);
    }
    tmp.persist_noclobber(mods.join(jar_name(name)?))
        .map_err(|e| format!("Файл не заменён: {e}"))?;
    Ok(true)
}

#[derive(Default, Debug)]
pub(crate) struct Report {
    pub restored: usize,
    pub incomplete: Option<String>,
}

pub(crate) async fn before_launch(
    profile: &Path,
    mc: &str,
    loader: &str,
    cf_key: &str,
    mut progress: impl FnMut(&str),
    mut log: impl FnMut(&str),
) -> Result<Report, String> {
    let mut report = Report::default();
    let mut missing = baseline::expected(profile, mc, loader, &mut log)?;
    if missing.is_empty() {
        return Ok(report);
    }
    let mods = check_dirs(profile)?;
    let mut inventory = Inventory::default();
    inventory.refresh(&mods, loader, false)?;
    if missing.iter().all(|(n, p)| inventory.has(n, p)) {
        return Ok(report);
    } // no JAR reads or network
    progress("Проверка недостающих модов сборки…");
    let expected_names: HashSet<_> = missing.keys().map(|n| n.to_ascii_lowercase()).collect();
    inventory.refresh(&mods, loader, true)?;
    missing.retain(|n, p| !inventory.has(n, p));
    // A first import may have a hash but no mod ID if the transfer failed.
    // Recognize a renamed exact copy, even a disabled one, without going online.
    let mut wanted: HashSet<_> = missing.values().filter_map(|p| p.sha1.clone()).collect();
    for (name, (len, _, _)) in &inventory.cached_ids {
        if wanted.is_empty() {
            break;
        }
        let low = name.to_string_lossy().to_ascii_lowercase();
        if *len <= MAX_JAR
            && !expected_names.contains(low.strip_suffix(".disabled").unwrap_or(&low))
        {
            if let Ok(h) = sha1_file(&mods.join(name)) {
                if wanted.remove(&h) {
                    missing.retain(|_, p| p.sha1.as_deref() != Some(&h));
                }
            }
        }
    }
    if missing.is_empty() {
        return Ok(report);
    }

    let total = missing.len();
    progress(&format!("Восстановление модов сборки: {total}"));
    let roots = local_folders(profile);
    let client = remote::downloads_client()?;
    let mut errors = BTreeMap::new();
    // Fast path: exact local bytes or URLs from this pack. Only resolve files
    // still missing after that, in batches (never a project-name search).
    for lookup in [false, true] {
        let sources = if lookup
            && missing
                .values()
                .any(|p| p.sha1.is_some() || p.fingerprint.is_some())
        {
            Some(remote::Sources::lookup(&missing, cf_key).await?)
        } else {
            None
        };
        let mut attempts = Vec::new();
        for (name, pin) in &missing {
            let (hash, urls) = if let Some(s) = &sources {
                let (hash, urls, why) = s.for_file(name, pin);
                if urls.is_empty() {
                    errors
                        .entry(name.clone())
                        .or_insert_with(Vec::new)
                        .push(why);
                }
                (hash, urls)
            } else {
                (
                    pin.sha1.clone(),
                    pin.urls
                        .iter()
                        .filter(|s| remote::pack_url(s))
                        .cloned()
                        .collect(),
                )
            };
            if let Some(hash) = hash {
                // Local sources already checked in round one, unless we just learned the SHA-1 from CF.
                let use_local = !lookup || pin.sha1.is_none();
                if !urls.is_empty() || (use_local && !roots.is_empty()) {
                    attempts.push((name.clone(), Attempt { hash, urls }, use_local));
                }
            } else {
                errors.entry(name.clone()).or_insert_with(|| {
                    vec!["в списке сборки нет подтверждённой SHA-1 для этого JAR".into()]
                });
            }
        }
        let client_ref = &client;
        let local = &roots[..];
        let mut results = stream::iter(attempts)
            .map(|(name, attempt, use_local)| async move {
                let result = stage(
                    profile,
                    &name,
                    &attempt,
                    if use_local { local } else { &[] },
                    client_ref,
                )
                .await;
                (name, result)
            })
            .buffer_unordered(6);
        while let Some((name, result)) = results.next().await {
            match result.and_then(|tmp| {
                publish(profile, &name, &missing[&name], loader, &mut inventory, tmp)
            }) {
                Ok(installed) => {
                    missing.remove(&name);
                    errors.remove(&name);
                    if installed {
                        report.restored += 1;
                        log(&format!("Восстановлен {name}"));
                    }
                    progress(&format!(
                        "Проверены недостающие моды: {}/{total}",
                        total - missing.len()
                    ));
                }
                Err(e) => {
                    errors.entry(name).or_default().push(e);
                }
            }
        }
        if missing.is_empty() {
            return Ok(report);
        }
    }
    // Files can also arrive via the browser queue while the APIs are offline.
    inventory.refresh(&check_dirs(profile)?, loader, true)?;
    missing.retain(|n, p| !inventory.has(n, p));
    if missing.is_empty() {
        return Ok(report);
    }
    for name in missing.keys() {
        log(&format!(
            "Не восстановлен {name}: {}",
            errors
                .get(name)
                .map(|reasons| reasons.join("; "))
                .unwrap_or_else(|| "нет точного источника".into())
        ));
    }
    let first = missing
        .keys()
        .take(2)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let message = format!("Не восстановлены моды сборки ({}): {first}{}. Положите точные JAR в mods этого профиля и повторите запуск. Список и причины — «Логи и краши».", missing.len(), if missing.len() > 2 { ", …" } else { "" });
    report.incomplete = Some(message);
    Ok(report)
}
