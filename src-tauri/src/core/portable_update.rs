//! Transactional replacement of only the three application-owned portable files.
use std::fs;
use std::path::Path;

fn ensure_safe_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() && !m.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(format!("Небезопасная папка: {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}
fn existing_regular(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && !m.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(format!("Небезопасный файл: {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

/// `payloads` contain the already signature-verified EXE, DLL and companion JAR.
/// Backups are preserved on disk if a rollback itself fails.
pub(crate) fn install_portable(
    root: &Path,
    exe_name: &str,
    payloads: [&[u8]; 3],
    transaction: &str,
) -> Result<(), String> {
    install_inner(root, exe_name, payloads, transaction, None)
}

fn install_inner(
    root: &Path,
    exe_name: &str,
    payloads: [&[u8]; 3],
    transaction: &str,
    fail_after: Option<usize>,
) -> Result<(), String> {
    if exe_name.is_empty()
        || Path::new(exe_name).file_name().and_then(|x| x.to_str()) != Some(exe_name)
        || !exe_name.to_ascii_lowercase().ends_with(".exe")
        || transaction.is_empty()
        || !transaction
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("Некорректный путь portable-обновления".into());
    }
    ensure_safe_directory(root)?;
    let resources = root.join("resources");
    ensure_safe_directory(&resources)?;
    let targets = [
        root.join(exe_name),
        root.join("WebView2Loader.dll"),
        resources.join("hostdeck-companion.jar"),
    ];
    // Validate every destination before writing anything, and never follow a link.
    let existed = targets
        .iter()
        .map(|p| existing_regular(p))
        .collect::<Result<Vec<_>, _>>()?;
    if !existed[0] {
        return Err("Исполняемый файл лаунчера не найден".into());
    }
    let tx = root.join(format!(".hostdeck-update-{transaction}"));
    fs::create_dir(&tx).map_err(|e| format!("Не удалось подготовить резервные копии: {e}"))?;
    let work = (|| -> Result<(), String> {
        for (i, bytes) in payloads.iter().enumerate() {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(tx.join(format!("new-{i}")))
                .map_err(|e| e.to_string())?;
            use std::io::Write;
            file.write_all(bytes)
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    if let Err(e) = work {
        let _ = fs::remove_dir_all(&tx);
        return Err(e);
    }
    let mut moved_old = [false; 3];
    let mut installed = [false; 3];
    let outcome = (|| -> Result<(), String> {
        for i in 0..targets.len() {
            if fail_after == Some(i) {
                return Err("Тестовый сбой замены".into());
            }
            if existing_regular(&targets[i])? != existed[i] {
                return Err("Файлы лаунчера изменились во время обновления".into());
            }
            if existed[i] {
                fs::rename(&targets[i], tx.join(format!("old-{i}"))).map_err(|e| e.to_string())?;
                moved_old[i] = true;
            }
            fs::rename(tx.join(format!("new-{i}")), &targets[i]).map_err(|e| e.to_string())?;
            installed[i] = true;
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        let mut rollback_ok = true;
        for i in (0..targets.len()).rev() {
            if installed[i] && fs::remove_file(&targets[i]).is_err() {
                rollback_ok = false;
            }
            if moved_old[i] && fs::rename(tx.join(format!("old-{i}")), &targets[i]).is_err() {
                rollback_ok = false;
            }
        }
        if rollback_ok {
            let _ = fs::remove_dir_all(&tx);
            return Err(format!("Обновление отменено, файлы восстановлены: {error}"));
        }
        return Err(format!(
            "Не удалось полностью откатить обновление: {error}. Резервные копии: {}",
            tx.display()
        ));
    }
    let _ = fs::remove_dir_all(&tx);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};
    fn root() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "hostdeck-update-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        fs::write(p.join("launcher.exe"), b"old-exe").unwrap();
        fs::write(p.join("WebView2Loader.dll"), b"old-dll").unwrap();
        fs::create_dir(p.join("resources")).unwrap();
        fs::write(p.join("resources/hostdeck-companion.jar"), b"old-jar").unwrap();
        fs::create_dir(p.join("HostDeckData")).unwrap();
        fs::write(p.join("HostDeckData/world"), b"world").unwrap();
        p
    }
    #[test]
    fn replacement_preserves_user_data() {
        let p = root();
        install_portable(
            &p,
            "launcher.exe",
            [b"new-exe", b"new-dll", b"new-jar"],
            "test",
        )
        .unwrap();
        assert_eq!(fs::read(p.join("launcher.exe")).unwrap(), b"new-exe");
        assert_eq!(
            fs::read(p.join("resources/hostdeck-companion.jar")).unwrap(),
            b"new-jar"
        );
        assert_eq!(fs::read(p.join("HostDeckData/world")).unwrap(), b"world");
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn mid_swap_failure_restores_original_files() {
        let p = root();
        assert!(install_inner(
            &p,
            "launcher.exe",
            [b"new-exe", b"new-dll", b"new-jar"],
            "test",
            Some(1)
        )
        .is_err());
        assert_eq!(fs::read(p.join("launcher.exe")).unwrap(), b"old-exe");
        assert_eq!(fs::read(p.join("WebView2Loader.dll")).unwrap(), b"old-dll");
        assert_eq!(fs::read(p.join("HostDeckData/world")).unwrap(), b"world");
        fs::remove_dir_all(p).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_resources() {
        use std::os::unix::fs::symlink;
        let p = root();
        fs::remove_dir_all(p.join("resources")).unwrap();
        symlink(p.join("HostDeckData"), p.join("resources")).unwrap();
        assert!(install_portable(&p, "launcher.exe", [b"x", b"y", b"z"], "test").is_err());
        assert_eq!(fs::read(p.join("HostDeckData/world")).unwrap(), b"world");
        fs::remove_dir_all(p).unwrap();
    }
}
