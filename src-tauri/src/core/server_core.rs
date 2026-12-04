//! Inspect the artifact Java will actually launch. A server's display name,
//! old logs and leftover libraries/plugins are not evidence of its current core.
use super::dirs::{save_json_atomic, AppDirs};
use crate::models::ServerEntry;
use serde::Serialize;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use zip::ZipArchive;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreIdentity {
    pub name: &'static str,
    pub mc_version: Option<String>,
    pub loader_version: Option<String>,
}

impl CoreIdentity {
    fn matches(&self, core: &str, mc: &str, loader: Option<&str>) -> bool {
        let core = core.to_ascii_lowercase();
        // Older Paper and Purpur bootstraps may only identify their shared Paperclip family.
        let same_family =
            self.name == core || (self.name == "paperclip" && matches!(core.as_str(), "paper" | "purpur"));
        same_family
            && self.mc_version.as_deref().is_none_or(|v| v == mc)
            && self
                .loader_version
                .as_deref()
                .zip(loader)
                .is_none_or(|(actual, wanted)| actual == wanted)
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", content = "core", rename_all = "camelCase")]
pub enum CoreStatus {
    Missing,
    Invalid,
    Unknown,
    Detected(CoreIdentity),
    Mismatch(CoreIdentity),
}

impl CoreStatus {
    pub fn check_launch(&self, configured: &ServerEntry) -> Result<(), String> {
        match self {
            Self::Missing => Err("Не найден файл запуска сервера. Нажмите «Установить ядро».".into()),
            Self::Invalid => Err(
                "Файл запуска ядра повреждён или не является исполняемым серверным JAR. Переустановите ядро."
                    .into(),
            ),
            Self::Mismatch(actual) => Err(format!(
                "В настройках: {}. В файле запуска: {}. Для замены нажмите «Установить ядро».",
                core_label(
                    &configured.core,
                    Some(&configured.mc_version),
                    configured.loader_version.as_deref()
                ),
                core_label(
                    actual.name,
                    actual.mc_version.as_deref(),
                    actual.loader_version.as_deref()
                ),
            )),
            // Don't force a network install or reject working custom server JARs on a guess.
            Self::Unknown | Self::Detected(_) => Ok(()),
        }
    }
}

fn core_label(name: &str, mc: Option<&str>, loader: Option<&str>) -> String {
    let mut label = name.to_owned();
    if let Some(v) = mc {
        label.push_str(&format!(" {v}"));
    }
    if let Some(v) = loader {
        label.push_str(&format!(" (загрузчик {v})"));
    }
    label
}

const METADATA_LIMIT: u64 = 128 * 1024;

// Only inspect small metadata entries; never unpack or execute the JAR to identify it.
fn jar_text(jar: &mut ZipArchive<File>, key: &str) -> Option<String> {
    let entry = jar.by_name(key).ok()?;
    if entry.size() > METADATA_LIMIT {
        return None;
    }
    let mut text = String::new();
    entry.take(METADATA_LIMIT + 1).read_to_string(&mut text).ok()?;
    (text.len() <= METADATA_LIMIT as usize).then_some(text)
}

fn property(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .find_map(|(k, v)| (k.trim() == key && !v.trim().is_empty()).then(|| v.trim().to_owned()))
}

fn main_class(jar: &mut ZipArchive<File>) -> Result<String, String> {
    // A signed JAR can have megabytes of per-entry digests after the main section.
    // Read only the main headers, unfolding continued lines as required by the JAR format.
    let entry = jar
        .by_name("META-INF/MANIFEST.MF")
        .map_err(|_| "Нет манифеста JAR")?;
    let mut main: Option<String> = None;
    for line in BufReader::new(entry.take(METADATA_LIMIT)).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if let Some(tail) = line.strip_prefix(' ') {
            if let Some(value) = main.as_mut() {
                value.push_str(tail);
            }
        } else if main.is_some() || line.is_empty() {
            break;
        } else if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("Main-Class") {
                main = Some(value.trim().to_owned());
            }
        }
    }
    main.filter(|s| !s.is_empty())
        .ok_or_else(|| "Нет Main-Class в серверном JAR".into())
}

fn jar_identity(path: &Path) -> Result<Option<CoreIdentity>, String> {
    let mut jar = ZipArchive::new(File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("Некорректный JAR: {e}"))?;
    let main = main_class(&mut jar)?;
    let main = main.as_str();
    if main == "net.fabricmc.installer.ServerLauncher"
        || (main.starts_with("net.fabricmc.loader.") && main.ends_with(".FabricServerLauncher"))
    {
        let props = jar_text(&mut jar, "install.properties").unwrap_or_default();
        return Ok(Some(CoreIdentity {
            name: "fabric",
            mc_version: property(&props, "game-version"),
            loader_version: property(&props, "fabric-loader-version"),
        }));
    }
    let versions = jar_text(&mut jar, "META-INF/versions.list").unwrap_or_default();
    let mut fields = versions.lines().next().unwrap_or("").split('\t');
    let mut mc_version = fields.nth(1).filter(|s| !s.is_empty()).map(str::to_owned);
    let bundled_jar = fields
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let name = if main.starts_with("io.papermc.paperclip.")
        || main.starts_with("com.destroystokyo.paperclip.")
    {
        if bundled_jar.starts_with("purpur-") {
            "purpur"
        } else if bundled_jar.starts_with("paper-") {
            "paper"
        } else {
            "paperclip"
        }
    } else if matches!(
        main,
        "net.minecraft.bundler.Main" | "net.minecraft.server.Main" | "net.minecraft.server.MinecraftServer"
    ) {
        // Pre-bundler releases can carry the game version at the root of the JAR.
        if mc_version.is_none() {
            mc_version = jar_text(&mut jar, "version.json")
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|v| v["id"].as_str().map(str::to_owned));
        }
        "vanilla"
    } else if main == "net.fabricmc.installer.Main"
        || main.starts_with("net.minecraftforge.installer.")
        || main.starts_with("net.neoforged.installer.")
    {
        return Err("Указан установщик вместо серверного JAR".into());
    } else if main.starts_with("net.minecraftforge.") || main == "cpw.mods.fml.relauncher.ServerLaunchWrapper"
    {
        "forge"
    } else if main.starts_with("net.neoforged.") {
        "neoforge"
    } else {
        return Ok(None);
    };
    Ok(Some(CoreIdentity {
        name,
        mc_version,
        loader_version: None,
    }))
}

fn args_identity(path: &Path) -> Result<Option<CoreIdentity>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut text = String::new();
    file.take(METADATA_LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.trim().is_empty() {
        return Err("Пустой файл аргументов запуска".into());
    }
    if text.len() <= METADATA_LIMIT as usize {
        // Prefer explicit launch metadata over a possibly stale directory name.
        let words: Vec<_> = text
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(str::split_ascii_whitespace)
            .map(|s| s.trim_matches('"'))
            .collect();
        let value = |key| words.windows(2).find(|w| w[0] == key).map(|w| w[1].to_owned());
        for (name, flag) in [
            ("neoforge", "--fml.neoForgeVersion"),
            ("forge", "--fml.forgeVersion"),
        ] {
            if let Some(loader) = value(flag) {
                return Ok(Some(CoreIdentity {
                    name,
                    mc_version: value("--fml.mcVersion"),
                    loader_version: Some(loader),
                }));
            }
        }
    }
    // Other official argument files (e.g. Forge's shim) only expose the version in their Maven coordinates.
    Ok(args_coordinates(path))
}

fn args_coordinates(path: &Path) -> Option<CoreIdentity> {
    let version_dir = path.parent()?;
    let version = version_dir.file_name()?.to_str()?;
    let artifact = version_dir.parent()?;
    if artifact.ends_with("net/minecraftforge/forge") {
        let (mc, loader) = version.split_once('-')?;
        Some(CoreIdentity {
            name: "forge",
            mc_version: Some(mc.into()),
            loader_version: Some(loader.into()),
        })
    } else if artifact.ends_with("net/neoforged/neoforge") {
        Some(CoreIdentity {
            name: "neoforge",
            mc_version: crate::core::loaders::neoforge_mc_version(version),
            loader_version: Some(version.into()),
        })
    } else {
        None
    }
}

pub fn inspect(dir: &Path, server: &ServerEntry) -> CoreStatus {
    inspect_command(
        dir,
        &server.command,
        &server.core,
        &server.mc_version,
        server.loader_version.as_deref(),
    )
}

fn inspect_command(dir: &Path, command: &[String], core: &str, mc: &str, loader: Option<&str>) -> CoreStatus {
    if command.is_empty() {
        return CoreStatus::Invalid;
    }
    let id = if let Some(index) = command.iter().position(|word| word == "-jar") {
        let Some(jar) = command.get(index + 1).filter(|s| !s.is_empty()) else {
            return CoreStatus::Invalid;
        };
        let path = dir.join(jar);
        if !path.is_file() {
            return CoreStatus::Missing;
        }
        match jar_identity(&path) {
            Ok(id) => id,
            Err(_) => return CoreStatus::Invalid,
        }
    } else if let Some(arg) = command.iter().filter_map(|s| s.strip_prefix('@')).find(|s| {
        matches!(
            s.rsplit(['/', '\\']).next(),
            Some("win_args.txt" | "unix_args.txt")
        )
    }) {
        let path = dir.join(arg.replace('\\', "/"));
        if !path.is_file() {
            return CoreStatus::Missing;
        }
        match args_identity(&path) {
            Ok(id) => id,
            Err(_) => return CoreStatus::Invalid,
        }
    } else {
        None
    };
    match id {
        Some(id) if id.matches(core, mc, loader) => CoreStatus::Detected(id),
        Some(id) => CoreStatus::Mismatch(id),
        None => CoreStatus::Unknown,
    }
}

/// Keep the previous launch slot intact while downloading and validating. A
/// prepared JAR can only be published after its matching command has been saved.
pub(super) struct PreparedJar(tempfile::TempPath);

impl PreparedJar {
    pub fn verify(
        staged: tempfile::TempPath,
        core: &str,
        mc: &str,
        loader: Option<&str>,
    ) -> Result<Self, String> {
        let id = jar_identity(&staged)?.ok_or("Не удалось подтвердить тип скачанного серверного JAR")?;
        if !id.matches(core, mc, loader) {
            return Err(format!(
                "Запрошено ядро {}, скачано {}",
                core_label(core, Some(mc), loader),
                core_label(id.name, id.mc_version.as_deref(), id.loader_version.as_deref())
            ));
        }
        Ok(Self(staged))
    }

    fn publish(self, dir: &Path) -> Result<(), String> {
        self.0
            .persist(dir.join("server.jar"))
            .map_err(|e| format!("Не удалось заменить server.jar: {e}"))
    }
}

/// Installation output. A Forge installer already put its versioned files in
/// place; a single-JAR core still has a verified, private sibling of server.jar.
pub(super) struct PreparedServerCore {
    pub command: Vec<String>,
    pub loader_version: Option<String>,
    pub jar: Option<PreparedJar>,
}

impl PreparedServerCore {
    /// Called under the server's lifecycle reservation and the settings lock.
    /// Keep resource edits made during the download; change only install-owned fields.
    pub fn activate(
        self,
        dirs: &AppDirs,
        servers: &mut [ServerEntry],
        sid: u32,
        core: &str,
        mc: &str,
    ) -> Result<ServerEntry, String> {
        let i = servers
            .iter()
            .position(|s| s.id == sid)
            .ok_or("Сервер не найден")?;
        let previous = servers[i].clone();
        servers[i].core = core.to_ascii_lowercase();
        servers[i].mc_version = mc.to_owned();
        servers[i].loader_version = self.loader_version;
        servers[i].command = self.command;
        if let Err(e) = save_json_atomic(&dirs.servers_file, &servers) {
            servers[i] = previous;
            return Err(e);
        }
        if let Some(jar) = self.jar {
            if let Err(e) = jar.publish(&dirs.server_dir(sid)) {
                servers[i] = previous;
                save_json_atomic(&dirs.servers_file, &servers)
                    .map_err(|err| format!("{e}; не удалось восстановить настройки: {err}"))?;
                return Err(e);
            }
        }
        Ok(servers[i].clone())
    }
}

/// Select this installer's entry point, not the first args file in an old libraries tree.
pub fn forge_launch_args(dir: &Path, core: &str, mc: &str, loader: &str) -> Result<Vec<String>, String> {
    let name = if cfg!(windows) {
        "win_args.txt"
    } else {
        "unix_args.txt"
    };
    let coords = if core == "neoforge" {
        format!("net/neoforged/neoforge/{loader}")
    } else {
        format!("net/minecraftforge/forge/{mc}-{loader}")
    };
    let rel = format!("libraries/{coords}/{name}");
    let path = dir.join(&rel);
    if path.is_file() {
        if args_identity(&path)?.is_some_and(|id| id.matches(core, mc, Some(loader))) {
            return Ok(vec![format!("@{rel}")]);
        }
        return Err(format!(
            "Содержимое {rel} не соответствует {core} {mc} ({loader})"
        ));
    }
    // Older Forge installers produce a versioned executable JAR instead of an args file.
    if core == "forge" {
        for jar in [
            format!("forge-{mc}-{loader}.jar"),
            format!("forge-{mc}-{loader}-universal.jar"),
        ] {
            if jar_identity(&dir.join(&jar))
                .ok()
                .flatten()
                .is_some_and(|id| id.name == "forge")
            {
                return Ok(vec!["-jar".into(), jar]);
            }
        }
    }
    Err(format!(
        "Установщик не создал файл запуска для {core} {mc} ({loader}): ожидался {rel}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use tempfile::{tempdir, NamedTempFile};
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn jar(path: &Path, main: &str, metadata: &[(&str, &str)]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        let manifest = format!("Manifest-Version: 1.0\r\nMain-Class: {main}\r\n\r\n");
        for &(key, value) in [("META-INF/MANIFEST.MF", manifest.as_str())]
            .iter()
            .chain(metadata)
        {
            zip.start_file(key, SimpleFileOptions::default()).unwrap();
            zip.write_all(value.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }
    fn server_command() -> Vec<String> {
        vec!["java".into(), "-jar".into(), "server.jar".into(), "nogui".into()]
    }
    fn fabric(path: &Path) {
        jar(
            path,
            "net.fabricmc.installer.ServerLauncher",
            &[(
                "install.properties",
                "game-version=1.20.1\nfabric-loader-version=0.20.1\n",
            )],
        );
    }
    fn paper(path: &Path, brand: &str, version: &str) {
        let entry = format!("hash\t{version}\t{version}/{brand}-{version}.jar\n");
        jar(
            path,
            "io.papermc.paperclip.Main",
            &[("META-INF/versions.list", &entry)],
        );
    }

    fn server(core: &str) -> ServerEntry {
        serde_json::from_value(serde_json::json!({
            "id": 6, "core": core, "name": "SMP", "mcVersion": "1.20.1", "command": server_command(),
            "port": 25565, "ramGb": 4, "maxPlayers": 20, "seed": "42", "cpuLimit": 75,
            "status": "stopped", "cpu": 0, "ramUseGb": 0, "diskGb": 1, "uptimeSec": 0, "sw": {},
            "backups": {"mode": "manual", "count": 0, "keep": 10, "sizeMb": 0, "last": "—", "items": []},
        }))
        .unwrap()
    }

    fn prepared_paper(dir: &Path) -> PreparedServerCore {
        let staged = NamedTempFile::new_in(dir).unwrap().into_temp_path();
        paper(&staged, "paper", "1.20.1");
        PreparedServerCore {
            command: server_command(),
            loader_version: None,
            jar: Some(PreparedJar::verify(staged, "paper", "1.20.1", None).unwrap()),
        }
    }

    #[test]
    fn replaces_fabric_with_paper_even_when_settings_already_say_paper() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::resolve(Some(tmp.path()));
        let dir = dirs.server_dir(6);
        fs::create_dir_all(&dir).unwrap();
        let mut servers = vec![server("paper")];
        fabric(&dir.join("server.jar"));
        let actual = inspect(&dir, &servers[0]);
        assert!(actual.check_launch(&servers[0]).unwrap_err().contains("fabric"));
        assert!(matches!(actual, CoreStatus::Mismatch(id) if id.loader_version.as_deref() == Some("0.20.1")));
        for folder in ["world", "mods", "plugins", "config", "libraries"] {
            let sub = dir.join(folder);
            fs::create_dir(&sub).unwrap();
            fs::write(sub.join("keep"), folder).unwrap();
        }
        let ready = prepared_paper(&dir);
        assert!(matches!(inspect(&dir, &servers[0]), CoreStatus::Mismatch(_)));
        let updated = ready.activate(&dirs, &mut servers, 6, "paper", "1.20.1").unwrap();
        assert_eq!(updated.seed, "42");
        let saved: Vec<ServerEntry> = serde_json::from_slice(&fs::read(dirs.servers_file).unwrap()).unwrap();
        assert_eq!(saved[0].command, updated.command);
        assert!(matches!(inspect(&dir, &saved[0]), CoreStatus::Detected(id) if id.name == "paper"));
        for folder in ["world", "mods", "plugins", "config", "libraries"] {
            assert_eq!(fs::read_to_string(dir.join(folder).join("keep")).unwrap(), folder);
        }
    }

    #[test]
    fn inability_to_save_or_publish_keeps_previous_core_settings() {
        let tmp = tempdir().unwrap();
        let mut dirs = AppDirs::resolve(Some(tmp.path()));
        let dir = dirs.server_dir(6);
        fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("server.jar");
        fabric(&jar);
        let mut servers = vec![server("fabric")];
        let original = fs::read(&jar).unwrap();
        let settings = dirs.servers_file.clone();
        dirs.servers_file = dir.join("server.jar/not-a-directory.json");
        assert!(prepared_paper(&dir)
            .activate(&dirs, &mut servers, 6, "paper", "1.20.1")
            .is_err());
        assert_eq!(servers[0].core, "fabric");
        assert_eq!(fs::read(&jar).unwrap(), original);

        // An occupied launch slot fails after settings were saved. Persist the old settings again.
        dirs.servers_file = settings;
        fs::rename(&jar, dir.join("custom-fabric.jar")).unwrap();
        servers[0].command[2] = "custom-fabric.jar".into();
        fs::create_dir(&jar).unwrap();
        assert!(prepared_paper(&dir)
            .activate(&dirs, &mut servers, 6, "paper", "1.20.1")
            .is_err());
        let saved: Vec<ServerEntry> = serde_json::from_slice(&fs::read(dirs.servers_file).unwrap()).unwrap();
        assert_eq!(saved[0].command, servers[0].command);
        assert_eq!(saved[0].core, "fabric");
        assert!(matches!(inspect(&dir, &saved[0]), CoreStatus::Detected(id) if id.name == "fabric"));
    }

    #[test]
    fn bad_or_wrong_version_download_never_clobbers_the_working_jar() {
        let tmp = tempdir().unwrap();
        let dest = tmp.path().join("server.jar");
        fabric(&dest);
        let original = fs::read(&dest).unwrap();
        for variant in ["truncated", "wrong core", "wrong MC", "plugin"] {
            let staged = NamedTempFile::new_in(tmp.path()).unwrap().into_temp_path();
            match variant {
                "truncated" => fs::write(&staged, b"broken").unwrap(),
                "wrong core" => fabric(&staged),
                "wrong MC" => paper(&staged, "paper", "1.21.1"),
                _ => jar(&staged, "example.NotAServer", &[]),
            }
            assert!(PreparedJar::verify(staged, "paper", "1.20.1", None).is_err());
            assert_eq!(fs::read(&dest).unwrap(), original);
            assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn identifies_purpur_vanilla_and_ambiguous_or_custom_bootstraps() {
        let tmp = tempdir().unwrap();
        let dest = tmp.path().join("server.jar");
        let cmd = server_command();
        assert!(matches!(
            inspect_command(tmp.path(), &cmd, "fabric", "1.20.1", None),
            CoreStatus::Missing
        ));
        fs::write(&dest, b"not a JAR").unwrap();
        assert!(matches!(
            inspect_command(tmp.path(), &cmd, "fabric", "1.20.1", None),
            CoreStatus::Invalid
        ));
        paper(&dest, "purpur", "1.20.1");
        assert!(
            matches!(inspect_command(tmp.path(), &cmd, "paper", "1.20.1", None), CoreStatus::Mismatch(id) if id.name == "purpur")
        );
        jar(
            &dest,
            "net.minecraft.server.Main",
            &[("version.json", r#"{"id":"1.16.5"}"#)],
        );
        assert!(
            matches!(inspect_command(tmp.path(), &cmd, "vanilla", "1.20.1", None), CoreStatus::Mismatch(id) if id.mc_version.as_deref() == Some("1.16.5"))
        );
        jar(&dest, "net.minecraft.bundler.Main", &[]);
        assert!(
            matches!(inspect_command(tmp.path(), &cmd, "vanilla", "1.20.1", None), CoreStatus::Detected(id) if id.name == "vanilla")
        );
        jar(&dest, "io.papermc.paperclip.\r\n Paperclip", &[]);
        assert!(
            matches!(inspect_command(tmp.path(), &cmd, "purpur", "1.20.1", None), CoreStatus::Detected(id) if id.name == "paperclip")
        );
        jar(&dest, "example.CustomLauncher", &[]);
        assert!(matches!(
            inspect_command(tmp.path(), &cmd, "fabric", "1.20.1", None),
            CoreStatus::Unknown
        ));
    }

    #[test]
    fn forge_uses_the_selected_version_and_platform_not_an_old_jar_or_libraries_tree() {
        let tmp = tempdir().unwrap();
        let dir = tmp.path();
        fabric(&dir.join("server.jar"));
        let arg = if cfg!(windows) {
            "win_args.txt"
        } else {
            "unix_args.txt"
        };
        for sub in [
            "net/minecraftforge/forge/1.20.1-47.0.1",
            "net/neoforged/neoforge/21.1.1",
        ] {
            let path = dir.join("libraries").join(sub);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join(arg), "--launchTarget\nserver").unwrap();
        }
        let rel = format!("libraries/net/minecraftforge/forge/1.20.1-47.0.1/{arg}");
        fs::write(
            dir.join(&rel),
            "--fml.forgeVersion 47.0.2\n--fml.mcVersion 1.20.1",
        )
        .unwrap();
        let cmd = vec!["java".into(), "@user_jvm_args.txt".into(), format!("@{rel}")];
        assert!(
            matches!(inspect_command(dir, &cmd, "forge", "1.20.1", Some("47.0.1")), CoreStatus::Mismatch(id) if id.loader_version.as_deref() == Some("47.0.2"))
        );
        assert!(forge_launch_args(dir, "forge", "1.20.1", "47.0.1").is_err());
        fs::write(dir.join(rel), "--fml.forgeVersion 47.0.1\n--fml.mcVersion 1.20.1").unwrap();
        assert!(forge_launch_args(dir, "forge", "1.20.1", "47.0.2").is_err());
        for (kind, mc, loader) in [("forge", "1.20.1", "47.0.1"), ("neoforge", "1.21.1", "21.1.1")] {
            let args = forge_launch_args(dir, kind, mc, loader).unwrap();
            assert!(
                matches!(inspect_command(dir, &args, kind, mc, Some(loader)), CoreStatus::Detected(id) if id.name == kind)
            );
            assert!(matches!(
                inspect_command(dir, &args, "fabric", mc, None),
                CoreStatus::Mismatch(_)
            ));
            fs::remove_file(dir.join(args[0].trim_start_matches('@'))).unwrap();
            assert!(matches!(
                inspect_command(dir, &args, kind, mc, None),
                CoreStatus::Missing
            ));
        }
    }
}
