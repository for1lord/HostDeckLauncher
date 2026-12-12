use crate::core::dirs::AppDirs;
use crate::models::{Account, AccountKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

pub const LIVE_CLIENT_ID: &str = "00000000402b5328";
pub const LIVE_REDIRECT_URI: &str = "https://login.live.com/oauth20_desktop.srf";

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn offline_uuid(username: &str) -> String {
    let input = format!("OfflinePlayer:{username}");
    Uuid::new_v3(&Uuid::NAMESPACE_DNS, input.as_bytes())
        .simple()
        .to_string()
}

pub fn make_offline_account(username: &str) -> Result<Account, String> {
    let clean = username.trim();
    if clean.is_empty() || clean.len() > 16 || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Ник для оффлайн-профиля: 1–16 латинских букв, цифр или _".to_owned());
    }
    Ok(Account {
        id: format!("off-{}", Uuid::new_v4()),
        kind: AccountKind::Offline,
        username: clean.to_owned(),
        uuid: offline_uuid(clean),
        access_token: None,
        refresh_token: None,
        protected_session: None,
        expires_at: None,
        skin_url: None,
        skin_variant: "classic".to_owned(),
        auth_client_id: None,
        active: true,
    })
}

pub fn live_authorize_url() -> String {
    format!(
        "https://login.live.com/oauth20_authorize.srf?client_id={}&response_type=code&redirect_uri={}&scope=service%3A%3Auser.auth.xboxlive.com%3A%3AMBI_SSL&prompt=select_account",
        LIVE_CLIENT_ID,
        "https%3A%2F%2Flogin.live.com%2Foauth20_desktop.srf"
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCodePrompt {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

pub async fn start_azure_device_code(client_id: &str) -> Result<DeviceCodePrompt, String> {
    let cid = client_id.trim();
    if cid.is_empty() {
        return Err("Укажите Azure Client ID в настройках или используйте стандартный Microsoft Live вход".to_owned());
    }
    let client = reqwest::Client::new();
    let resp: Value = client
        .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode")
        .form(&[("client_id", cid), ("scope", "XboxLive.signin offline_access")])
        .send()
        .await
        .map_err(|e| format!("Microsoft OAuth error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("JSON error: {e}"))?;

    if let Some(err) = resp.get("error_description").and_then(|v| v.as_str()) {
        return Err(err.to_owned());
    }
    Ok(DeviceCodePrompt {
        device_code: resp["device_code"].as_str().unwrap_or("").to_owned(),
        user_code: resp["user_code"].as_str().unwrap_or("").to_owned(),
        verification_uri: resp["verification_uri"]
            .as_str()
            .unwrap_or("https://microsoft.com/link")
            .to_owned(),
        expires_in: resp["expires_in"].as_u64().unwrap_or(900),
        interval: resp["interval"].as_u64().unwrap_or(5),
    })
}

pub async fn poll_azure_device_code(client_id: &str, device_code: &str) -> Result<Account, String> {
    let client = reqwest::Client::new();
    let resp: Value = client
        .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/token")
        .form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", client_id.trim()),
            ("device_code", device_code),
        ])
        .send()
        .await
        .map_err(|e| format!("Token error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("JSON error: {e}"))?;

    if let Some(err) = resp.get("error").and_then(|v| v.as_str()) {
        return Err(match err {
            "authorization_pending" => "Вход ещё не подтверждён в браузере — завершите вход и нажмите снова".to_owned(),
            "slow_down" => "Слишком частая проверка — подождите пару секунд".to_owned(),
            "expired_token" => "Код устройства истёк — запросите новый код".to_owned(),
            "access_denied" => "Доступ отклонён пользователем".to_owned(),
            _ => err.to_owned(),
        });
    }
    let ms_access = resp["access_token"]
        .as_str()
        .ok_or_else(|| "Пустой access_token".to_owned())?;
    let ms_refresh = resp["refresh_token"].as_str().map(|s| s.to_owned());
    finish_xbox_mc_chain(
        &client,
        &format!("d={ms_access}"),
        ms_refresh,
        false,
        Some(client_id.trim().to_owned()),
    )
    .await
}

pub async fn open_live_webview_login(dirs: &AppDirs) -> Result<Account, String> {
    let exe = std::env::current_exe().map_err(|e| format!("exe path: {e}"))?;
    let _ = std::fs::create_dir_all(&dirs.cache);
    let out_file = dirs
        .cache
        .join(format!("ms-oauth-{}.json", Uuid::new_v4().simple()));
    let _ = std::fs::remove_file(&out_file);

    let oauth_cache = dirs.cache.join("ms_oauth_ebwebview");
    let _ = std::fs::create_dir_all(&oauth_cache);

    let out_arg = out_file.to_string_lossy().into_owned();
    let cache_arg = oauth_cache.to_string_lossy().into_owned();

    let status = tokio::task::spawn_blocking(move || {
        std::process::Command::new(&exe)
            .args(["--ms-oauth", &out_arg, &cache_arg])
            .status()
    })
    .await
    .map_err(|e| format!("OAuth task error: {e}"))?
    .map_err(|e| format!("Не удалось запустить окно авторизации: {e}"))?;

    let payload_str = std::fs::read_to_string(&out_file).ok();
    let _ = std::fs::remove_file(&out_file);

    let Some(raw) = payload_str else {
        return Err(format!(
            "Окно входа закрыто без результата (код {})",
            status.code().unwrap_or(-1)
        ));
    };
    let parsed: Value = serde_json::from_str(&raw).map_err(|e| format!("OAuth result JSON: {e}"))?;
    if let Some(err) = parsed.get("error").and_then(|v| v.as_str()) {
        return Err(err.to_owned());
    }
    let code = parsed
        .get("code")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Пустой код авторизации Microsoft".to_owned())?
        .to_owned();

    exchange_live_code(&code).await
}

/// Runs in an isolated child process (`hostdeck-launcher.exe --ms-oauth <out_file> <cache_dir>`)
/// so closing or crashing WebView2 during Microsoft login never destabilizes the main launcher window.
pub fn run_ms_oauth_helper(out_path: PathBuf, cache_dir: PathBuf) {
    let url = live_authorize_url();
    let Ok(parsed) = url.parse::<tauri::Url>() else {
        let _ = std::fs::write(&out_path, json!({ "error": "Invalid Live OAuth URL" }).to_string());
        return;
    };

    let done_flag = Arc::new(Mutex::new(false));
    let done_nav = Arc::clone(&done_flag);
    let done_close = Arc::clone(&done_flag);
    let out_nav = out_path.clone();
    let out_close = out_path.clone();

    let mut ctx = tauri::generate_context!();
    ctx.config_mut().app.windows.clear();

    tauri::Builder::default()
        .setup(move |app| {
            let app_nav = app.handle().clone();
            let win = WebviewWindowBuilder::new(app, "ms-oauth", WebviewUrl::External(parsed))
                .title("Вход Microsoft — HostDeck Launcher")
                .inner_size(520.0, 680.0)
                .center()
                .data_directory(cache_dir)
                .on_navigation(move |nav_url| {
                    let s = nav_url.as_str();
                    if s.starts_with(LIVE_REDIRECT_URI) {
                        if let Some(query) = nav_url.query() {
                            let params: HashMap<String, String> = query
                                .split('&')
                                .filter_map(|kv| {
                                    let mut it = kv.splitn(2, '=');
                                    Some((it.next()?.to_owned(), it.next().unwrap_or("").to_owned()))
                                })
                                .collect();
                            let payload = if let Some(code) = params.get("code") {
                                Some(json!({ "code": code }))
                            } else if let Some(err) = params.get("error") {
                                Some(json!({ "error": format!("Microsoft OAuth: {err}") }))
                            } else {
                                None
                            };
                            if let Some(val) = payload {
                                {
                                    let mut d = done_nav.lock().unwrap();
                                    if !*d {
                                        *d = true;
                                        let _ = std::fs::write(&out_nav, val.to_string());
                                    }
                                }
                                let ah = app_nav.clone();
                                std::thread::spawn(move || {
                                    std::thread::sleep(std::time::Duration::from_millis(160));
                                    ah.exit(0);
                                });
                                return false;
                            }
                        }
                    }
                    true
                })
                .build()
                .map_err(|e| format!("WebView OAuth error: {e}"))?;

            let _ = win.show();
            let _ = win.set_focus();
            Ok(())
        })
        .on_window_event(move |win, ev| {
            if let tauri::WindowEvent::CloseRequested { .. } = ev {
                let mut d = done_close.lock().unwrap();
                if !*d {
                    *d = true;
                    let _ = std::fs::write(
                        &out_close,
                        json!({ "error": "Вход отменён пользователем" }).to_string(),
                    );
                }
                let ah = win.app_handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    ah.exit(0);
                });
            }
        })
        .run(ctx)
        .expect("error running ms-oauth helper");
}

pub async fn exchange_live_code(code: &str) -> Result<Account, String> {
    let client = reqwest::Client::new();
    let resp: Value = client
        .post("https://login.live.com/oauth20_token.srf")
        .form(&[
            ("client_id", LIVE_CLIENT_ID),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", LIVE_REDIRECT_URI),
            ("scope", "service::user.auth.xboxlive.com::MBI_SSL"),
        ])
        .send()
        .await
        .map_err(|e| format!("Live token error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Live JSON error: {e}"))?;

    if let Some(err) = resp.get("error_description").and_then(|v| v.as_str()) {
        return Err(err.to_owned());
    }
    let ms_access = resp["access_token"]
        .as_str()
        .ok_or_else(|| "Microsoft не вернул access_token".to_owned())?;
    let ms_refresh = resp["refresh_token"].as_str().map(|s| s.to_owned());
    finish_xbox_mc_chain(&client, ms_access, ms_refresh, true, None).await
}

pub async fn refresh_microsoft_account(acc: &Account, custom_client_id: &str) -> Result<Account, String> {
    let Some(ref rt) = acc.refresh_token else {
        return Err("Сессия Microsoft недоступна. Войдите в аккаунт заново.".to_owned());
    };
    let client = reqwest::Client::new();
    let effective_cid = acc
        .auth_client_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let trimmed = custom_client_id.trim();
            if acc.auth_client_id.is_some() && !trimmed.is_empty() {
                Some(trimmed)
            } else {
                None
            }
        });
    let use_custom = effective_cid.is_some();
    let resp: Value = if let Some(cid) = effective_cid {
        client
            .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/token")
            .form(&[
                ("client_id", cid),
                ("refresh_token", rt.as_str()),
                ("grant_type", "refresh_token"),
                ("scope", "XboxLive.signin offline_access"),
            ])
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?
    } else {
        client
            .post("https://login.live.com/oauth20_token.srf")
            .form(&[
                ("client_id", LIVE_CLIENT_ID),
                ("refresh_token", rt.as_str()),
                ("grant_type", "refresh_token"),
                ("redirect_uri", LIVE_REDIRECT_URI),
                ("scope", "service::user.auth.xboxlive.com::MBI_SSL"),
            ])
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?
    };

    let ms_access = resp["access_token"]
        .as_str()
        .ok_or_else(|| "Не удалось обновить токен Microsoft — войдите заново".to_owned())?;
    let new_rt = resp["refresh_token"].as_str().map(|s| s.to_owned()).or_else(|| Some(rt.clone()));
    let ticket = if use_custom {
        format!("d={ms_access}")
    } else {
        ms_access.to_owned()
    };
    let mut refreshed = finish_xbox_mc_chain(
        &client,
        &ticket,
        new_rt,
        !use_custom,
        effective_cid.map(|s| s.to_owned()),
    )
    .await?;
    refreshed.id = acc.id.clone();
    refreshed.active = acc.active;
    Ok(refreshed)
}

async fn finish_xbox_mc_chain(
    client: &reqwest::Client,
    rps_ticket: &str,
    refresh_token: Option<String>,
    is_live_raw: bool,
    auth_client_id: Option<String>,
) -> Result<Account, String> {
    let ticket = if is_live_raw {
        format!("d={rps_ticket}")
    } else {
        rps_ticket.to_owned()
    };

    // 1. Xbox Live authenticate
    let xbl: Value = client
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": ticket
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()
        .await
        .map_err(|e| format!("XBL error: {e}"))?
        .error_for_status()
        .map_err(|e| format!("XBL HTTP error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("XBL JSON: {e}"))?;

    let xbl_token = xbl["Token"].as_str().ok_or("XBL не вернул Token")?;
    let uhs = xbl["DisplayClaims"]["xui"][0]["uhs"]
        .as_str()
        .ok_or("XBL не вернул uhs")?;

    // 2. XSTS authorize
    let xsts: Value = client
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .json(&json!({
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbl_token]
            },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()
        .await
        .map_err(|e| format!("XSTS error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("XSTS JSON: {e}"))?;

    if let Some(xerr) = xsts.get("XErr").and_then(|v| v.as_u64()) {
        return Err(match xerr {
            2148916233 => "На этом Microsoft-аккаунте нет профиля Xbox Live".to_owned(),
            2148916238 => "Детский аккаунт требует добавления в семью Xbox".to_owned(),
            _ => format!("Ошибка Xbox XSTS ({xerr})"),
        });
    }
    let xsts_token = xsts["Token"].as_str().ok_or("XSTS не вернул Token")?;

    // 3. Minecraft Services login
    let mc: Value = client
        .post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&json!({
            "identityToken": format!("XBL3.0 x={uhs};{xsts_token}")
        }))
        .send()
        .await
        .map_err(|e| format!("MC login error: {e}"))?
        .error_for_status()
        .map_err(|e| format!("MC login HTTP error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("MC login JSON: {e}"))?;

    let mc_token = mc["access_token"].as_str().ok_or("Нет MC access_token")?.to_owned();
    let expires_in = mc["expires_in"].as_i64().unwrap_or(86400);

    // 4. Profile & ownership
    let prof_resp = client
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&mc_token)
        .send()
        .await
        .map_err(|e| format!("MC profile error: {e}"))?;

    if prof_resp.status().as_u16() == 404 {
        return Err("На этом аккаунте не куплен Minecraft Java Edition".to_owned());
    }
    let prof: Value = prof_resp
        .error_for_status()
        .map_err(|e| format!("MC profile HTTP: {e}"))?
        .json()
        .await
        .map_err(|e| format!("MC profile JSON: {e}"))?;

    let uuid = prof["id"].as_str().ok_or("Профиль без UUID")?.to_owned();
    let username = prof["name"].as_str().ok_or("Профиль без имени")?.to_owned();
    let skin_obj = prof["skins"].as_array().and_then(|arr| {
        arr.iter()
            .find(|s| s["state"].as_str() == Some("ACTIVE"))
            .or_else(|| arr.first())
    });
    let skin_url = skin_obj
        .and_then(|s| s["url"].as_str())
        .map(|s| s.replacen("http://", "https://", 1));
    let skin_variant = skin_obj
        .and_then(|s| s["variant"].as_str())
        .unwrap_or("classic")
        .to_lowercase();

    Ok(Account {
        id: format!("ms-{uuid}"),
        kind: AccountKind::Microsoft,
        username,
        uuid,
        access_token: Some(mc_token),
        refresh_token,
        protected_session: None,
        expires_at: Some(now_unix() + expires_in - 120),
        skin_url,
        skin_variant,
        auth_client_id,
        active: true,
    })
}

pub async fn upload_skin(mc_token: &str, png_bytes: Vec<u8>, variant: &str) -> Result<Value, String> {
    let clean_var = if variant.eq_ignore_ascii_case("slim") { "slim" } else { "classic" };
    let part = reqwest::multipart::Part::bytes(png_bytes)
        .file_name("skin.png")
        .mime_str("image/png")
        .map_err(|e| e.to_string())?;
    let form = reqwest::multipart::Form::new()
        .text("variant", clean_var.to_owned())
        .part("file", part);

    let client = reqwest::Client::new();
    let resp: Value = client
        .post("https://api.minecraftservices.com/minecraft/profile/skins")
        .bearer_auth(mc_token)
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("Skin upload error: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Skin upload HTTP error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Skin upload JSON: {e}"))?;
    Ok(resp)
}
