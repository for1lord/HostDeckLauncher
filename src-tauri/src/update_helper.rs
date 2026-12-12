//! Runs from a private temporary copy after the launcher exits. The artifact is
//! checked for corruption again before replacing files or running an installer.
#[cfg(windows)]
mod windows {
    use std::ffi::OsStr;
    use std::fs;
    use std::io::Read;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr;
    use std::time::Duration;

    type Handle = *mut std::ffi::c_void;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    const INFINITE: u32 = 0xffff_ffff;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn WaitForSingleObject(handle: Handle, millis: u32) -> u32;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetExitCodeProcess(handle: Handle, code: *mut u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(window: Handle, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    #[repr(C)]
    struct ShellExecuteInfo {
        cb_size: u32,
        mask: u32,
        hwnd: Handle,
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
        instance: Handle,
        id_list: Handle,
        class: *const u16,
        key_class: Handle,
        hot_key: u32,
        icon: Handle,
        process: Handle,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteExW(info: *mut ShellExecuteInfo) -> i32;
    }
    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }
    fn message(error: &str) {
        let title = wide(OsStr::new("HostDeck: ошибка обновления"));
        let text = wide(OsStr::new(error));
        unsafe {
            MessageBoxW(ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10);
        }
    }
    fn extract_portable(data: &[u8]) -> Result<[Vec<u8>; 3], String> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))
            .map_err(|e| format!("Некорректный архив: {e}"))?;
        if zip.len() > 8 {
            return Err("В архиве лишние файлы".into());
        }
        let mut files: [Option<Vec<u8>>; 3] = [None, None, None];
        for i in 0..zip.len() {
            let mut item = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = item.name().replace('\\', "/");
            if item.is_dir() && name == "resources/" {
                continue;
            }
            if item.is_dir()
                || item
                    .unix_mode()
                    .is_some_and(|mode| mode & 0o170000 == 0o120000)
            {
                return Err("Небезопасный файл в архиве".into());
            }
            let index = match name.as_str() {
                "hostdeck-launcher.exe" => 0,
                "WebView2Loader.dll" => 1,
                "resources/hostdeck-companion.jar" => 2,
                _ => return Err(format!("Неожиданный файл в архиве: {name}")),
            };
            if files[index].is_some() || item.size() > 128 * 1024 * 1024 {
                return Err("Некорректный размер или повтор файла".into());
            }
            let mut bytes = Vec::new();
            item.by_ref()
                .take(128 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() > 128 * 1024 * 1024 {
                return Err("Файл в архиве слишком большой".into());
            }
            files[index] = Some(bytes);
        }
        let [exe, dll, jar] = files;
        let exe = exe.ok_or("В архиве нет лаунчера")?;
        let dll = dll.ok_or("В архиве нет WebView2Loader.dll")?;
        let jar = jar.ok_or("В архиве нет companion JAR")?;
        if !exe.starts_with(b"MZ") || !dll.starts_with(b"MZ") || !jar.starts_with(b"PK\x03\x04") {
            return Err("Файлы в архиве не похожи на приложение Windows и JAR".into());
        }
        Ok([exe, dll, jar])
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::{Cursor, Write};
        use zip::write::SimpleFileOptions;

        fn portable_fixture(with_dll: bool) -> Vec<u8> {
            let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let mut add = |name, bytes: &[u8]| {
                archive.start_file(name, SimpleFileOptions::default()).unwrap();
                archive.write_all(bytes).unwrap();
            };
            add("hostdeck-launcher.exe", b"MZfixture");
            if with_dll {
                add("WebView2Loader.dll", b"MZfixture");
            }
            add("resources/hostdeck-companion.jar", b"PK\x03\x04fixture");
            archive.finish().unwrap().into_inner()
        }

        #[test]
        fn portable_archive_contract() {
            assert!(extract_portable(&portable_fixture(true)).is_ok());
            assert!(extract_portable(&portable_fixture(false)).is_err());
            if let Some(path) = std::env::var_os("HOSTDECK_PORTABLE_ZIP") {
                let bytes = fs::read(&path).expect("read the ZIP generated by package-portable.ps1");
                extract_portable(&bytes).expect("the generated ZIP must pass the real updater parser");
            }
        }
    }
    fn run_installer(path: &Path, kind: &str) -> Result<(), String> {
        let (file, args) = if kind == "msi" {
            let root = std::env::var_os("SystemRoot").ok_or("Не найден SystemRoot")?;
            let exe = PathBuf::from(root).join("System32").join("msiexec.exe");
            (exe, format!("/i \"{}\" /qn /norestart", path.display()))
        } else {
            (path.to_path_buf(), "/S /UPDATE".to_owned())
        };
        let file_w = wide(file.as_os_str());
        let args_w = wide(OsStr::new(&args));
        let verb_w = wide(OsStr::new("open"));
        let mut info: ShellExecuteInfo = unsafe { std::mem::zeroed() };
        info.cb_size = std::mem::size_of::<ShellExecuteInfo>() as u32;
        info.mask = 0x40 | 0x100; // process handle and synchronous launch
        info.verb = verb_w.as_ptr();
        info.file = file_w.as_ptr();
        info.parameters = args_w.as_ptr();
        info.show = 1;
        if unsafe { ShellExecuteExW(&mut info) } == 0 || info.process.is_null() {
            return Err(format!(
                "Не удалось запустить установщик: {}",
                std::io::Error::last_os_error()
            ));
        }
        let wait = unsafe { WaitForSingleObject(info.process, INFINITE) };
        let mut code = 1;
        let status = unsafe { GetExitCodeProcess(info.process, &mut code) };
        unsafe {
            CloseHandle(info.process);
        }
        if wait != WAIT_OBJECT_0 || status == 0 || code != 0 {
            return Err(format!(
                "Установщик завершился с кодом {code}. Старый лаунчер не удалялся вручную."
            ));
        }
        Ok(())
    }
    fn run(args: &[std::ffi::OsString]) -> Result<(), String> {
        if args.len() != 8 {
            return Err("Некорректные параметры обновления".into());
        }
        let pid = args[2]
            .to_string_lossy()
            .parse::<u32>()
            .map_err(|_| "Некорректный ID лаунчера")?;
        let original = PathBuf::from(&args[3]);
        let kind = args[4].to_str().ok_or("Некорректный формат")?;
        let version = args[5].to_str().ok_or("Некорректная версия")?;
        let filename = args[6].to_str().ok_or("Некорректное имя файла")?;
        let checksum = args[7].to_str().ok_or("Некорректная контрольная сумма")?;
        if !original.is_absolute()
            || crate::core::launcher_release::artifact_name(version, kind)? != filename
            || !crate::core::launcher_release::is_newer(version, env!("CARGO_PKG_VERSION"))?
        {
            return Err("Некорректные параметры обновления".into());
        }
        let stage = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .parent()
            .ok_or("Нет папки обновления")?
            .to_path_buf();
        let artifact_path = stage.join("artifact");
        let metadata = fs::symlink_metadata(&artifact_path).map_err(|e| e.to_string())?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() > 256 * 1024 * 1024
        {
            return Err("Некорректный файл обновления".into());
        }
        let data = fs::read(&artifact_path).map_err(|e| e.to_string())?;
        if data.len() > 256 * 1024 * 1024 {
            return Err("Файл обновления слишком большой".into());
        }
        crate::core::update_checksum::verify_sha256(&data, checksum)?;
        // Fully validate the archive before asking the parent to exit.
        let portable = if kind == "portable" {
            Some(extract_portable(&data)?)
        } else {
            None
        };
        let parent = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
        if parent.is_null() {
            return Err("Не удалось дождаться закрытия лаунчера".into());
        }
        let ready = stage.join("ready");
        if let Err(e) = fs::write(&ready, b"ready") {
            unsafe {
                CloseHandle(parent);
            }
            return Err(e.to_string());
        }
        let wait = unsafe { WaitForSingleObject(parent, 600_000) };
        unsafe {
            CloseHandle(parent);
        }
        if wait != WAIT_OBJECT_0 {
            return Err("Лаунчер не закрылся; обновление отменено".into());
        }
        std::thread::sleep(Duration::from_millis(250));
        if let Some([exe, dll, jar]) = portable {
            let root = original.parent().ok_or("Нет папки лаунчера")?;
            let exe_name = original
                .file_name()
                .and_then(|x| x.to_str())
                .ok_or("Некорректное имя лаунчера")?;
            crate::core::portable_update::install_portable(
                root,
                exe_name,
                [&exe, &dll, &jar],
                &uuid::Uuid::new_v4().to_string(),
            )?;
        } else {
            let installer = stage.join(filename);
            fs::write(&installer, &data).map_err(|e| e.to_string())?;
            run_installer(&installer, kind)?;
        }
        std::process::Command::new(&original)
            .spawn()
            .map_err(|e| format!("Обновление установлено, но не удалось запустить лаунчер: {e}"))?;
        // Windows cannot remove the running helper executable; remove the large
        // payload and installer and leave only the temporary helper for OS cleanup.
        let _ = fs::remove_file(artifact_path);
        let _ = fs::remove_file(stage.join(filename));
        let _ = fs::remove_file(stage.join("ready"));
        Ok(())
    }
    pub(super) fn maybe_run() -> bool {
        let args: Vec<_> = std::env::args_os().collect();
        if args.get(1).and_then(|a| a.to_str()) != Some("--hostdeck-apply-update") {
            return false;
        }
        if let Err(e) = run(&args) {
            message(&format!(
                "{e}\n\nОбновление не завершено. Проверьте состояние лаунчера и папку обновления."
            ));
            // If the old launcher has already exited and its executable still
            // exists, reopen it after a failed update rather than leaving the
            // user without a window. Do not start a second copy on a timeout.
            let ready = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|p| p.join("ready")))
                .is_some_and(|p| p.is_file());
            let parent_gone = args
                .get(2)
                .and_then(|p| p.to_str())
                .and_then(|p| p.parse::<u32>().ok())
                .is_some_and(|pid| {
                    let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
                    if handle.is_null() {
                        true
                    } else {
                        let exited = unsafe { WaitForSingleObject(handle, 0) } == WAIT_OBJECT_0;
                        unsafe {
                            CloseHandle(handle);
                        }
                        exited
                    }
                });
            if ready && parent_gone {
                if let Some(original) = args.get(3).map(PathBuf::from).filter(|p| p.is_file()) {
                    let _ = std::process::Command::new(original).spawn();
                }
            }
        }
        true
    }
}

pub(crate) fn maybe_run() -> bool {
    #[cfg(windows)]
    {
        return windows::maybe_run();
    }
    #[cfg(not(windows))]
    {
        false
    }
}
