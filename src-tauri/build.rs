use std::fs;
use std::path::Path;

fn read_key_from_dotenv(path: &Path, target_key: &str) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == target_key {
                let val = v.trim();
                let unquoted = val
                    .strip_prefix('\'')
                    .and_then(|s| s.strip_suffix('\''))
                    .or_else(|| val.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
                    .unwrap_or(val)
                    .trim();
                if !unquoted.is_empty() {
                    return Some(unquoted.to_owned());
                }
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-env-changed=CURSEFORGE_API_KEY");
    println!("cargo:rerun-if-changed=.env");
    println!("cargo:rerun-if-changed=../.env");

    let env_key = std::env::var("CURSEFORGE_API_KEY")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    if env_key.is_none() {
        let from_file = read_key_from_dotenv(Path::new(".env"), "CURSEFORGE_API_KEY")
            .or_else(|| read_key_from_dotenv(Path::new("../.env"), "CURSEFORGE_API_KEY"));
        if let Some(k) = from_file {
            println!("cargo:rustc-env=CURSEFORGE_API_KEY={k}");
        }
    }

    tauri_build::build()
}
