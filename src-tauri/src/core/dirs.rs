use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppDirs {
    pub root: PathBuf,
    pub instances: PathBuf,
    pub servers: PathBuf,
    pub assets: PathBuf,
    pub libraries: PathBuf,
    pub versions: PathBuf,
    pub java: PathBuf,
    pub backups: PathBuf,
    pub logs: PathBuf,
    pub cache: PathBuf,
    pub accounts_file: PathBuf,
    pub instances_file: PathBuf,
    pub servers_file: PathBuf,
    pub settings_file: PathBuf,
}

impl AppDirs {
    pub fn resolve(custom_root: Option<&Path>) -> Self {
        let root = if let Some(p) = custom_root {
            p.to_path_buf()
        } else if let Ok(env_dir) = std::env::var("HOSTDECK_LAUNCHER_DATA") {
            PathBuf::from(env_dir)
        } else {
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()));
            if let Some(d) = exe_dir {
                let portable = d.join("HostDeckData");
                if fs::create_dir_all(&portable).is_ok() {
                    portable
                } else {
                    fallback_home_dir()
                }
            } else {
                fallback_home_dir()
            }
        };

        let dirs = Self {
            instances: root.join("instances"),
            servers: root.join("servers"),
            assets: root.join("assets"),
            libraries: root.join("libraries"),
            versions: root.join("versions"),
            java: root.join("java"),
            backups: root.join("backups"),
            logs: root.join("logs"),
            cache: root.join("cache"),
            accounts_file: root.join("accounts.json"),
            instances_file: root.join("instances.json"),
            servers_file: root.join("servers.json"),
            settings_file: root.join("settings.json"),
            root,
        };
        let _ = dirs.ensure_all();
        dirs
    }

    pub fn ensure_all(&self) -> std::io::Result<()> {
        for p in [
            &self.root,
            &self.instances,
            &self.servers,
            &self.assets,
            &self.libraries,
            &self.versions,
            &self.java,
            &self.backups,
            &self.logs,
            &self.cache,
        ] {
            fs::create_dir_all(p)?;
        }
        Ok(())
    }

    pub fn instance_dir(&self, id: &str) -> PathBuf {
        self.instances.join(sanitize_id(id))
    }

    pub fn instance_mc_dir(&self, id: &str) -> PathBuf {
        self.instance_dir(id).join(".minecraft")
    }

    pub fn server_dir(&self, sid: u32) -> PathBuf {
        self.servers.join(sid.to_string())
    }

    pub fn world_history_dir(&self, sid: u32) -> PathBuf {
        self.server_backup_dir(sid).join("worlds-before-transfer")
    }

    pub fn server_backup_dir(&self, sid: u32) -> PathBuf {
        self.backups.join(format!("srv-{sid}"))
    }
}

fn fallback_home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("HostDeckLauncher");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".hostdeck-launcher");
    }
    PathBuf::from("HostDeckData")
}

pub fn sanitize_id(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = clean.trim_matches('-');
    if trimmed.is_empty() {
        "default".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub fn load_json_or<T: DeserializeOwned>(path: &Path, default: T) -> T {
    match fs::read_to_string(path) {
        Ok(txt) => serde_json::from_str(&txt).unwrap_or(default),
        Err(_) => default,
    }
}

pub fn save_json_atomic<T: Serialize>(path: &Path, data: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(data).map_err(|e| format!("serialize failed: {e}"))?;
    fs::write(&tmp, &body).map_err(|e| format!("write failed: {e}"))?;
    let mut last_err = None;
    for _ in 0..3 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
    }
    if fs::write(path, &body).is_ok() {
        let _ = fs::remove_file(&tmp);
        return Ok(());
    }
    Err(format!("rename failed: {}", last_err.map(|e| e.to_string()).unwrap_or_default()))
}
