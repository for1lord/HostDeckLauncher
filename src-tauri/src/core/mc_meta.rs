use crate::core::dirs::AppDirs;
use crate::core::fs_ops::sha1_file;
use crate::core::java::emit_progress;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use zip::ZipArchive;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McVersionItem {
    pub id: String,
    pub kind: String, // "release" | "snapshot"
    pub url: String,
    pub release_time: String,
}

#[derive(Deserialize)]
struct ManifestRaw {
    versions: Vec<ManifestVerRaw>,
}

#[derive(Deserialize)]
struct ManifestVerRaw {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    url: String,
    #[serde(rename = "releaseTime")]
    release_time: String,
}

pub async fn fetch_version_manifest(dirs: &AppDirs, force: bool) -> Result<Vec<McVersionItem>, String> {
    let cache_path = dirs.cache.join("mojang_manifest_v2.json");
    if !force && cache_path.is_file() {
        if let Ok(meta) = fs::metadata(&cache_path) {
            if let Ok(mod_t) = meta.modified() {
                if mod_t.elapsed().map(|d| d.as_secs() < 1800).unwrap_or(false) {
                    if let Ok(txt) = fs::read_to_string(&cache_path) {
                        if let Ok(items) = serde_json::from_str::<Vec<McVersionItem>>(&txt) {
                            if !items.is_empty() {
                                return Ok(items);
                            }
                        }
                    }
                }
            }
        }
    }

    let client = reqwest::Client::new();
    let raw: ManifestRaw = client
        .get("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
        .send()
        .await
        .map_err(|e| format!("Mojang manifest error: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Mojang manifest HTTP: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Mojang manifest JSON: {e}"))?;

    let items: Vec<McVersionItem> = raw
        .versions
        .into_iter()
        .map(|v| McVersionItem {
            id: v.id,
            kind: v.kind,
            url: v.url,
            release_time: v.release_time,
        })
        .collect();

    if let Ok(txt) = serde_json::to_string(&items) {
        let _ = fs::write(&cache_path, txt);
    }
    Ok(items)
}

pub fn current_os_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

pub fn current_arch_name() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "x64"
    }
}

pub fn eval_rules(rules: Option<&Value>, features: &HashSet<&str>) -> bool {
    let Some(arr) = rules.and_then(|v| v.as_array()) else {
        return true;
    };
    if arr.is_empty() {
        return true;
    }
    let os = current_os_name();
    let arch = current_arch_name();
    let mut allowed = false;

    for rule in arr {
        let action = rule.get("action").and_then(|v| v.as_str()).unwrap_or("allow");
        let mut matches = true;

        if let Some(os_obj) = rule.get("os").and_then(|v| v.as_object()) {
            if let Some(name) = os_obj.get("name").and_then(|v| v.as_str()) {
                if name != os {
                    matches = false;
                }
            }
            if let Some(r_arch) = os_obj.get("arch").and_then(|v| v.as_str()) {
                if r_arch != arch && !(r_arch == "x86" && arch == "x86") {
                    matches = false;
                }
            }
        }
        if let Some(feat_obj) = rule.get("features").and_then(|v| v.as_object()) {
            for (fk, fv) in feat_obj {
                let want = fv.as_bool().unwrap_or(false);
                if features.contains(fk.as_str()) != want {
                    matches = false;
                }
            }
        }
        if matches {
            allowed = action == "allow";
        }
    }
    allowed
}

pub fn maven_coords_to_relpath(coords: &str) -> Option<String> {
    // group:artifact:version[:classifier][@ext]
    let (main_part, ext) = if let Some((l, r)) = coords.split_once('@') {
        (l, r)
    } else {
        (coords, "jar")
    };
    let parts: Vec<&str> = main_part.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group_path = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).copied();
    let file = match classifier {
        Some(c) if !c.is_empty() => format!("{artifact}-{version}-{c}.{ext}"),
        _ => format!("{artifact}-{version}.{ext}"),
    };
    Some(format!("{group_path}/{artifact}/{version}/{file}"))
}

pub async fn download_file_verified(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_sha1: Option<&str>,
) -> Result<(), String> {
    if dest.is_file() {
        if let Some(want) = expected_sha1 {
            if let Ok(got) = sha1_file(dest) {
                if got.eq_ignore_ascii_case(want) {
                    return Ok(());
                }
            }
        } else if fs::metadata(dest).map(|m| m.len() > 0).unwrap_or(false) {
            return Ok(());
        }
    }

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
    }
    let bytes = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("download {url}: {e}"))?
        .error_for_status()
        .map_err(|e| format!("HTTP {url}: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("read {url}: {e}"))?;

    let tmp = dest.with_extension("part");
    {
        let mut f = File::create(&tmp).map_err(|e| format!("create {}: {e}", tmp.display()))?;
        f.write_all(&bytes).map_err(|e| format!("write: {e}"))?;
    }
    if let Some(want) = expected_sha1 {
        let got = sha1_file(&tmp)?;
        if !got.eq_ignore_ascii_case(want) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("SHA1 mismatch for {url}: got {got}, expected {want}"));
        }
    }
    fs::rename(&tmp, dest).map_err(|e| format!("rename {}: {e}", dest.display()))?;
    Ok(())
}

pub async fn ensure_vanilla_json(dirs: &AppDirs, mc_ver: &str) -> Result<Value, String> {
    let ver_dir = dirs.versions.join(mc_ver);
    let json_path = ver_dir.join(format!("{mc_ver}.json"));
    if json_path.is_file() {
        if let Ok(txt) = fs::read_to_string(&json_path) {
            if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                return Ok(v);
            }
        }
    }

    let manifest = fetch_version_manifest(dirs, false).await?;
    let entry = manifest
        .into_iter()
        .find(|v| v.id == mc_ver)
        .ok_or_else(|| format!("Версия Minecraft {mc_ver} не найдена в манифесте Mojang"))?;

    let client = reqwest::Client::new();
    let v: Value = client
        .get(&entry.url)
        .send()
        .await
        .map_err(|e| format!("Version JSON error: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Version JSON HTTP: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Version JSON parse: {e}"))?;

    fs::create_dir_all(&ver_dir).map_err(|e| e.to_string())?;
    let txt = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    fs::write(&json_path, txt).map_err(|e| e.to_string())?;
    Ok(v)
}

pub struct PreparedClientFiles {
    pub classpath: Vec<PathBuf>,
    pub natives_dir: PathBuf,
    pub assets_index_id: String,
    pub main_class: String,
    pub jvm_args: Vec<Value>,
    pub game_args: Vec<Value>,
    pub legacy_args: Option<String>,
    pub java_major: u32,
}

#[derive(Clone)]
struct DownloadTask {
    url: String,
    dest: PathBuf,
    sha1: Option<String>,
}

pub async fn prepare_client_files(
    app: Option<&AppHandle>,
    dirs: &AppDirs,
    task_id: &str,
    mc_ver: &str,
    profile_json: &Value,
    extra_lib_roots: &[PathBuf],
) -> Result<PreparedClientFiles, String> {
    let vanilla = ensure_vanilla_json(dirs, mc_ver).await?;
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut tasks: Vec<DownloadTask> = Vec::new();
    let mut classpath: Vec<PathBuf> = Vec::new();
    let mut seen_cp: HashSet<PathBuf> = HashSet::new();
    let mut native_jars: Vec<(PathBuf, Vec<String>)> = Vec::new();

    let features: HashSet<&str> = HashSet::new();

    // 1. Client JAR
    let client_jar = dirs.versions.join(mc_ver).join(format!("{mc_ver}.jar"));
    if let Some(dl) = vanilla.pointer("/downloads/client") {
        let url = dl["url"].as_str().ok_or("Нет URL клиентского JAR")?;
        let sha1 = dl["sha1"].as_str().map(|s| s.to_owned());
        tasks.push(DownloadTask {
            url: url.to_owned(),
            dest: client_jar.clone(),
            sha1,
        });
    }

    // 2. Collect libraries (profile_json first so loader libs take precedence, then vanilla)
    let mut all_libs: Vec<&Value> = Vec::new();
    if let Some(arr) = profile_json.get("libraries").and_then(|v| v.as_array()) {
        all_libs.extend(arr.iter());
    }
    if let Some(arr) = vanilla.get("libraries").and_then(|v| v.as_array()) {
        all_libs.extend(arr.iter());
    }

    let os = current_os_name();
    let arch_bits = if cfg!(target_pointer_width = "64") { "64" } else { "32" };

    for lib in all_libs {
        if !eval_rules(lib.get("rules"), &features) {
            continue;
        }
        // Classpath jar: the main artifact, or the classifier the library name asks for explicitly
        // (e.g. `net.minecraftforge:forge:1.12.2-...:universal`). An entry that only carries natives
        // in `downloads.classifiers` (`lwjgl-platform`, `jinput-platform`, `twitch-platform` in
        // 1.7.10-1.12.2) has no classpath jar at all - those natives are extracted below, and
        // guessing a main jar from the name only risks a 404.
        if let Some(art) = classpath_artifact(lib) {
            let rel = art["path"]
                .as_str()
                .map(|s| s.to_owned())
                .or_else(|| lib.get("name").and_then(|v| v.as_str()).and_then(maven_coords_to_relpath));
            if let Some(rel_path) = rel {
                let dest = find_existing_lib(dirs, extra_lib_roots, &rel_path)
                    .unwrap_or_else(|| dirs.libraries.join(&rel_path));
                if let Some(url) = art["url"].as_str().filter(|u| !u.is_empty()) {
                    if !dest.is_file() {
                        tasks.push(DownloadTask {
                            url: url.to_owned(),
                            dest: dest.clone(),
                            sha1: art["sha1"].as_str().map(|s| s.to_owned()),
                        });
                    }
                }
                if seen_cp.insert(dest.clone()) {
                    classpath.push(dest);
                }
            }
        } else if lib.get("downloads").is_none() {
            // "name + url" form used by Fabric / Quilt / Forge profiles
            if let Some(name) = lib.get("name").and_then(|v| v.as_str()) {
                if let Some(rel_path) = maven_coords_to_relpath(name) {
                    let dest = find_existing_lib(dirs, extra_lib_roots, &rel_path)
                        .unwrap_or_else(|| dirs.libraries.join(&rel_path));
                    if !dest.is_file() {
                        let base = lib
                            .get("url")
                            .and_then(|v| v.as_str())
                            .unwrap_or("https://libraries.minecraft.net/");
                        let base_trim = base.trim_end_matches('/');
                        tasks.push(DownloadTask {
                            url: format!("{base_trim}/{rel_path}"),
                            dest: dest.clone(),
                            sha1: lib.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_owned()),
                        });
                    }
                    if seen_cp.insert(dest.clone()) {
                        classpath.push(dest);
                    }
                }
            }
        }

        // Natives classifier handling (older MC versions)
        if let Some(natives_map) = lib.get("natives").and_then(|v| v.as_object()) {
            if let Some(raw_cls) = natives_map.get(os).and_then(|v| v.as_str()) {
                let cls = raw_cls.replace("${arch}", arch_bits);
                if let Some(n_art) = lib.pointer(&format!("/downloads/classifiers/{cls}")) {
                    if let (Some(rel), Some(url)) = (n_art["path"].as_str(), n_art["url"].as_str()) {
                        let dest = dirs.libraries.join(rel);
                        let excl: Vec<String> = lib
                            .pointer("/extract/exclude")
                            .and_then(|v| v.as_array())
                            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_owned())).collect())
                            .unwrap_or_default();
                        tasks.push(DownloadTask {
                            url: url.to_owned(),
                            dest: dest.clone(),
                            sha1: n_art["sha1"].as_str().map(|s| s.to_owned()),
                        });
                        native_jars.push((dest, excl));
                    }
                }
            }
        }
    }

    if seen_cp.insert(client_jar.clone()) {
        classpath.push(client_jar.clone());
    }

    // 3. Asset Index + Objects
    let asset_idx_id = vanilla
        .pointer("/assetIndex/id")
        .and_then(|v| v.as_str())
        .unwrap_or("legacy")
        .to_owned();
    let idx_path = dirs.assets.join("indexes").join(format!("{asset_idx_id}.json"));
    if let Some(idx_url) = vanilla.pointer("/assetIndex/url").and_then(|v| v.as_str()) {
        let sha = vanilla.pointer("/assetIndex/sha1").and_then(|v| v.as_str());
        download_file_verified(&client, idx_url, &idx_path, sha).await?;
    }

    if let Ok(idx_txt) = fs::read_to_string(&idx_path) {
        if let Ok(idx_json) = serde_json::from_str::<Value>(&idx_txt) {
            if let Some(objs) = idx_json.get("objects").and_then(|v| v.as_object()) {
                for (_name, obj) in objs {
                    if let Some(hash) = obj.get("hash").and_then(|v| v.as_str()) {
                        if hash.len() >= 2 {
                            let prefix = &hash[..2];
                            let dest = dirs.assets.join("objects").join(prefix).join(hash);
                            if !dest.is_file() {
                                tasks.push(DownloadTask {
                                    url: format!("https://resources.download.minecraft.net/{prefix}/{hash}"),
                                    dest,
                                    sha1: Some(hash.to_owned()),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Parallel async downloads (16 concurrent)
    let total = tasks.len() as u64;
    if total > 0 {
        emit_progress(app, task_id, &format!("Загрузка файлов ({total})..."), 0, total, false, None);
        let done_cnt = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let client_ref = &client;
        let results: Vec<Result<(), String>> = stream::iter(tasks)
            .map(|t| {
                let cnt = std::sync::Arc::clone(&done_cnt);
                async move {
                    let res = download_file_verified(client_ref, &t.url, &t.dest, t.sha1.as_deref()).await;
                    let c = cnt.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if c % 10 == 0 || c == total {
                        emit_progress(app, task_id, &format!("Загрузка файлов: {c}/{total}"), c, total, false, None);
                    }
                    res
                }
            })
            .buffer_unordered(16)
            .collect()
            .await;

        for r in results {
            r?;
        }
    }

    // 5. Extract natives
    let natives_dir = dirs.versions.join(mc_ver).join("natives");
    fs::create_dir_all(&natives_dir).map_err(|e| e.to_string())?;
    for (njar, excludes) in native_jars {
        if let Ok(f) = File::open(&njar) {
            if let Ok(mut za) = ZipArchive::new(f) {
                for i in 0..za.len() {
                    if let Ok(mut ent) = za.by_index(i) {
                        let name = ent.name().to_owned();
                        if ent.is_dir() || name.starts_with("META-INF/") || excludes.iter().any(|ex| name.starts_with(ex)) {
                            continue;
                        }
                        if let Some(fname) = Path::new(&name).file_name() {
                            let target = natives_dir.join(fname);
                            if !target.is_file() {
                                if let Ok(mut out) = File::create(&target) {
                                    let _ = std::io::copy(&mut ent, &mut out);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let main_class = profile_json
        .get("mainClass")
        .and_then(|v| v.as_str())
        .or_else(|| vanilla.get("mainClass").and_then(|v| v.as_str()))
        .unwrap_or("net.minecraft.client.main.Main")
        .to_owned();

    let mut jvm_args = Vec::new();
    if let Some(arr) = vanilla.pointer("/arguments/jvm").and_then(|v| v.as_array()) {
        jvm_args.extend(arr.iter().cloned());
    }
    if let Some(arr) = profile_json.pointer("/arguments/jvm").and_then(|v| v.as_array()) {
        jvm_args.extend(arr.iter().cloned());
    }

    let mut game_args = Vec::new();
    if let Some(arr) = vanilla.pointer("/arguments/game").and_then(|v| v.as_array()) {
        game_args.extend(arr.iter().cloned());
    }
    if let Some(arr) = profile_json.pointer("/arguments/game").and_then(|v| v.as_array()) {
        game_args.extend(arr.iter().cloned());
    }

    let legacy_args = profile_json
        .get("minecraftArguments")
        .and_then(|v| v.as_str())
        .or_else(|| vanilla.get("minecraftArguments").and_then(|v| v.as_str()))
        .map(|s| s.to_owned());

    let java_major = vanilla
        .pointer("/javaVersion/majorVersion")
        .and_then(|v| v.as_u64())
        .map(|n| n as u32)
        .unwrap_or_else(|| crate::core::java::required_java_for_mc(mc_ver));

    Ok(PreparedClientFiles {
        classpath,
        natives_dir,
        assets_index_id: asset_idx_id,
        main_class,
        jvm_args,
        game_args,
        legacy_args,
        java_major,
    })
}

/// The jar a library entry contributes to the classpath: its main artifact, or the classifier its
/// name asks for explicitly (e.g. `net.minecraftforge:forge:1.12.2-...:universal`).
///
/// Returns `None` for entries that only carry natives in `downloads.classifiers`
/// (`lwjgl-platform`, `jinput-platform`, `twitch-platform` in 1.7.10-1.12.2): the official launcher
/// puts nothing of theirs on the classpath, and guessing a main jar from the name only risks a 404.
pub(crate) fn classpath_artifact(lib: &Value) -> Option<&Value> {
    if let Some(art) = lib.pointer("/downloads/artifact") {
        return Some(art);
    }
    let classifiers = lib.pointer("/downloads/classifiers")?;
    let wanted = lib
        .get("name")
        .and_then(|v| v.as_str())
        .and_then(|n| n.split(':').nth(3))
        .map(|c| c.split('@').next().unwrap_or(c))
        .filter(|c| !c.is_empty())?;
    classifiers.get(wanted)
}

fn find_existing_lib(dirs: &AppDirs, extra_roots: &[PathBuf], rel: &str) -> Option<PathBuf> {
    for r in extra_roots {
        let p = r.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    let p = dirs.libraries.join(rel);
    if p.is_file() {
        return Some(p);
    }
    None
}

/// Deduplication key for a classpath entry: `<group/artifact directory>|<classifier>`.
///
/// Maven layout is `<group>/<artifact>/<version>/<artifact>-<version>[-<classifier>].jar`.
/// Jars that differ only by classifier are **not** interchangeable: `lwjgl-3.3.1.jar` holds the Java
/// classes while `lwjgl-3.3.1-natives-windows*.jar` hold only native libraries. Deduplicating by
/// artifact alone collapsed them into the last natives jar, so the client started without
/// `org.lwjgl.system.MemoryUtil` (`NoClassDefFoundError` in `RenderSystem`), and Forge/NeoForge lost
/// one of their `universal` / `client` jars the same way.
fn classpath_dedup_key(p: &Path) -> String {
    let file = p
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let version_dir = p.parent();
    let version = version_dir
        .and_then(|d| d.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let artifact_dir = version_dir
        .and_then(|d| d.parent())
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned());
    let artifact = Path::new(&artifact_dir)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let stem = file.strip_suffix(".jar").unwrap_or(file.as_str());
    let base = format!("{artifact}-{version}");
    let classifier = if stem == base.as_str() {
        ""
    } else {
        stem.strip_prefix(base.as_str())
            .and_then(|rest| rest.strip_prefix('-'))
            // Non-Maven layout (e.g. versions/1.20.1/1.20.1.jar): keep the whole file name so
            // unrelated jars never share a key.
            .unwrap_or(stem)
    };

    format!("{artifact_dir}|{classifier}")
}

pub fn merge_dedup_classpath(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for p in paths {
        // Deduplicate same Maven group/artifact + classifier so loader overrides vanilla ASM/Mixin
        // cleanly: `prepare_client_files` lists profile (loader) libraries first, so the first entry
        // for a key is the loader's build and wins over the vanilla one.
        if seen.insert(classpath_dedup_key(p)) {
            out.push(p.clone());
        }
    }
    out
}
