use super::*;
use crate::core::{
    catalog_progress::CatalogProgress,
    dirs::AppDirs,
    importers::{clone_instance, import_archive_as_instance},
    pack_archive::PackFormat,
};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{Cursor, Write},
};
use zip::{write::SimpleFileOptions, ZipWriter};

fn jar(id: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("fabric.mod.json", SimpleFileOptions::default())
        .unwrap();
    write!(
        zip,
        "{}",
        json!({"id":id,"version":"1.0","environment":"client"})
    )
    .unwrap();
    zip.finish().unwrap().into_inner()
}
fn hash(data: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    format!("{:x}", Sha1::digest(data))
}
fn ca(mc_dir: &Path, list: Value, support: &str, enabled: bool) {
    let dir = mc_dir.join("config/crash_assistant");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("config.toml"),
        format!("[general]\nhelp_link = \"{support}\"\n[modpack_modlist]\nenabled = {enabled}\n"),
    )
    .unwrap();
    fs::write(dir.join("modlist.json"), format!("\u{feff}{list}")).unwrap();
}
const PACK_SUPPORT: &str = "https://example.org/pack-support"; // never contacted

#[tokio::test]
async fn repairs_a_whole_existing_client_pack_offline_without_reimport_or_touching_its_server() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("instances/client");
    let mc_dir = profile.join(".minecraft");
    let cached = root.path().join("instances/other/.minecraft/mods");
    let server = root.path().join("servers/3/mods");
    fs::create_dir_all(&cached).unwrap();
    fs::create_dir_all(&server).unwrap();
    let mut list = json!({});
    for i in 0..7 {
        let name = format!("library-{i}.jar");
        let id = format!("lib_{i}");
        let data = jar(&id);
        fs::write(cached.join(&name), &data).unwrap();
        list[&name] = json!({"modrinthHash":hash(&data).to_uppercase(),"modId":id, "jarJarMods":[{"jarName":"nested.jar"}]});
    }
    ca(&mc_dir, list, PACK_SUPPORT, true);
    let mut lines = Vec::new();
    fn send<T: Send>(v: T) -> T {
        v
    }
    let r = send(before_launch(
        &profile,
        "1.20.1",
        "fabric",
        "",
        |_| {},
        |l| lines.push(l.to_owned()),
    ))
    .await
    .unwrap();
    assert_eq!(r.restored, 7);
    assert!(r.incomplete.is_none());
    assert_eq!(lines.len(), 7);
    for ent in fs::read_dir(cached).unwrap().flatten() {
        assert_eq!(
            fs::read(mc_dir.join("mods").join(ent.file_name())).unwrap(),
            fs::read(ent.path()).unwrap()
        );
    }
    assert!(!mc_dir.join("mods/nested.jar").exists());
    assert_eq!(server.read_dir().unwrap().count(), 0);
    assert_eq!(
        before_launch(
            &profile,
            "1.20.1",
            "fabric",
            "",
            |_| panic!("no work"),
            |_| panic!("no log")
        )
        .await
        .unwrap()
        .restored,
        0
    );
}

#[tokio::test]
async fn import_remembers_failed_downloads_bundled_mods_and_client_environment_in_clones() {
    let root = tempfile::tempdir().unwrap();
    let dirs = AppDirs::resolve(Some(root.path()));
    let archive = root.path().join("pack.mrpack");
    let mut zip = ZipWriter::new(File::create(&archive).unwrap());
    let data = jar("bound");
    let original_hash = hash(&data);
    let row = |path: &str, env: &str| json!({"path":path, "downloads":[], "hashes":{"sha1":original_hash}, "env":{"client":env}});
    let index = json!({"name":"Pack", "dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16"}, "files":[
        row("mods/missing.jar", "required"), row("mods/server.jar", "unsupported"), row("mods/optional.jar", "optional"),
        row("mods/../escape.jar", "required"), row("config/not-a-mod.jar", "required")]});
    for (name, body) in [
        ("modrinth.index.json", index.to_string().into_bytes()),
        ("client-overrides/mods/bound.jar", data),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&body).unwrap();
    }
    zip.finish().unwrap();
    let r = import_archive_as_instance(
        None,
        &dirs,
        &archive,
        PackFormat::Modrinth,
        None,
        4096,
        80,
        None,
        &CatalogProgress::default(),
    )
    .await
    .unwrap();
    assert!(r.skipped_warnings.iter().any(|w| w.contains("missing.jar")));
    let clone = clone_instance(&dirs, &r.instance, None, false).unwrap();
    for inst in [r.instance, clone] {
        let profile = dirs.instance_dir(&inst.id);
        ca(
            &profile.join(".minecraft"),
            json!({"optional.jar":{},"server.jar":{},"missing.jar":{"modrinthHash":"b".repeat(40),"curseForgeHash":123}, "../elsewhere.jar":{},"extra.jar":{}}),
            PACK_SUPPORT,
            true,
        );
        let pins = baseline::expected(&profile, "1.20.1", "fabric", |_| {}).unwrap();
        assert_eq!(
            pins.keys().cloned().collect::<Vec<_>>(),
            ["bound.jar", "extra.jar", "missing.jar"]
        );
        assert_eq!(pins["bound.jar"].mod_id.as_deref(), Some("bound"));
        assert_eq!(
            pins["missing.jar"].sha1.as_deref(),
            Some(original_hash.as_str())
        );
        assert_eq!(pins["missing.jar"].fingerprint, None); // no mixing conflicting evidence
        assert!(baseline::expected(&profile, "1.21", "fabric", |_| {})
            .unwrap()
            .is_empty());
        assert!(baseline::expected(&profile, "1.20.1", "forge", |_| {})
            .unwrap()
            .is_empty());
    }
}

#[tokio::test]
async fn never_applies_personal_history_or_a_disabled_modlist() {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    for (link, enabled) in [
        ("CHANGE_ME", true),
        ("https://discord.gg/moddedmc", true),
        (PACK_SUPPORT, false),
    ] {
        ca(&mc, json!(["missing.jar"]), link, enabled);
        let r = before_launch(
            dir.path(),
            "1.20.1",
            "fabric",
            "",
            |_| panic!("no work"),
            |_| {},
        )
        .await
        .unwrap();
        assert!(r.incomplete.is_none());
        assert!(!mc.join("mods").exists());
    }
}

#[tokio::test]
async fn unresolved_files_are_reported_together_and_customized_disabled_updated_mods_are_left_alone(
) {
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    let mods = mc.join("mods");
    fs::create_dir_all(&mods).unwrap();
    fs::write(mods.join("same.jar"), b"edited by user").unwrap();
    fs::write(mods.join("off.jar.disabled"), b"off").unwrap();
    fs::write(mods.join("new-version.jar.disabled"), jar("changed_id")).unwrap();
    ca(
        &mc,
        json!({"same.jar":{},"off.jar":{},"older.jar":{"modId":"changed_id"},"missing1.jar":{},"missing2.jar":{}}),
        PACK_SUPPORT,
        true,
    );
    let mut lines = Vec::new();
    let r = before_launch(
        dir.path(),
        "1.20.1",
        "fabric",
        "",
        |_| {},
        |s| lines.push(s.to_owned()),
    )
    .await
    .unwrap();
    assert_eq!(r.restored, 0);
    assert!(r.incomplete.unwrap().contains("Логи и краши"));
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("missing1.jar"));
    assert!(lines[1].contains("missing2.jar"));
    assert_eq!(fs::read(mods.join("same.jar")).unwrap(), b"edited by user");
    assert!(!mods.join("off.jar").exists());
    assert!(!mods.join("older.jar").exists());
}

#[tokio::test]
async fn verified_mirrors_fall_through_and_only_publish_complete_bytes() {
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };
    async fn reply(bytes: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut conn, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut conn).lines();
            while lines
                .next_line()
                .await
                .unwrap()
                .is_some_and(|s| !s.is_empty())
            {}
            conn.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", bytes.len()).as_bytes(),
            )
            .await
            .unwrap();
            conn.write_all(&bytes).await.unwrap();
        });
        format!("http://{addr}/file")
    }
    let dir = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    fs::create_dir(&mc).unwrap();
    let data = jar("lib");
    let hash = hash(&data);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let wrong = jar("wrong");
    let a = Attempt {
        hash: hash.clone(),
        urls: vec![reply(wrong.clone()).await],
    };
    assert!(stage(dir.path(), "mod.jar", &a, &[], &client)
        .await
        .is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    let a = Attempt {
        hash,
        urls: vec![reply(wrong).await, reply(data.clone()).await],
    };
    let tmp = stage(dir.path(), "mod.jar", &a, &[], &client)
        .await
        .unwrap();
    assert!(!mc.join("mods/mod.jar").exists());
    assert!(publish(
        dir.path(),
        "mod.jar",
        &Pin::default(),
        "fabric",
        &mut Inventory::default(),
        tmp
    )
    .unwrap());
    assert_eq!(fs::read(mc.join("mods/mod.jar")).unwrap(), data);
}

#[test]
fn final_check_protects_a_disable_update_or_existing_destination_during_transfer() {
    let dir = tempfile::tempdir().unwrap();
    let mods = dir.path().join(".minecraft/mods");
    fs::create_dir_all(&mods).unwrap();
    let publish_one = || {
        let mut tmp = NamedTempFile::new_in(dir.path()).unwrap();
        tmp.write_all(&jar("original")).unwrap();
        publish(
            dir.path(),
            "pinned.jar",
            &Pin::default(),
            "fabric",
            &mut Inventory::default(),
            tmp.into_temp_path(),
        )
        .unwrap()
    };
    for name in [
        "renamed-and-updated.jar",
        "different.jar.disabled",
        "pinned.jar.disabled",
        "pinned.jar",
    ] {
        let bytes = jar("original");
        fs::write(mods.join(name), &bytes).unwrap();
        assert!(!publish_one());
        assert_eq!(fs::read(mods.join(name)).unwrap(), bytes);
        assert_eq!(mods.read_dir().unwrap().count(), 1);
        fs::remove_file(mods.join(name)).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn publication_refuses_redirected_mods_directory() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let mc = dir.path().join(".minecraft");
    fs::create_dir(&mc).unwrap();
    std::os::unix::fs::symlink(other.path(), mc.join("mods")).unwrap();
    let candidate = NamedTempFile::new_in(dir.path()).unwrap().into_temp_path();
    assert!(publish(
        dir.path(),
        "mod.jar",
        &Pin::default(),
        "fabric",
        &mut Inventory::default(),
        candidate
    )
    .is_err());
    assert_eq!(other.path().read_dir().unwrap().count(), 0);
}

#[test]
fn old_settings_enable_repair_but_not_updates() {
    use crate::models::LauncherSettings;
    let mut old = serde_json::to_value(LauncherSettings::default()).unwrap();
    old.as_object_mut().unwrap().remove("repairClientPackMods");
    let s: LauncherSettings = serde_json::from_value(old).unwrap();
    assert!(s.repair_client_pack_mods);
    assert!(!s.auto_update_mods);
}

#[tokio::test]
async fn a_private_bundled_jar_can_be_repaired_while_a_name_only_entry_waits_for_manual_download() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("client");
    let mc = profile.join(".minecraft");
    let mods = mc.join("mods");
    fs::create_dir_all(&mods).unwrap();
    let data = jar("pack_private");
    fs::write(mods.join("private.jar"), &data).unwrap();
    PackBaseline::from_bundled(&mc, "1.20.1", "fabric")
        .unwrap()
        .save(&profile)
        .unwrap();
    ca(
        &mc,
        json!(["restricted.jar", "hostdeck-companion.jar"]),
        PACK_SUPPORT,
        true,
    );
    fs::remove_file(mods.join("private.jar")).unwrap();
    let mut lines = Vec::new();
    let r = before_launch(
        &profile,
        "1.20.1",
        "fabric",
        "",
        |_| {},
        |s| lines.push(s.to_owned()),
    )
    .await
    .unwrap();
    assert_eq!(r.restored, 1);
    assert!(r.incomplete.unwrap().contains("restricted.jar"));
    assert_eq!(lines.len(), 2);
    assert_eq!(fs::read(mods.join("private.jar")).unwrap(), data);
    assert!(!mods.join("hostdeck-companion.jar").exists());
    fs::write(mods.join("restricted.jar"), jar("restricted")).unwrap();
    assert!(before_launch(
        &profile,
        "1.20.1",
        "fabric",
        "",
        |_| panic!("healthy"),
        |_| {}
    )
    .await
    .unwrap()
    .incomplete
    .is_none());
}

#[tokio::test]
async fn recognizes_a_renamed_exact_copy_before_provider_lookup_without_an_id() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("client");
    let mc = profile.join(".minecraft");
    fs::create_dir_all(mc.join("mods")).unwrap();
    let data = jar("renamed");
    fs::write(mc.join("mods/custom.jar.disabled"), &data).unwrap();
    ca(
        &mc,
        json!({"original.jar":{"modrinthHash":hash(&data)}}),
        PACK_SUPPORT,
        true,
    );
    let r = before_launch(
        &profile,
        "1.20.1",
        "fabric",
        "",
        |_| {},
        |_| panic!("nothing to change"),
    )
    .await
    .unwrap();
    assert_eq!(r.restored, 0);
    assert!(r.incomplete.is_none());
    assert!(!mc.join("mods/original.jar").exists());
}

#[test]
fn recognizes_client_only_quilt_forge_neoforge_and_legacy_replacements_by_declared_ids() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new-version.jar.disabled");
    for (loader, file, content, expected) in [
        (
            "quilt",
            "quilt.mod.json",
            r#"{"quilt_loader":{"id":"pack_lib","provides":[{"id":"pack_api"}]},"minecraft":{"environment":"client"}}"#,
            vec!["pack_lib", "pack_api"],
        ),
        (
            "forge",
            "META-INF/mods.toml",
            "clientSideOnly=true\n[[mods]]\nmodId='pack_lib'\n[[mods]]\nmodId='pack_api'",
            vec!["pack_lib", "pack_api"],
        ),
        (
            "neoforge",
            "META-INF/neoforge.mods.toml",
            "[[mods]]\nmodId='pack_lib'",
            vec!["pack_lib"],
        ),
        (
            "forge",
            "mcmod.info",
            r#"[{"modid":"oldmod"}]"#,
            vec!["oldmod"],
        ),
    ] {
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        zip.start_file(file, SimpleFileOptions::default()).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
        zip.finish().unwrap();
        assert_eq!(client_jar_ids(&path, loader).unwrap(), expected);
    }
}
