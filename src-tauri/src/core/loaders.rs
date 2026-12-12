use crate::core::dirs::AppDirs;
use crate::core::java::{
    emit_progress, install_temurin_java, java_major_from_metadata, pick_best_java,
    recommended_java_for_paper,
};
use crate::core::mc_meta::{download_file_verified, ensure_vanilla_json, fetch_version_manifest};
use super::server_core::{forge_launch_args, PreparedJar, PreparedServerCore};
use crate::models::LoaderKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::AppHandle;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
// Paper's download service expects an identifiable client with a contact URL.
const USER_AGENT: &str = concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION"), " (+https://github.com/for1lord/HostDeckLauncher)");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoaderVersionItem {
    pub version: String,
    pub stable: bool,
}

pub async fn list_loader_versions(loader: &LoaderKind, mc_ver: &str) -> Result<Vec<LoaderVersionItem>, String> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;

    match loader {
        LoaderKind::Vanilla => Ok(vec![LoaderVersionItem {
            version: mc_ver.to_owned(),
            stable: true,
        }]),
        LoaderKind::Fabric => {
            let url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc_ver}");
            let arr: Vec<Value> = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Fabric meta: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Fabric HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Fabric JSON: {e}"))?;
            Ok(arr
                .into_iter()
                .filter_map(|x| {
                    let ver = x.pointer("/loader/version")?.as_str()?.to_owned();
                    let stable = x.pointer("/loader/stable").and_then(|v| v.as_bool()).unwrap_or(false);
                    Some(LoaderVersionItem { version: ver, stable })
                })
                .collect())
        }
        LoaderKind::Quilt => {
            let url = format!("https://meta.quiltmc.org/v3/versions/loader/{mc_ver}");
            let arr: Vec<Value> = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Quilt meta: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Quilt HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Quilt JSON: {e}"))?;
            Ok(arr
                .into_iter()
                .filter_map(|x| {
                    let ver = x.pointer("/loader/version")?.as_str()?.to_owned();
                    Some(LoaderVersionItem {
                        stable: !ver.contains("beta"),
                        version: ver,
                    })
                })
                .collect())
        }
        LoaderKind::NeoForge => {
            // NeoForge versions start with `<minor>.<patch>.` for MC 1.<minor>.<patch> (e.g. 21.1.x for 1.21.1)
            let prefix = neoforge_prefix(mc_ver);
            let url = "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge";
            let data: Value = client
                .get(url)
                .send()
                .await
                .map_err(|e| format!("NeoForge meta: {e}"))?
                .error_for_status()
                .map_err(|e| format!("NeoForge HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("NeoForge JSON: {e}"))?;
            let mut vers: Vec<LoaderVersionItem> = data["versions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .filter(|v| prefix.is_empty() || v.starts_with(&prefix))
                .map(|v| LoaderVersionItem {
                    version: v.to_owned(),
                    stable: !v.contains("beta") && !v.contains("alpha"),
                })
                .collect();
            vers.reverse();
            Ok(vers)
        }
        LoaderKind::Forge => {
            let url = "https://maven.minecraftforge.net/api/maven/versions/releases/net/minecraftforge/forge";
            let data: Value = client
                .get(url)
                .send()
                .await
                .map_err(|e| format!("Forge meta: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Forge HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Forge JSON: {e}"))?;
            let prefix = format!("{mc_ver}-");
            let mut vers: Vec<LoaderVersionItem> = data["versions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .filter(|v| v.starts_with(&prefix))
                .map(|v| LoaderVersionItem {
                    version: v[prefix.len()..].to_owned(),
                    stable: true,
                })
                .collect();
            vers.reverse();
            Ok(vers)
        }
    }
}

fn neoforge_prefix(mc_ver: &str) -> String {
    let parts: Vec<&str> = mc_ver.split('.').collect();
    if parts.first() == Some(&"1") {
        // 1.<minor>.<patch> -> <minor>.<patch>.  (1.21.1 -> 21.1., 1.21 -> 21.0.)
        let minor = parts.get(1).copied().unwrap_or("0");
        let patch = parts.get(2).copied().unwrap_or("0");
        format!("{minor}.{patch}.")
    } else if parts.len() >= 2 && parts[0].parse::<u32>().map(|n| n >= 26).unwrap_or(false) {
        // 26.x releases: NeoForge versions are <mc version>.0.<build> (26.3 -> 26.3.0.119) or
        // <mc version>.<build> when the patch is part of the MC version (26.1.2 -> 26.1.2.71).
        if parts.len() >= 3 {
            format!("{mc_ver}.")
        } else {
            format!("{mc_ver}.0.")
        }
    } else {
        String::new()
    }
}

/// Minecraft version a NeoForge version belongs to (`21.1.77` -> `1.21.1`, `26.3.0.119` -> `26.3`).
pub(crate) fn neoforge_mc_version(v: &str) -> Option<String> {
    if v.contains("alpha") || v.contains("beta") || v.contains('+') {
        return None;
    }
    let nums: Vec<&str> = v.split('.').collect();
    let major: u32 = nums.first()?.parse::<u32>().ok()?;
    let minor: u32 = nums.get(1)?.parse::<u32>().ok()?;
    if (26..40).contains(&major) {
        let patch: u32 = nums
            .get(2)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        Some(if patch == 0 {
            format!("{major}.{minor}")
        } else {
            format!("{major}.{minor}.{patch}")
        })
    } else if (20..26).contains(&major) {
        Some(if minor == 0 {
            format!("1.{major}")
        } else {
            format!("1.{major}.{minor}")
        })
    } else {
        None
    }
}

fn version_sort_key(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect()
}

/// Minecraft versions a server core can be installed for, newest first, releases only.
pub async fn list_server_versions(dirs: &AppDirs, core: &str) -> Result<Vec<String>, String> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;

    let mut out: Vec<String> = Vec::new();
    let core_low = core.to_lowercase();
    match core_low.as_str() {
        "paper" => {
            let data: Value = client
                .get("https://fill.papermc.io/v3/projects/paper")
                .send()
                .await
                .map_err(|e| format!("Paper API: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Paper HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Paper JSON: {e}"))?;
            // v3: { "versions": { "<family>": ["1.21.4", ...] } }
            if let Some(map) = data.pointer("/versions").and_then(|v| v.as_object()) {
                for arr in map.values() {
                    for v in arr.as_array().into_iter().flatten() {
                        if let Some(s) = v.as_str() {
                            out.push(s.to_owned());
                        }
                    }
                }
            }
        }
        "purpur" => {
            let data: Value = client
                .get("https://api.purpurmc.org/v2/purpur")
                .send()
                .await
                .map_err(|e| format!("Purpur API: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Purpur HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Purpur JSON: {e}"))?;
            for v in data.pointer("/versions").and_then(|v| v.as_array()).into_iter().flatten() {
                if let Some(s) = v.as_str() {
                    out.push(s.to_owned());
                }
            }
        }
        "vanilla" => {
            let items = fetch_version_manifest(dirs, false).await?;
            out.extend(
                items
                    .into_iter()
                    .filter(|v| v.kind == "release")
                    .map(|v| v.id),
            );
        }
        "fabric" => {
            let arr: Vec<Value> = client
                .get("https://meta.fabricmc.net/v2/versions/game")
                .send()
                .await
                .map_err(|e| format!("Fabric meta: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Fabric HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Fabric JSON: {e}"))?;
            out.extend(
                arr.into_iter()
                    .filter(|x| x["stable"].as_bool() == Some(true))
                    .filter_map(|x| x["version"].as_str().map(|s| s.to_owned())),
            );
        }
        "neoforge" => {
            let data: Value = client
                .get("https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge")
                .send()
                .await
                .map_err(|e| format!("NeoForge meta: {e}"))?
                .error_for_status()
                .map_err(|e| format!("NeoForge HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("NeoForge JSON: {e}"))?;
            for v in data["versions"].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
                if let Some(mc) = neoforge_mc_version(v) {
                    out.push(mc);
                }
            }
        }
        "forge" => {
            let data: Value = client
                .get("https://maven.minecraftforge.net/api/maven/versions/releases/net/minecraftforge/forge")
                .send()
                .await
                .map_err(|e| format!("Forge meta: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Forge HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Forge JSON: {e}"))?;
            // Forge versions are `<mc version>-<forge version>`
            for v in data["versions"].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
                if let Some((mc, _)) = v.split_once('-') {
                    out.push(mc.to_owned());
                }
            }
        }
        _ => return Err(format!("Неизвестное ядро: {core}")),
    }

    // Releases only (no -rc / -pre / snapshot ids like 26w14a), without duplicates, newest first.
    let mut seen: HashSet<String> = HashSet::new();
    out.retain(|v| !v.contains('-') && !v.contains('w') && seen.insert(v.clone()));
    out.sort_by(|a, b| version_sort_key(b).cmp(&version_sort_key(a)));
    Ok(out)
}

pub async fn resolve_or_install_client_loader(
    app: Option<&AppHandle>,
    dirs: &AppDirs,
    mc_dir: &Path,
    mc_ver: &str,
    loader: &LoaderKind,
    loader_ver: Option<&str>,
    java_bin: &Path,
) -> Result<(Value, Vec<PathBuf>, String), String> {
    let ver_str = match loader_ver {
        Some(v) if !v.trim().is_empty() => v.trim().to_owned(),
        _ => {
            let list = list_loader_versions(loader, mc_ver).await?;
            // Prefer a stable build; if the MC version only has beta/alpha builds (e.g. NeoForge
            // for 26.1), take the newest one - the list is already newest first.
            list.iter()
                .find(|x| x.stable)
                .or_else(|| list.first())
                .map(|x| x.version.clone())
                .ok_or_else(|| format!("Нет совместимой версии {} для Minecraft {mc_ver}", loader.as_str()))?
        }
    };

    let client = reqwest::Client::new();
    match loader {
        LoaderKind::Vanilla => {
            let v = ensure_vanilla_json(dirs, mc_ver).await?;
            Ok((v, Vec::new(), mc_ver.to_owned()))
        }
        LoaderKind::Fabric => {
            let url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc_ver}/{ver_str}/profile/json");
            let pj: Value = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Fabric profile: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Fabric profile HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Fabric profile JSON: {e}"))?;
            Ok((pj, Vec::new(), ver_str))
        }
        LoaderKind::Quilt => {
            let url = format!("https://meta.quiltmc.org/v3/versions/loader/{mc_ver}/{ver_str}/profile/json");
            let pj: Value = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Quilt profile: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Quilt profile HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Quilt profile JSON: {e}"))?;
            Ok((pj, Vec::new(), ver_str))
        }
        LoaderKind::NeoForge | LoaderKind::Forge => {
            let (id_prefix, jar_url, jar_name) = match loader {
                LoaderKind::NeoForge => (
                    format!("neoforge-{ver_str}"),
                    format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{ver_str}/neoforge-{ver_str}-installer.jar"),
                    format!("neoforge-{ver_str}-installer.jar"),
                ),
                LoaderKind::Forge => (
                    format!("{mc_ver}-forge-{ver_str}"),
                    format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{mc_ver}-{ver_str}/forge-{mc_ver}-{ver_str}-installer.jar"),
                    format!("forge-{mc_ver}-{ver_str}-installer.jar"),
                ),
                _ => unreachable!(),
            };

            let inst_ver_json = mc_dir.join("versions").join(&id_prefix).join(format!("{id_prefix}.json"));
            if !inst_ver_json.is_file() {
                emit_progress(app, "loader", &format!("Скачивание установщика {} {ver_str}...", loader.as_str()), 10, 100, false, None);
                let installer_path = dirs.cache.join(&jar_name);
                download_file_verified(&client, &jar_url, &installer_path, None).await?;

                // Official Forge/NeoForge installer expects launcher_profiles.json in target .minecraft
                let lp = mc_dir.join("launcher_profiles.json");
                if !lp.is_file() {
                    fs::create_dir_all(mc_dir).map_err(|e| e.to_string())?;
                    fs::write(&lp, r#"{"profiles":{}}"#).map_err(|e| e.to_string())?;
                }

                emit_progress(app, "loader", &format!("Установка {} {ver_str} (процессоры)...", loader.as_str()), 55, 100, false, None);
                let mut cmd = Command::new(java_bin);
                cmd.arg("-jar")
                    .arg(&installer_path)
                    .arg("--installClient")
                    .arg(mc_dir)
                    .current_dir(mc_dir);
                #[cfg(windows)]
                cmd.creation_flags(CREATE_NO_WINDOW);
                let out = cmd.output().map_err(|e| format!("Ошибка запуска установщика: {e}"))?;
                if !out.status.success() {
                    let err_txt = String::from_utf8_lossy(&out.stderr);
                    return Err(format!("Установщик {} завершился с ошибкой: {}", loader.as_str(), err_txt));
                }
            }

            // Locate generated version JSON inside mc_dir/versions
            let json_path = find_installed_loader_json(mc_dir, &id_prefix, loader.as_str(), &ver_str)
                .ok_or_else(|| format!("Не найден profile JSON после установки {} {ver_str}", loader.as_str()))?;
            let txt = fs::read_to_string(&json_path).map_err(|e| e.to_string())?;
            let pj: Value = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
            let extra_libs = vec![mc_dir.join("libraries")];
            emit_progress(app, "loader", &format!("{} {ver_str} готов", loader.as_str()), 100, 100, true, None);
            Ok((pj, extra_libs, ver_str))
        }
    }
}

fn find_installed_loader_json(mc_dir: &Path, expected_id: &str, loader_name: &str, ver: &str) -> Option<PathBuf> {
    let direct = mc_dir.join("versions").join(expected_id).join(format!("{expected_id}.json"));
    if direct.is_file() {
        return Some(direct);
    }
    let vdir = mc_dir.join("versions");
    let rd = fs::read_dir(vdir).ok()?;
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if name.to_lowercase().contains(loader_name) && name.contains(ver) {
            let cand = ent.path().join(format!("{name}.json"));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub(super) async fn prepare_server_core(
    app: Option<&AppHandle>,
    dirs: &AppDirs,
    server_dir: &Path,
    core: &str,
    mc_ver: &str,
    loader_ver: Option<&str>,
) -> Result<PreparedServerCore, String> {
    let valid_version = |s: &str| !s.is_empty() && s != "." && s != ".." &&
        s.bytes().all(|b| b.is_ascii_alphanumeric() || b".+-_".contains(&b));
    if !valid_version(mc_ver) || loader_ver.is_some_and(|v| !valid_version(v)) {
        return Err("Некорректная версия Minecraft или загрузчика".into());
    }
    fs::create_dir_all(server_dir).map_err(|e| e.to_string())?;

    let core_low = core.to_lowercase();
    let need_java = match core_low.as_str() {
        "paper" | "purpur" => recommended_java_for_paper(mc_ver),
        "vanilla" | "fabric" | "neoforge" | "forge" => {
            let metadata = ensure_vanilla_json(dirs, mc_ver).await?;
            java_major_from_metadata(&metadata, mc_ver)
        }
        _ => return Err(format!("Неизвестное ядро: {core}")),
    };
    let java = match pick_best_java(dirs, need_java) {
        Some(j) => j,
        None => install_temurin_java(app, dirs, need_java).await?,
    };

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;

    let (url, sha1, sha256, resolved_loader) = match core_low.as_str() {
        "paper" => {
            let url = format!("https://fill.papermc.io/v3/projects/paper/versions/{mc_ver}/builds/latest");
            let data: Value = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Paper API: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Paper HTTP: {e}"))?
                .json()
                .await
                .map_err(|e| format!("Paper JSON: {e}"))?;
            let dl_url = data
                .pointer("/downloads/server:default/url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| format!("Нет сборки Paper для {mc_ver}"))?;
            let sha256 = data.pointer("/downloads/server:default/checksums/sha256").and_then(Value::as_str);
            (dl_url.to_owned(), None, sha256.map(str::to_owned), None)
        }
        "purpur" => {
            let dl_url = format!("https://api.purpurmc.org/v2/purpur/{mc_ver}/latest/download");
            (dl_url, None, None, None)
        }
        "vanilla" => {
            let vanilla = ensure_vanilla_json(dirs, mc_ver).await?;
            let dl = vanilla.pointer("/downloads/server").ok_or("Нет серверного JAR для этой версии")?;
            let url = dl["url"].as_str().ok_or("Нет server URL")?;
            let sha = dl["sha1"].as_str();
            (url.to_owned(), sha.map(str::to_owned), None, None)
        }
        "fabric" => {
            let lver = match loader_ver {
                Some(v) if !v.trim().is_empty() => v.trim().to_owned(),
                _ => {
                    let list = list_loader_versions(&LoaderKind::Fabric, mc_ver).await?;
                    list.into_iter().next().map(|x| x.version).ok_or("Нет версии Fabric")?
                }
            };
            let insts: Vec<Value> = client
                .get("https://meta.fabricmc.net/v2/versions/installer")
                .send()
                .await
                .map_err(|e| e.to_string())?
                .json()
                .await
                .map_err(|e| e.to_string())?;
            let inst_ver = insts.first().and_then(|v| v["version"].as_str()).unwrap_or("1.0.1");
            let dl_url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc_ver}/{lver}/{inst_ver}/server/jar");
            (dl_url, None, None, Some(lver))
        }
        "neoforge" | "forge" => {
            let lkind = if core_low == "neoforge" { LoaderKind::NeoForge } else { LoaderKind::Forge };
            let lver = match loader_ver {
                Some(v) if !v.trim().is_empty() => v.trim().to_owned(),
                _ => {
                    let list = list_loader_versions(&lkind, mc_ver).await?;
                    list.into_iter().next().map(|x| x.version).ok_or("Нет версии загрузчика")?
                }
            };
            if !valid_version(&lver) { return Err("Некорректная версия загрузчика".into()); }
            if lkind == LoaderKind::NeoForge && !lver.starts_with(&neoforge_prefix(mc_ver)) {
                return Err(format!("NeoForge {lver} не предназначен для Minecraft {mc_ver}"));
            }
            let (jar_url, jar_name) = if lkind == LoaderKind::NeoForge {
                (
                    format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{lver}/neoforge-{lver}-installer.jar"),
                    format!("neoforge-{lver}-installer.jar"),
                )
            } else {
                (
                    format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{mc_ver}-{lver}/forge-{mc_ver}-{lver}-installer.jar"),
                    format!("forge-{mc_ver}-{lver}-installer.jar"),
                )
            };
            let installer_path = dirs.cache.join(&jar_name);
            download_file_verified(&client, &jar_url, &installer_path, None).await?;
            let mut cmd = Command::new(&java.path);
            cmd.arg("-jar")
                .arg(&installer_path)
                .arg("--installServer")
                .arg(server_dir)
                .current_dir(server_dir);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let out = cmd.output().map_err(|e| format!("Ошибка установщика сервера: {e}"))?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).into_owned());
            }
            let mut command = vec![java.path, "-Xmx4G".into()];
            command.extend(forge_launch_args(server_dir, &core_low, mc_ver, &lver)?);
            command.push("nogui".into());
            return Ok(PreparedServerCore { command, loader_version: Some(lver), jar: None });
        }
        _ => return Err(format!("Неизвестное ядро: {core}")),
    };

    // `server.jar` is a mutable launch slot, not a download cache key: Paper,
    // Purpur, Fabric and Vanilla all use this filename, across all MC versions.
    let staged = tempfile::NamedTempFile::new_in(server_dir).map_err(|e| e.to_string())?.into_temp_path();
    download_file_verified(&client, &url, &staged, sha1.as_deref()).await?;
    if let Some(want) = sha256 {
        if !crate::core::fs_ops::sha256_file(&staged)?.eq_ignore_ascii_case(&want) {
            return Err("SHA-256 скачанного ядра не совпадает с опубликованным".into());
        }
    }
    let jar = PreparedJar::verify(staged, &core_low, mc_ver, resolved_loader.as_deref())?;
    Ok(PreparedServerCore {
        command: vec![java.path, "-Xmx4G".into(), "-Xms1G".into(), "-jar".into(), "server.jar".into(), "nogui".into()],
        loader_version: resolved_loader,
        jar: Some(jar),
    })
}
