use crate::core::dirs::AppDirs;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashDiagnosis {
    pub has_issue: bool,
    pub severity: String, // "ok" | "warn" | "error"
    pub summary: String,
    pub culprit_mod: Option<String>,
    pub suggestion: String,
    pub log_source: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MclogsUploadResp {
    pub id: String,
    pub url: String,
}

fn find_latest_crash_report(base_dir: &Path) -> Option<PathBuf> {
    let dir = base_dir.join("crash-reports");
    let rd = fs::read_dir(dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let mtime = ent
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(bt, _)| mtime > *bt).unwrap_or(true) {
            best = Some((mtime, p));
        }
    }
    best.map(|(_, p)| p)
}

fn read_tail_utf8(path: &Path, max_bytes: usize) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let slice = if bytes.len() > max_bytes {
        &bytes[bytes.len() - max_bytes..]
    } else {
        &bytes[..]
    };
    Some(String::from_utf8_lossy(slice).into_owned())
}

/// Reads the most informative recent log for either `"instance"` or `"server"`.
pub fn collect_diagnostic_log_text(dirs: &AppDirs, kind: &str, id: &str) -> Result<(String, String), String> {
    let (launcher_log, base_dir) = if kind == "server" {
        let sid: u32 = id.parse().map_err(|_| "Неверный ID сервера".to_owned())?;
        (dirs.logs.join(format!("srv-{sid}.log")), dirs.server_dir(sid))
    } else {
        (dirs.logs.join(format!("inst-{id}.log")), dirs.instance_mc_dir(id))
    };

    if let Some(crash) = find_latest_crash_report(&base_dir) {
        let crash_mtime = fs::metadata(&crash).and_then(|m| m.modified()).ok();
        let launch_mtime = fs::metadata(&launcher_log).and_then(|m| m.modified()).ok();
        // Prefer crash report if launcher log doesn't exist or crash report was written at/after last run.
        let use_crash = match (crash_mtime, launch_mtime) {
            (Some(cm), Some(lm)) => cm >= lm,
            (Some(_), None) => true,
            _ => false,
        };
        if use_crash {
            if let Some(txt) = read_tail_utf8(&crash, 180_000) {
                let name = crash
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("crash-report.txt")
                    .to_owned();
                return Ok((format!("crash-reports/{name}"), txt));
            }
        }
    }

    if let Some(txt) = read_tail_utf8(&launcher_log, 180_000) {
        if !txt.trim().is_empty() {
            let name = launcher_log
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("launcher.log")
                .to_owned();
            return Ok((name, txt));
        }
    }

    let latest = base_dir.join("logs").join("latest.log");
    if let Some(txt) = read_tail_utf8(&latest, 180_000) {
        return Ok(("logs/latest.log".to_owned(), txt));
    }

    Err("Лог ещё пуст — запустите игру или сервер хотя бы один раз".to_owned())
}

fn find_matching_jar_in_mods(mods_dir: Option<&Path>, text: &str) -> Option<String> {
    let dir = mods_dir?;
    let rd = fs::read_dir(dir).ok()?;
    let lower = text.to_ascii_lowercase();
    for ent in rd.flatten() {
        let fname = ent.file_name().to_string_lossy().into_owned();
        if !fname.to_ascii_lowercase().ends_with(".jar") {
            continue;
        }
        let stem = fname
            .trim_end_matches(".jar")
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if stem.len() >= 4 && lower.contains(&stem) {
            return Some(fname);
        }
    }
    None
}

fn pick_error_snippet(lines: &[&str]) -> String {
    let err_lines: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("error")
                || low.contains("exception")
                || low.contains("requires ")
                || low.contains("incompatible")
                || low.contains("caused by")
        })
        .take(6)
        .collect();
    if !err_lines.is_empty() {
        return err_lines.join("\n");
    }
    let tail_start = lines.len().saturating_sub(6);
    lines[tail_start..].join("\n")
}

/// Deterministic PCL2-style analyzer for client and dedicated server crash logs.
pub fn parse_crash_diagnosis(log_source: &str, text: &str, mods_dir: Option<&Path>) -> CrashDiagnosis {
    let lines: Vec<&str> = text.lines().collect();
    let lower = text.to_ascii_lowercase();

    // 1. OutOfMemoryError
    if text.contains("java.lang.OutOfMemoryError") {
        return CrashDiagnosis {
            has_issue: true,
            severity: "error".into(),
            summary: "Нехватка оперативной памяти JVM (OutOfMemoryError)".into(),
            culprit_mod: None,
            suggestion: "Увеличьте выделение RAM (Xmx) на 1024–2048 MB в Настройках или выберите пресет с оптимизацией памяти.".into(),
            log_source: log_source.into(),
            snippet: pick_error_snippet(&lines),
        };
    }

    // 2. UnsupportedClassVersionError -> map JVM class file major to JDK version
    if let Some(pos) = text.find("UnsupportedClassVersionError") {
        let slice = &text[pos..text.len().min(pos + 280)];
        let needed_java = slice
            .split("class file version ")
            .nth(1)
            .and_then(|s| s.split(['.', ' ', ')']).next())
            .and_then(|v| v.parse::<u32>().ok())
            .map(|cf| cf.saturating_sub(44));
        let java_hint = match needed_java {
            Some(j) if (8..=30).contains(&j) => format!("требуется Java {j}"),
            _ => "требуется более новая версия Java".into(),
        };
        return CrashDiagnosis {
            has_issue: true,
            severity: "error".into(),
            summary: format!("Несовместимая версия Java ({java_hint})"),
            culprit_mod: find_matching_jar_in_mods(mods_dir, slice),
            suggestion: "В Настройках профиля выберите «Автовыбор Java» либо установите нужный Temurin JDK (17 или 21).".into(),
            log_source: log_source.into(),
            snippet: pick_error_snippet(&lines),
        };
    }

    // 3. Fabric / Quilt mod resolution & missing dependencies
    if text.contains("Mod resolution failed") || text.contains("Incompatible mods found!") {
        let req_line = lines
            .iter()
            .copied()
            .find(|l| {
                l.contains("requires ")
                    || l.contains("Could not find required mod")
                    || l.contains("is incompatible with")
                    || l.contains("Replace mod ")
            })
            .map(str::trim);
        let culprit = req_line
            .and_then(|l| find_matching_jar_in_mods(mods_dir, l))
            .or_else(|| req_line.map(|l| l.to_owned()));
        return CrashDiagnosis {
            has_issue: true,
            severity: "error".into(),
            summary: "Конфликт или нехватка зависимостей модов (Fabric / Quilt)".into(),
            culprit_mod: culprit,
            suggestion: "Установите недостающую библиотеку, обновите конфликтующий мод или переключите сторону мода на «Оба» перед синхронизацией сервера.".into(),
            log_source: log_source.into(),
            snippet: req_line.map(str::to_owned).unwrap_or_else(|| pick_error_snippet(&lines)),
        };
    }

    // 4. Forge / NeoForge dependency or mod loading failure
    if text.contains("Missing or unsupported mandatory dependencies") || text.contains("ModLoadingException") {
        let detail = lines
            .iter()
            .copied()
            .find(|l| l.contains("Mod ID:") || l.contains("Missing") || l.contains("ModLoadingException"))
            .map(str::trim);
        return CrashDiagnosis {
            has_issue: true,
            severity: "error".into(),
            summary: "Ошибка загрузки модов Forge / NeoForge".into(),
            culprit_mod: detail
                .and_then(|d| find_matching_jar_in_mods(mods_dir, d))
                .or_else(|| detail.map(|d| d.to_owned())),
            suggestion: "Проверьте требуемый загрузчик (Forge vs NeoForge), версию Minecraft и недостающие библиотеки.".into(),
            log_source: log_source.into(),
            snippet: pick_error_snippet(&lines),
        };
    }

    // 5. Server port already in use
    if text.contains("FAILED TO BIND TO PORT") || text.contains("BindException: Address already in use") {
        return CrashDiagnosis {
            has_issue: true,
            severity: "error".into(),
            summary: "Сетевой порт уже занят другим процессом".into(),
            culprit_mod: None,
            suggestion: "Измените порт сервера во вкладке «Обзор» или остановите предыдущий экземпляр сервера.".into(),
            log_source: log_source.into(),
            snippet: pick_error_snippet(&lines),
        };
    }

    // 6. Generic crash or mixin / tick exception
    if lower.contains("fatal")
        || lower.contains("exception in server tick loop")
        || text.contains("---- Minecraft Crash Report ----")
        || text.contains("/ERROR]")
    {
        let jar_guess = find_matching_jar_in_mods(mods_dir, text);
        return CrashDiagnosis {
            has_issue: true,
            severity: if text.contains("---- Minecraft Crash Report ----") || lower.contains("fatal") {
                "error".into()
            } else {
                "warn".into()
            },
            summary: "Обнаружена ошибка во время работы игры или сервера".into(),
            culprit_mod: jar_guess,
            suggestion: "Попробуйте поиск модов «50/50» во вкладке «Контент» или отправьте лог на mclo.gs для разбора.".into(),
            log_source: log_source.into(),
            snippet: pick_error_snippet(&lines),
        };
    }

    CrashDiagnosis {
        has_issue: false,
        severity: "ok".into(),
        summary: "Критических ошибок в последнем логе не найдено".into(),
        culprit_mod: None,
        suggestion: "Если вылет всё равно произошёл, загрузите полный лог на mclo.gs или проверьте совместимость модов.".into(),
        log_source: log_source.into(),
        snippet: pick_error_snippet(&lines),
    }
}

pub fn analyze_logs(dirs: &AppDirs, kind: &str, id: &str) -> Result<CrashDiagnosis, String> {
    let (source, txt) = collect_diagnostic_log_text(dirs, kind, id)?;
    let mods_dir = if kind == "server" {
        let sid: u32 = id.parse().map_err(|_| "Неверный ID сервера".to_owned())?;
        dirs.server_dir(sid).join("mods")
    } else {
        dirs.instance_mc_dir(id).join("mods")
    };
    Ok(parse_crash_diagnosis(
        &source,
        &txt,
        mods_dir.is_dir().then_some(mods_dir.as_path()),
    ))
}

pub async fn upload_log_to_mclogs(dirs: &AppDirs, kind: &str, id: &str) -> Result<MclogsUploadResp, String> {
    let (_source, txt) = collect_diagnostic_log_text(dirs, kind, id)?;
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let resp: Value = client
        .post("https://api.mclo.gs/1/log")
        .form(&[("content", txt.as_str())])
        .send()
        .await
        .map_err(|e| format!("Ошибка отправки на mclo.gs: {e}"))?
        .error_for_status()
        .map_err(|e| format!("mclo.gs вернул ошибку HTTP: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Некорректный ответ mclo.gs: {e}"))?;

    if !resp["success"].as_bool().unwrap_or(false) {
        let err = resp["error"].as_str().unwrap_or("Неизвестная ошибка сервиса");
        return Err(format!("mclo.gs отклонил лог: {err}"));
    }
    let url = resp["url"]
        .as_str()
        .ok_or("mclo.gs не вернул ссылку")?
        .to_owned();
    let log_id = resp["id"].as_str().unwrap_or("").to_owned();
    Ok(MclogsUploadResp { id: log_id, url })
}

/// Analyse a log without creating a public paste. Caller must obtain consent:
/// the diagnostic log can contain credentials and personal data.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MclogsProblem {
    pub message: String,
    pub solutions: Vec<String>,
    pub lines: Vec<String>,
}

pub async fn analyse_with_mclogs(dirs: &AppDirs, kind: &str, id: &str) -> Result<Vec<MclogsProblem>, String> {
    if !matches!(kind, "instance" | "server") { return Err("Неизвестный тип цели".into()); }
    let (_, log) = collect_diagnostic_log_text(dirs, kind, id)?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(25)).build().map_err(|e| e.to_string())?;
    let mut resp = client.post("https://api.mclo.gs/1/analyse").form(&[("content", log.as_str())])
        .send().await.map_err(|e| format!("Не удалось связаться с mclo.gs: {e}"))?
        .error_for_status().map_err(|e| format!("mclo.gs вернул ошибку HTTP: {e}"))?;
    let mut data = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Ошибка ответа mclo.gs: {e}"))? {
        if data.len() + chunk.len() > 2_000_000 { return Err("Слишком большой ответ mclo.gs".into()); }
        data.extend_from_slice(&chunk);
    }
    let value: Value = serde_json::from_slice(&data).map_err(|_| "Некорректный ответ mclo.gs")?;
    if value["success"].as_bool() != Some(true) {
        return Err(format!("mclo.gs отклонил анализ: {}", value["error"].as_str().unwrap_or("неизвестная ошибка")));
    }
    let problems = value.pointer("/analysis/problems").and_then(Value::as_array).ok_or("mclo.gs не вернул анализ")?;
    Ok(problems.iter().take(50).map(|problem| {
        let text = |v: &Value| v.as_str().unwrap_or("").chars().take(1500).collect::<String>();
        MclogsProblem {
            message: text(&problem["message"]),
            solutions: problem["solutions"].as_array().into_iter().flatten().take(20).map(|v| text(&v["message"])).collect(),
            lines: problem.pointer("/entry/lines").and_then(Value::as_array).into_iter().flatten().take(150)
                .map(|v| text(&v["content"])).collect(),
        }
    }).collect())
}

#[cfg(test)]
mod mclogs_live_tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires live mclo.gs network access"]
    async fn synthetic_multiple_conflicts_preserve_sodium_identity_with_solution() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(dir.path()));
        std::fs::create_dir_all(&dirs.logs).unwrap();
        let log = concat!(
            "[11:37:10] [main/INFO]: Loading Minecraft 1.20.1 with Fabric Loader 0.14.23\n",
            "[11:37:10] [main/WARN]: Mod resolution failed\n",
            "[11:37:10] [main/ERROR]: Incompatible mods found!\n",
            "net.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\n",
            "More details:\n",
            " - Mod 'Nvidium' (nvidium) 0.2.6-beta requires version 0.5.7 or version 0.5.8 of mod 'Sodium' (sodium), but only the wrong version is present: 0.5.13+mc1.20.1!\n",
            " - Mod 'Night Config Fixes' (nightconfigfixes) 8.0.0 is incompatible with any version of mod 'Concurrent Chunk Management Engine (Base)' (c2me-base), yet a matching version is present: 0.2.0+alpha.11.18!\n"
        );
        std::fs::write(dirs.logs.join("inst-test.log"), log).unwrap();
        let result = analyse_with_mclogs(&dirs, "instance", "test").await.unwrap();
        let problem = result.iter().find(|p| p.solutions.iter().any(|s| s == "Install the mod 'Sodium' with version 0.5.7 or 0.5.8."))
            .expect("mclo.gs should recommend the required Sodium versions");
        assert!(problem.lines.iter().any(|line| line.contains("mod 'Sodium' (sodium)")), "solution entry must contain the ID needed for safe lookup: {:?}", problem.lines);
    }

    #[tokio::test]
    #[ignore = "requires live mclo.gs network access"]
    async fn synthetic_fabric_error_returns_version_advice() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(dir.path()));
        std::fs::create_dir_all(&dirs.logs).unwrap();
        let log = concat!(
            "[11:37:10] [main/INFO]: Loading Minecraft 1.20.1 with Fabric Loader 0.14.23\n",
            "[11:37:10] [main/WARN]: Mod resolution failed\n",
            "[11:37:10] [main/ERROR]: Incompatible mods found!\n",
            "net.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\n",
            "More details:\n",
            " - Mod 'Indium' (indium) 1.0.27+mc1.20.1 requires version 0.5.3 of mod 'Sodium' (sodium), but only the wrong version is present: 0.4.10+build.27!\n"
        );
        std::fs::write(dirs.logs.join("inst-test.log"), log).unwrap();
        let result = analyse_with_mclogs(&dirs, "instance", "test").await.unwrap();
        assert!(result.iter().flat_map(|p| &p.solutions).any(|s| s == "Install the mod 'Sodium' with version 0.5.3."));
        assert!(result.iter().flat_map(|p| &p.lines).any(|line| line.contains("'Sodium' (sodium)")));
    }
}
