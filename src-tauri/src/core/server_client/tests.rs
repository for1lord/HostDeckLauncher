use super::*;
use crate::core::{catalog::load_content_meta, client_repair::before_launch, fs_ops::sha1_file};
use serde_json::json;
use std::{io::Write, path::PathBuf};
use zip::{write::SimpleFileOptions, ZipWriter};

fn server(core: &str, loader: Option<&str>) -> ServerEntry {
    serde_json::from_value(json!({
        "id": 2, "name": "Server Pack", "core": core, "mcVersion": "1.20.1", "loaderVersion": loader,
        "linkedInstanceId": "old-client", "command": ["java", "-jar", "server.jar", "nogui"],
        "port": 25569, "ramGb": 8, "maxPlayers": 20, "seed": "secret", "cpuLimit": 85,
        "status": "running", "cpu": 0, "ramUseGb": 0, "diskGb": 1, "uptimeSec": 0, "sw": {},
        "backups": {"mode": "manual", "count": 0, "keep": 10, "sizeMb": 0, "last": "—", "items": []},
    })).unwrap()
}
fn jar(path: &Path, entries: &[(&str, &str)]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut z = ZipWriter::new(File::create(path).unwrap());
    for &(key, body) in entries {
        z.start_file(key, SimpleFileOptions::default()).unwrap();
        z.write_all(body.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}
fn fabric_core(root: &Path) {
    jar(
        &root.join("server.jar"),
        &[
            (
                "META-INF/MANIFEST.MF",
                "Main-Class: net.fabricmc.installer.ServerLauncher\n",
            ),
            (
                "install.properties",
                "game-version=1.20.1\nfabric-loader-version=0.19.5\n",
            ),
        ],
    );
}
fn contents(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    WalkDir::new(root)
        .into_iter()
        .map(Result::unwrap)
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            (
                e.path().strip_prefix(root).unwrap().to_owned(),
                fs::read(e.path()).unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn copies_the_selected_servers_actual_bytes_and_loader_not_its_linked_client_or_a_release() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = AppDirs::resolve(Some(tmp.path()));
    let srv = server("fabric", None); // Version is in the installed launch artifact.
    let root = dirs.server_dir(srv.id);
    fabric_core(&root);
    let shared = "mods/shared.jar";
    jar(
        &root.join(shared),
        &[(
            "fabric.mod.json",
            r#"{"id":"shared","version":"server-2.3"}"#,
        )],
    );
    // No filename heuristics for libraries. Only explicit side information excludes a JAR.
    jar(
        &root.join("mods/server-lib.jar"),
        &[("fabric.mod.json", r#"{"id":"library","environment":"*"}"#)],
    );
    jar(
        &root.join("mods/dedicated.jar"),
        &[(
            "fabric.mod.json",
            r#"{"id":"dedicated","environment":"server"}"#,
        )],
    );
    let keep = [
        "config/fabric_loader_dependencies.json",
        "resourcepacks/textures.zip",
        "kubejs/startup_scripts/registry.js",
        "kubejs/assets/pack/lang/ru_ru.json",
    ];
    let omit = [
        "world/level.dat",
        "resources/level.dat", // a custom level-name, not a resource pack
        "resources/playerdata/private.dat",
        "config/chat-integration.toml",
        "config/crash_assistant/modlist.json",
        "server.properties",
        "whitelist.json",
        "ops.json",
        "plugins/shared.jar",
        "libraries/common.jar",
        "mods/old.jar.disabled",
        "mods/.part.jar",
        "mods/readme.txt",
        "kubejs/server_scripts/private.js",
    ];
    for rel in keep
        .iter()
        .chain(&omit)
        .chain(&["mods/manual.jar", "mods/unsupported.jar"])
    {
        fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
        fs::write(root.join(rel), rel.as_bytes()).unwrap();
    }
    fs::write(root.join(".hostdeck-mods.json"), serde_json::to_vec(&json!({
        "shared.jar": {"version_id":"exact-id", "project_id":"project"}, "manual.jar": {"side_override":"server"}, "unsupported.jar": {"client_side":"unsupported"}, "old.jar": {"version_id":"disabled"}
    })).unwrap()).unwrap();
    let server_before = contents(&root);
    let old: Instance = serde_json::from_value(json!({"id":"old-client","name":"Client Pack", "mcVersion":"1.21.1", "loader":"neoforge", "ramMb":4096,"jvmArgs":"","width":1280,"height":720,"cpuLimit":60,"companionServerId":2,"companionModEnabled":true,"status":"stopped","playTimeSec":0})).unwrap();
    let old_mc = dirs.instance_mc_dir(&old.id);
    jar(
        &old_mc.join(shared),
        &[(
            "fabric.mod.json",
            r#"{"id":"shared","version":"client-6.0"}"#,
        )],
    );
    let client_before = contents(&old_mc);
    let instances = Mutex::new(vec![old]);
    let manager = ServerManager::default();
    manager.servers.lock().unwrap().extend([
        ServerEntry {
            id: 1,
            ..server("paper", None)
        },
        srv.clone(),
    ]);
    let _unrelated_operation = manager.begin_operation(1).unwrap();
    {
        let _installing_core = manager.begin_operation(2).unwrap();
        assert!(create(&dirs, &manager, 2, 6144, 90, &instances)
            .unwrap_err()
            .contains("занят"));
    }
    assert!(create(&dirs, &manager, 3, 6144, 90, &instances)
        .unwrap_err()
        .contains("не найден"));
    let report = create(&dirs, &manager, 2, 6144, 90, &instances).unwrap();
    assert_eq!((report.copied_mods, report.skipped_server_mods), (2, 3));
    let inst = report.instance;
    assert_eq!(inst.loader, LoaderKind::Fabric);
    assert_eq!(inst.mc_version, "1.20.1");
    assert_eq!(inst.loader_version.as_deref(), Some("0.19.5"));
    assert_eq!(inst.ram_mb, 6144);
    assert_eq!(inst.source_server_id, Some(2));
    assert_eq!(inst.companion_server_id, None); // No reverse write target.
    let mc = dirs.instance_mc_dir(&inst.id);
    assert_eq!(
        fs::read(mc.join(shared)).unwrap(),
        server_before[Path::new(shared)]
    );
    for rel in keep {
        assert_eq!(
            fs::read(mc.join(rel)).unwrap(),
            fs::read(root.join(rel)).unwrap()
        );
    }
    for rel in omit {
        assert!(!mc.join(rel).exists(), "copied {rel}");
    }
    assert_eq!(fs::read_dir(mc.join("mods")).unwrap().count(), 2);
    let meta = load_content_meta(&mc);
    assert_eq!(meta.len(), 1);
    assert_eq!(meta["shared.jar"].version_id.as_deref(), Some("exact-id"));
    assert_eq!(
        fs::read(mc.join("servers.dat")).unwrap(),
        encode_servers_dat_nbt("Server Pack", "127.0.0.1:25569")
    );
    // The existing friend-export workflow must not omit the shared scripts or
    // hand a friend this machine's loopback address. No second mod resolution.
    let archive = tmp.path().join("friend.mrpack");
    crate::core::importers::export_instance_mrpack(&dirs, &inst, &archive).unwrap();
    let mut zip = ZipArchive::new(File::open(archive).unwrap()).unwrap();
    for rel in keep.into_iter().chain([shared]) {
        let mut bytes = vec![];
        zip.by_name(&format!("overrides/{rel}"))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, server_before[Path::new(rel)]);
    }
    assert!(zip.by_name("overrides/servers.dat").is_err());
    let index: Value =
        serde_json::from_reader(zip.by_name("modrinth.index.json").unwrap()).unwrap();
    assert_eq!(index["dependencies"]["fabric-loader"], "0.19.5");
    let profile = dirs.instance_dir(&inst.id);
    let baseline: Value =
        serde_json::from_slice(&fs::read(profile.join("hostdeck-client-pack.json")).unwrap())
            .unwrap();
    assert_eq!(
        baseline["files"]["shared.jar"]["sha1"],
        sha1_file(&root.join(shared)).unwrap()
    );
    assert_eq!(baseline["files"].as_object().unwrap().len(), 2);
    fs::remove_file(mc.join(shared)).unwrap();
    let repair = before_launch(&profile, "1.20.1", "fabric", "", |_| {}, |_| {})
        .await
        .unwrap();
    assert_eq!(repair.restored, 1);
    assert_eq!(
        fs::read(mc.join(shared)).unwrap(),
        server_before[Path::new(shared)]
    );
    fs::write(mc.join(shared), "local edit").unwrap();
    let next = create(&dirs, &manager, 2, 4096, 80, &instances)
        .unwrap()
        .instance;
    assert_ne!(inst.id, next.id);
    assert_eq!(fs::read(mc.join(shared)).unwrap(), b"local edit");
    assert_eq!(
        fs::read(dirs.instance_mc_dir(&next.id).join(shared)).unwrap(),
        server_before[Path::new(shared)]
    );
    assert_eq!(contents(&old_mc), client_before);
    assert_eq!(contents(&root), server_before);
    let saved: Vec<Instance> =
        serde_json::from_slice(&fs::read(&dirs.instances_file).unwrap()).unwrap();
    assert_eq!(saved.len(), 3);
    assert_eq!(saved[0].companion_server_id, Some(2));
    assert_eq!(saved[1].id, inst.id);
    assert_eq!(saved[1].source_server_id, Some(2));
}

#[tokio::test]
async fn multiline_fabric_description_does_not_block_snapshot_or_hide_server_only_environment() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = AppDirs::resolve(Some(tmp.path()));
    let srv = ServerEntry {
        id: 3,
        ..server("fabric", Some("0.16.10"))
    };
    let mods = dirs.server_dir(srv.id).join("mods");
    // Reproduce a built descriptor with a literal LF on the description line,
    // not an escaped JSON newline. The authoritative environment follows it.
    let common = r#"{
  "schemaVersion": 1,
  "id": "betterend",
  "version": "4.0.11",
  "name": "Better End",
  "description": "More content for The End dimension.
Made by the pack authors.",
  "environment": "*"
}"#;
    assert!(serde_json::from_str::<Value>(common).is_err());
    let name = "better-end-4.0.11.jar";
    jar(&mods.join(name), &[("fabric.mod.json", common)]);
    let dedicated = common
        .replace("betterend", "dedicated")
        .replace("\"*\"", "\"server\"");
    jar(
        &mods.join("dedicated.jar"),
        &[("fabric.mod.json", &dedicated)],
    );
    let original = fs::read(mods.join(name)).unwrap();

    let report = snapshot(&dirs, &srv, 4096, 80, &Mutex::default()).unwrap();
    assert_eq!((report.copied_mods, report.skipped_server_mods), (1, 1));
    let profile = dirs.instance_dir(&report.instance.id);
    let client_jar = profile.join(".minecraft/mods").join(name);
    assert_eq!(fs::read(&client_jar).unwrap(), original);
    assert!(!profile.join(".minecraft/mods/dedicated.jar").exists());
    let pins: Value =
        serde_json::from_slice(&fs::read(profile.join("hostdeck-client-pack.json")).unwrap())
            .unwrap();
    assert_eq!(pins["files"][name]["mod_id"], "betterend");

    fs::remove_file(&client_jar).unwrap();
    let repair = before_launch(&profile, "1.20.1", "fabric", "", |_| {}, |_| {})
        .await
        .unwrap();
    assert_eq!(repair.restored, 1);
    assert_eq!(fs::read(client_jar).unwrap(), original);
    assert_eq!(fs::read(mods.join(name)).unwrap(), original);
}

#[test]
fn vanilla_and_plugin_cores_make_vanilla_clients_despite_jars_left_on_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = AppDirs::resolve(Some(tmp.path()));
    let root = dirs.server_dir(2);
    for folder in ["mods", "plugins"] {
        jar(
            &root.join(folder).join("unused.jar"),
            &[("plugin.yml", "server")],
        );
    }
    for core in ["paper", "purpur", "vanilla", "spigot", "folia"] {
        let report = snapshot(&dirs, &server(core, None), 4096, 80, &Mutex::default()).unwrap();
        assert_eq!(report.instance.loader, LoaderKind::Vanilla);
        assert_eq!(report.instance.loader_version, None);
        assert_eq!(report.copied_mods, 0);
        let mc = dirs.instance_mc_dir(&report.instance.id);
        assert_eq!(fs::read_dir(mc.join("mods")).unwrap().count(), 0);
        assert!(!mc.join("plugins").exists());
    }
}

#[test]
fn imported_packs_keep_confirmed_versions_and_only_explicit_server_sides_are_excluded() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = AppDirs::resolve(Some(tmp.path()));
    let root = dirs.server_dir(2);
    jar(
        &root.join("mods/multi.jar"),
        &[
            (
                "quilt.mod.json",
                r#"{"quilt_loader":{"metadata":{"description":"First line
Second line"}},"minecraft":{"environment":"dedicated_server"}}"#,
            ),
            ("fabric.mod.json", r#"{"id":"multi","environment":"*"}"#),
        ],
    );
    jar(
        &root.join("mods/common.jar"),
        &[(
            "META-INF/mods.toml",
            "[[dependencies.common]]\nside='SERVER'\n",
        )],
    );
    for (core, ver, copied) in [
        ("fabric", "0.16.10", 2),
        ("forge", "47.3.12", 2),
        ("neoforge", "47.1.9", 2),
        ("quilt", "0.27.1", 1),
    ] {
        let r = snapshot(&dirs, &server(core, Some(ver)), 4096, 80, &Mutex::default()).unwrap();
        assert_eq!(r.copied_mods, copied);
        assert_eq!(r.instance.loader.as_str(), core);
        assert_eq!(r.instance.loader_version.as_deref(), Some(ver));
    }
}

#[test]
fn missing_pins_bad_files_and_failed_publication_never_leave_partial_clients() {
    let tmp = tempfile::tempdir().unwrap();
    let mut dirs = AppDirs::resolve(Some(tmp.path()));
    let root = dirs.server_dir(2);
    fs::create_dir(&root).unwrap();
    let registry = Mutex::default();
    for srv in [
        server("fabric", None),
        server("forge", Some("latest")),
        server("fabric", Some("../0.16")),
        server("unknown", Some("1")),
    ] {
        assert!(snapshot(&dirs, &srv, 4096, 80, &registry).is_err());
    }
    fabric_core(&root);
    assert!(snapshot(&dirs, &server("paper", None), 4096, 80, &registry)
        .unwrap_err()
        .contains("файле запуска"));
    let srv = server("fabric", None);
    jar(&root.join("mods/aaa.jar"), &[("fabric.mod.json", "{}")]);
    fs::write(root.join("mods/zzz.jar"), b"truncated").unwrap();
    assert!(snapshot(&dirs, &srv, 4096, 80, &registry)
        .unwrap_err()
        .contains("zzz.jar"));
    jar(
        &root.join("mods/zzz.jar"),
        &[(
            "fabric.mod.json",
            "{\"description\":\"one\ntwo\",\"environment\":]",
        )],
    );
    let err = snapshot(&dirs, &srv, 4096, 80, &registry).unwrap_err();
    assert!(err.contains("zzz.jar") && err.contains("fabric.mod.json"));
    fs::remove_file(root.join("mods/zzz.jar")).unwrap();
    dirs.instances_file = root.join("server.jar/not-a-directory.json");
    assert!(snapshot(&dirs, &srv, 4096, 80, &registry).is_err());
    assert_eq!(fs::read_dir(&dirs.instances).unwrap().count(), 0);
    assert!(registry.lock().unwrap().is_empty());
    assert!(!dirs.root.join("instances.json").exists());
    assert!(root.join("mods/aaa.jar").is_file());
}

#[cfg(unix)]
#[test]
fn linked_mods_resources_or_metadata_are_not_followed() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let dirs = AppDirs::resolve(Some(tmp.path()));
    let srv = server("fabric", Some("0.16.10"));
    let root = dirs.server_dir(srv.id);
    fs::create_dir_all(root.join("mods")).unwrap();
    let outside = tmp.path().join("private");
    fs::create_dir(&outside).unwrap();
    jar(&outside.join("secret.jar"), &[("private", "secret")]);
    let registry = Mutex::default();
    for (src, rel) in [
        (outside.join("secret.jar"), "mods/external.jar"),
        (outside.clone(), "kubejs"),
        (outside.join("secret.jar"), ".hostdeck-mods.json"),
    ] {
        symlink(src, root.join(rel)).unwrap();
        assert!(
            snapshot(&dirs, &srv, 1024, 80, &registry).is_err(),
            "followed {rel}"
        );
        fs::remove_file(root.join(rel)).unwrap();
        assert!(registry.lock().unwrap().is_empty());
        assert_eq!(fs::read_dir(&dirs.instances).unwrap().count(), 0);
    }
}
