use super::*;
use crate::core::{dirs::AppDirs, server_mgr::ServerManager};
use serde_json::json;
use std::io::Write;
use zip::{write::SimpleFileOptions, ZipWriter};

fn archive(path: &Path, entries: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for &(name, text) in entries {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}
fn settings() -> Versions {
    Versions {
        core: Some("fabric".into()),
        mc_version: Some("1.20.1".into()),
        loader_version: Some("0.16.10".into()),
    }
}

#[test]
fn curseforge_distribution_without_manifest_creates_only_a_new_stopped_persistent_server() {
    let t = tempfile::tempdir().unwrap();
    let dirs = AppDirs::resolve(Some(t.path()));
    let mgr = ServerManager::load(&dirs);
    let existing = mgr.create_server(
        &dirs,
        "S2".into(),
        "fabric".into(),
        "1.20.1".into(),
        Some(25565),
        4.,
        80,
        None,
    );
    fs::write(dirs.server_dir(existing.id).join("keep"), "mine").unwrap();
    fs::create_dir(dirs.server_dir(existing.id + 1)).unwrap(); // even an unregistered directory isn't disposable
    let path = t
        .path()
        .join("Prominence_II_Hasturian_Era_Server_Pack_v3.9.6.zip");
    archive(
        &path,
        &[
            ("Server Files/mods/base.jar", "mod"),
            ("Server Files/config/fabric_loader_dependencies.json", "{}"),
            ("Server Files/kubejs/server_scripts/main.js", "gameplay"),
            (
                "Server Files/variables.txt",
                "MINECRAFT_VERSION='1.20.1'\nMODLOADER=Fabric\nMODLOADER_VERSION=0.16.10",
            ),
            ("Server Files/server.properties", "server-port=9"),
            ("Server Files/server.jar", "untrusted boot"),
            ("Server Files/eula.txt", "eula=true"),
            ("Server Files/start.bat", "not used"),
            ("Server Files/world/level.dat", "someone's save"),
        ],
    );
    let (pack, downloads) = unpack(&path, &dirs.servers).unwrap();
    assert!(downloads.is_empty());
    assert_eq!(pack.info.files, 3);
    assert_eq!(pack.info.versions.loader_version.as_deref(), Some("0.16.10"));
    let staging = pack.dir.path().to_owned();
    let srv = mgr
        .publish_server_pack(&dirs, pack, settings(), 4096, 80)
        .unwrap();
    assert!(srv.id > existing.id + 1);
    assert_ne!(srv.port, existing.port);
    assert_eq!(srv.status, "stopped");
    assert_eq!(srv.linked_instance_id, None);
    assert_eq!(srv.core, "fabric");
    assert_eq!(srv.mc_version, "1.20.1");
    let root = dirs.server_dir(srv.id);
    assert_eq!(fs::read(root.join("mods/base.jar")).unwrap(), b"mod");
    assert!(root.join("config/fabric_loader_dependencies.json").is_file());
    assert!(root.join("kubejs/server_scripts/main.js").is_file());
    for name in [
        "variables.txt",
        "server.jar",
        "eula.txt",
        "start.bat",
        "world/level.dat",
    ] {
        assert!(!root.join(name).exists());
    }
    assert!(fs::read_to_string(root.join("server.properties"))
        .unwrap()
        .contains(&format!("server-port={}\n", srv.port)));
    assert!(!staging.exists());
    assert_eq!(
        fs::read(dirs.server_dir(existing.id).join("keep")).unwrap(),
        b"mine"
    );
    assert_eq!(
        ServerManager::load(&dirs)
            .server(srv.id)
            .unwrap()
            .loader_version
            .as_deref(),
        Some("0.16.10")
    );
    assert_eq!(fs::read_dir(dirs.instances).unwrap().count(), 0);
    assert!(!dirs.instances_file.exists());
}

#[test]
fn no_versions_are_guessed_from_filename_and_cancel_or_failed_save_leaves_no_server() {
    let t = tempfile::tempdir().unwrap();
    let dirs = AppDirs::resolve(Some(t.path()));
    let path = t.path().join("Fabric-1.21.zip");
    archive(&path, &[("mods/base.jar", "x")]);
    let (pack, _) = unpack(&path, &dirs.servers).unwrap();
    assert!(pack.info.versions.mc_version.is_none() && pack.info.versions.core.is_none());
    let slot = Slot::default();
    let info = slot.store(pack);
    assert!(slot.take("stale").is_err());
    drop(slot.take(&info.token).unwrap());
    assert!(slot.take(&info.token).is_err());
    assert_eq!(fs::read_dir(&dirs.servers).unwrap().count(), 0);
    let mgr = ServerManager::load(&dirs);
    fs::create_dir(&dirs.servers_file).unwrap(); // cannot persist registry
    assert!(mgr
        .publish_server_pack(
            &dirs,
            unpack(&path, &dirs.servers).unwrap().0,
            settings(),
            4096,
            80
        )
        .is_err());
    assert_eq!(fs::read_dir(&dirs.servers).unwrap().count(), 0);
    assert!(mgr.servers.lock().unwrap().is_empty());
}

#[test]
fn mrpack_plans_server_downloads_and_layers_server_overrides_independent_of_zip_order() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("Dual.mrpack");
    let file = |path, side| json!({"path":path,"env":{"client":"unsupported","server":side},"downloads":["https://cdn.modrinth.com/example.jar"],"hashes":{"sha1":"a".repeat(40)},"fileSize":42});
    let index = json!({"dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.10"},"files":[file("mods/client.jar", "unsupported"),file("mods/server.jar", "required"),file("config/test.json", "required")]});
    archive(
        &path,
        &[
            ("modrinth.index.json", &index.to_string()),
            ("server-overrides/config/test.json", "server"),
            ("overrides/config/test.json", "base"),
            ("overrides/config/shared.json", "shared"),
            ("client-overrides/mods/wrong.jar", "client"),
            ("server-overrides/eula.txt", "true"),
        ],
    );
    let (p, files) = unpack(&path, t.path()).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].rel, Path::new("mods/server.jar"));
    assert_eq!(files[0].size, 42);
    let sides = crate::core::catalog::load_content_meta(p.dir.path());
    assert_eq!(sides.len(), 1);
    assert_eq!(sides["server.jar"].client_side.as_deref(), Some("unsupported"));
    assert_eq!(p.info.files, 3);
    assert_eq!(
        fs::read(p.dir.path().join("config/test.json")).unwrap(),
        b"server"
    );
    assert!(p.dir.path().join("config/shared.json").exists());
    assert!(!p.dir.path().join("mods/wrong.jar").exists());
    assert!(!p.dir.path().join("eula.txt").exists());
    assert!(p.info.versions.clone().confirmed(settings()).is_ok());
    assert!(p
        .info
        .versions
        .clone()
        .confirmed(Versions {
            core: Some("forge".into()),
            ..settings()
        })
        .is_err());
    assert!(p
        .info
        .versions
        .confirmed(Versions {
            loader_version: None,
            ..settings()
        })
        .is_err());
}

#[test]
fn unrelated_client_installer_only_ambiguous_and_unsafe_archives_do_not_become_servers() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("Server Pack.zip");
    let parent = t.path().join("servers");
    fs::create_dir(&parent).unwrap();
    for entries in [
        vec![("pack.mcmeta", "{}")],
        vec![("serverstarter.jar", "bootstrap"), ("start.sh", "script")],
        vec![
            ("manifest.json", "{}"),
            ("overrides/mods/mod.jar", "client override"),
        ],
        vec![("mmc-pack.json", "{}"), (".minecraft/mods/mod.jar", "client mod")],
        vec![("one/mods/file.jar", "x"), ("two/mods/file.jar", "y")],
        vec![("mods/file.jar", "x"), ("mods/../escape", "bad")],
        vec![("mods/file.jar", "x"), ("config/CON.txt", "bad")],
        vec![("mods/Base.jar", "x"), ("mods/base.jar", "y")],
    ] {
        archive(&path, &entries);
        assert!(unpack(&path, &parent).is_err(), "{entries:?}");
    }
    let mut z = ZipWriter::new(File::create(&path).unwrap());
    z.add_symlink("mods/link.jar", "../target", SimpleFileOptions::default())
        .unwrap();
    z.finish().unwrap();
    assert!(unpack(&path, &parent).is_err());
    let index = json!({"dependencies":{"minecraft":"1.20.1"},"files":[{"path":"mods/big.jar","fileSize": MAX_BYTES+1,"downloads":[],"hashes":{}}]});
    archive(&path, &[("modrinth.index.json", &index.to_string())]);
    assert!(unpack(&path, &parent).is_err());
    assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
}
