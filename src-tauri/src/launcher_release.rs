//! GitHub release discovery and verified update staging.
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const RELEASE_API: &str = "https://api.github.com/repos/for1lord/HostDeckLauncher/releases/latest";
const MAX_RESPONSE: usize = 512 * 1024;
const MAX_NOTES_CHARS: usize = 32_000;

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    digest: Option<String>,
    state: String,
    size: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LauncherRelease {
    version: String,
    notes: String,
    #[serde(skip)]
    assets: Vec<GithubAsset>,
}

fn newer_release(release: GithubRelease, current: &str) -> Result<Option<LauncherRelease>, String> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    if !crate::core::launcher_release::is_newer(&release.tag_name, current)? {
        return Ok(None);
    }
    let notes = release.body.unwrap_or_default();
    let mut chars = notes.chars();
    let mut shortened: String = chars.by_ref().take(MAX_NOTES_CHARS).collect();
    if chars.next().is_some() {
        shortened.push_str("\n\n… Описание сокращено.");
    }
    Ok(Some(LauncherRelease {
        version: release.tag_name,
        notes: shortened,
        assets: release.assets,
    }))
}

fn release_checksum<'a>(assets: &'a [GithubAsset], name: &str) -> Result<(&'a str, u64), String> {
    let mut matching = assets
        .iter()
        .filter(|asset| asset.name == name && asset.state == "uploaded");
    let asset = matching
        .next()
        .ok_or("Для этой сборки файла обновления нет в релизе")?;
    if matching.next().is_some() {
        return Err("В релизе несколько файлов с одинаковым именем".into());
    }
    if asset.size == 0 || asset.size > 256 * 1024 * 1024 {
        return Err("Некорректный размер файла обновления".into());
    }
    let checksum = asset
        .digest
        .as_deref()
        .ok_or("GitHub не сообщил SHA-256 файла обновления")?;
    crate::core::update_checksum::parse_github_sha256(checksum)?;
    Ok((checksum, asset.size))
}

#[tauri::command]
pub(crate) async fn check_launcher_release() -> Result<Option<LauncherRelease>, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Не удалось связаться с GitHub: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("GitHub ответил: {}", response.status()));
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE as u64)
    {
        return Err("Ответ GitHub слишком большой".into());
    }
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("Ошибка чтения ответа GitHub: {e}"))?;
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE {
            return Err("Ответ GitHub слишком большой".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let release =
        serde_json::from_slice(&bytes).map_err(|e| format!("Некорректный ответ GitHub: {e}"))?;
    newer_release(release, env!("CARGO_PKG_VERSION"))
}

// GitHub metadata and the file are fetched over HTTPS from the fixed repository.
// SHA-256 detects corruption; it is not an independent signature.
pub(crate) struct PreparedUpdate {
    pub(crate) version: String,
    pub(crate) file_name: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) checksum: String,
}

#[derive(Default)]
pub(crate) struct UpdateSlot {
    busy: std::sync::atomic::AtomicBool,
    prepared: std::sync::Mutex<Option<PreparedUpdate>>,
}

struct DownloadGuard<'a>(&'a std::sync::atomic::AtomicBool);
impl Drop for DownloadGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn current_artifact_kind() -> Result<&'static str, String> {
    use tauri::utils::config::BundleType;
    match tauri::utils::platform::bundle_type() {
        Some(BundleType::Nsis) => Ok("nsis"),
        Some(BundleType::Msi) => Ok("msi"),
        None => Ok("portable"),
        _ => Err("Неизвестный формат установки лаунчера".into()),
    }
}
#[cfg(not(all(windows, target_arch = "x86_64")))]
fn current_artifact_kind() -> Result<&'static str, String> {
    Err("Автообновление доступно только для Windows x64".into())
}

fn update_client() -> Result<reqwest::Client, String> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        let url = attempt.url();
        let allowed = url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "github.com"
                        | "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                        | "github-releases.githubusercontent.com"
                )
            );
        if allowed && attempt.previous().len() < 5 {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    reqwest::Client::builder()
        .redirect(policy)
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())
}

async fn read_limited(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Ошибка загрузки обновления: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "Не удалось скачать файл обновления: HTTP {}",
            response.status()
        ));
    }
    if response
        .content_length()
        .is_some_and(|len| len > limit as u64)
    {
        return Err("Файл обновления слишком большой".into());
    }
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("Ошибка чтения обновления: {e}"))?;
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err("Файл обновления слишком большой".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[tauri::command]
pub(crate) async fn download_launcher_release(
    version: String,
    slot: tauri::State<'_, UpdateSlot>,
) -> Result<String, String> {
    use std::sync::atomic::Ordering;
    if slot
        .busy
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return Err("Обновление уже загружается".into());
    }
    let _guard = DownloadGuard(&slot.busy);
    *slot
        .prepared
        .lock()
        .map_err(|_| "Ошибка хранилища обновления")? = None;
    let kind = current_artifact_kind()?;
    if !crate::core::launcher_release::is_newer(&version, env!("CARGO_PKG_VERSION"))? {
        return Err("Обновление не новее установленной версии".into());
    }
    // Re-check the fixed API endpoint: don't let UI arguments choose an older
    // release, an arbitrary tag, or a different repository.
    let latest = check_launcher_release()
        .await?
        .ok_or("Новая версия больше недоступна")?;
    if latest.version != version {
        return Err("Релиз изменился; повторите проверку обновлений".into());
    }
    let name = crate::core::launcher_release::artifact_name(&version, kind)?;
    let url =
        format!("https://github.com/for1lord/HostDeckLauncher/releases/download/{version}/{name}");
    let client = update_client()?;
    let (checksum, expected_size) = release_checksum(&latest.assets, &name)?;
    let bytes = read_limited(&client, &url, 256 * 1024 * 1024).await?;
    if bytes.len() as u64 != expected_size {
        return Err("Размер загруженного файла не совпадает с GitHub".into());
    }
    crate::core::update_checksum::verify_sha256(&bytes, checksum)?;
    *slot
        .prepared
        .lock()
        .map_err(|_| "Ошибка хранилища обновления")? = Some(PreparedUpdate {
        version,
        file_name: name.clone(),
        bytes,
        checksum: checksum.to_owned(),
    });
    Ok(name)
}

#[tauri::command]
pub(crate) fn discard_launcher_release(slot: tauri::State<'_, UpdateSlot>) -> Result<(), String> {
    if slot.busy.load(std::sync::atomic::Ordering::Acquire) {
        return Err("Обновление ещё загружается".into());
    }
    *slot
        .prepared
        .lock()
        .map_err(|_| "Ошибка хранилища обновления")? = None;
    Ok(())
}

#[tauri::command]
pub(crate) fn install_launcher_release(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    slot: tauri::State<'_, UpdateSlot>,
    stop_servers: bool,
) -> Result<(), String> {
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = (app, state, slot, stop_servers);
        return Err("Автообновление доступно только для Windows x64".into());
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        if slot
            .busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return Err("Обновление уже выполняется".into());
        }
        let _busy = DownloadGuard(&slot.busy);
        let gate = state.update_gate.update()?;
        if !state
            .running_instances
            .lock()
            .map_err(|_| "Ошибка состояния игры")?
            .is_empty()
            || state
                .instances
                .lock()
                .map_err(|_| "Ошибка состояния игры")?
                .iter()
                .any(|x| matches!(x.status.as_str(), "running" | "preparing"))
        {
            return Err("Закройте Minecraft и дождитесь завершения его подготовки".into());
        }
        let servers: Vec<u32> = state
            .server_mgr
            .running
            .lock()
            .map_err(|_| "Ошибка состояния серверов")?
            .keys()
            .copied()
            .collect();
        if !servers.is_empty() && !stop_servers {
            return Err("Для обновления требуется остановить работающие серверы".into());
        }
        let kind = current_artifact_kind()?;
        let prepared_guard = slot
            .prepared
            .lock()
            .map_err(|_| "Ошибка хранилища обновления")?;
        let prepared = prepared_guard
            .as_ref()
            .ok_or("Сначала скачайте и проверьте обновление")?;
        if crate::core::launcher_release::artifact_name(&prepared.version, kind)?
            != prepared.file_name
        {
            return Err("Формат скачанного обновления не совпадает с установкой".into());
        }
        let exe =
            std::env::current_exe().map_err(|e| format!("Не найден исполняемый файл: {e}"))?;
        let stage = tempfile::Builder::new()
            .prefix("hostdeck-update-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let helper = stage.path().join("hostdeck-update-helper.exe");
        std::fs::copy(&exe, &helper)
            .map_err(|e| format!("Не удалось подготовить обновление: {e}"))?;
        std::fs::write(stage.path().join("artifact"), &prepared.bytes)
            .map_err(|e| e.to_string())?;
        let mut child = std::process::Command::new(&helper)
            .arg("--hostdeck-apply-update")
            .arg(std::process::id().to_string())
            .arg(&exe)
            .arg(kind)
            .arg(&prepared.version)
            .arg(&prepared.file_name)
            .arg(&prepared.checksum)
            .spawn()
            .map_err(|e| format!("Не удалось запустить помощник обновления: {e}"))?;
        drop(prepared_guard);
        let deadline = Instant::now() + Duration::from_secs(20);
        while !stage.path().join("ready").is_file() {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return Err(format!("Помощник обновления завершился: {status}"));
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Помощник обновления не ответил".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        for id in servers {
            if let Err(e) = state.server_mgr.stop_server(&state.dirs, id) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Не удалось остановить сервер S{id}: {e}"));
            }
        }
        if !state
            .server_mgr
            .running
            .lock()
            .map_err(|_| "Ошибка состояния серверов")?
            .is_empty()
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Не все серверы остановлены".into());
        }
        let _preserved_stage = stage.keep();
        // Keep the launch gate closed until process exit; the helper waits on
        // this process handle before replacing any file or starting installers.
        std::mem::forget(gate);
        app.exit(0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn asset(name: &str, digest: Option<&str>, state: &str, size: u64) -> GithubAsset {
        GithubAsset {
            name: name.into(),
            digest: digest.map(str::to_owned),
            state: state.into(),
            size,
        }
    }
    #[test]
    fn requires_exact_uploaded_asset_with_size_and_sha256() {
        let hash = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let good = asset("test.exe", Some(hash), "uploaded", 3);
        assert_eq!(release_checksum(&[good], "test.exe").unwrap(), (hash, 3));
        assert!(
            release_checksum(&[asset("other.exe", Some(hash), "uploaded", 3)], "test.exe").is_err()
        );
        assert!(release_checksum(&[asset("test.exe", None, "uploaded", 3)], "test.exe").is_err());
        assert!(release_checksum(&[asset("test.exe", Some(hash), "open", 3)], "test.exe").is_err());
        assert!(
            release_checksum(&[asset("test.exe", Some(hash), "uploaded", 0)], "test.exe").is_err()
        );
        assert!(release_checksum(
            &[
                asset("test.exe", Some(hash), "uploaded", 3),
                asset("test.exe", Some(hash), "uploaded", 3)
            ],
            "test.exe"
        )
        .is_err());
    }
}
