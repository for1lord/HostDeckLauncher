use super::*;
use crate::core::{catalog::list_installed_content, client_repair::before_launch};
use serde_json::json;
use zip::{write::SimpleFileOptions, ZipWriter};

fn jar(path: &Path, descriptor: &str, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut w = ZipWriter::new(fs::File::create(path).unwrap());
    w.start_file(descriptor, SimpleFileOptions::default())
        .unwrap();
    w.write_all(text.as_bytes()).unwrap();
    w.finish().unwrap();
}
fn fabric(path: &Path, id: &str, version: &str) {
    jar(
        path,
        "fabric.mod.json",
        &json!({"id":id,"version":version,"environment":"*"}).to_string(),
    );
}
fn target(root: &Path, name: &str, kind: Kind) -> Target {
    Target {
        target_kind: kind,
        target_id: "2".into(),
        loader: "fabric".into(),
        mc_version: "1.20.1".into(),
        file: name.into(),
        sha1: sha1_file(&root.join("mods").join(name)).unwrap(),
    }
}
fn remote(version: &str) -> InstalledModMeta {
    InstalledModMeta {
        source: Some(CatalogProvider::CurseForge),
        project_id: Some("42".into()),
        version_id: Some(version.into()),
        version_number: Some(version.into()),
        ..Default::default()
    }
}

#[test]
fn downgrades_exact_file_in_one_target_persists_pin_and_preserves_overrides() {
    let d = tempfile::tempdir().unwrap();
    let server = d.path().join("servers/2");
    let client = d.path().join("client");
    for r in [&server, &client] {
        fabric(&r.join("mods/lib-2.jar"), "lib", "2");
    }
    let previous = server.join("mods/lib-2.jar");
    let cache = d.path().join("original-cache.jar");
    fs::hard_link(&previous, &cache).unwrap();
    let before = fs::read(&previous).unwrap();
    let t = target(&server, "lib-2.jar", Kind::Server);
    let other = InstalledModMeta {
        title: Some("Other mod".into()),
        ..Default::default()
    };
    write_content_meta(
        &server,
        &HashMap::from([
            (
                "lib-2.jar".into(),
                InstalledModMeta {
                    side_override: Some("both".into()),
                    title: Some("Library".into()),
                    ..remote("2")
                },
            ),
            ("other.jar".into(), other),
        ]),
    )
    .unwrap();
    let older = d.path().join("download/lib-1.jar");
    fabric(&older, "lib", "1");
    assert_eq!(
        t.replace(&server, &older, Some(&remote("1")), false)
            .unwrap(),
        "lib-1.jar"
    );
    assert!(!previous.exists());
    assert_eq!(fs::read_dir(server.join("mods")).unwrap().count(), 1);
    let rows = list_installed_content(&server, "mod");
    let row = &rows[0];
    assert!(row.version_pinned && row.enabled);
    assert_eq!(row.version_id.as_deref(), Some("1"));
    assert_eq!(row.side_override.as_deref(), Some("both"));
    assert_eq!(row.title.as_deref(), Some("Library"));
    assert_eq!(row.sha1, Some(sha1_file(&older).unwrap()));
    assert_eq!(fs::read(&cache).unwrap(), before);
    assert_eq!(fs::read(client.join("mods/lib-2.jar")).unwrap(), before);
    // Finishing an unrelated queued catalog install must not discard this pin.
    let mut report = crate::core::catalog::CatalogInstallReport::default();
    report.record_files(&server, [("from-queue.jar".into(), remote("7"))].into());
    assert!(report.skipped_warnings.is_empty());
    let records = read_content_meta(&server).unwrap();
    assert!(!records.contains_key("lib-2.jar"));
    assert_eq!(records["other.jar"].title.as_deref(), Some("Other mod"));
    let t2 = target(&server, "lib-1.jar", Kind::Server);
    let newer = d.path().join("download/lib-2.jar");
    fabric(&newer, "lib", "2");
    assert!(t2
        .replace(&server, &newer, Some(&remote("2")), true)
        .unwrap_err()
        .contains("закреплена"));
    assert!(t.pin(&server, false).is_err()); // stale UI cannot unlock the new file
    t2.pin(&server, false).unwrap();
    t2.replace(&server, &newer, Some(&remote("2")), true)
        .unwrap();
    assert!(!list_installed_content(&server, "mod")[0].version_pinned);
}

#[tokio::test]
async fn local_replacement_keeps_disabled_state_and_satisfies_a_name_only_client_pack() {
    let d = tempfile::tempdir().unwrap();
    let profile = d.path().join("client");
    let root = profile.join(".minecraft");
    fabric(&root.join("mods/pack.jar.disabled"), "pack", "2");
    let ca = root.join("config/crash_assistant");
    fs::create_dir_all(&ca).unwrap();
    fs::write(
        ca.join("config.toml"),
        "[general]\nhelp_link='https://example.org/pack'\n[modpack_modlist]\nenabled=true\n",
    )
    .unwrap();
    fs::write(ca.join("modlist.json"), r#"["pack.jar"]"#).unwrap();
    let t = target(&root, "pack.jar.disabled", Kind::Instance);
    let src = d.path().join("my-older-build.jar");
    fabric(&src, "pack", "1.2.3");
    let name = t.replace(&root, &src, None, false).unwrap();
    assert_eq!(name, "my-older-build.jar.disabled");
    let list = list_installed_content(&root, "mod");
    assert_eq!(list.len(), 1);
    assert!(list[0].version_pinned && !list[0].enabled);
    assert_eq!(list[0].version_number.as_deref(), Some("1.2.3"));
    assert_eq!(list[0].version_id, None);
    let report = before_launch(&profile, "1.20.1", "fabric", "", |_| {}, |_| {})
        .await
        .unwrap();
    assert_eq!(report.restored, 0);
    assert!(report.incomplete.is_none());
    assert!(!root.join("mods/pack.jar").exists());
}

#[test]
fn rejects_aliases_wrong_loader_side_corrupt_archives_stale_hashes_and_filename_collisions() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("server");
    let old = root.join("mods/original.jar");
    fabric(&old, "wanted", "2");
    let t = target(&root, "original.jar", Kind::Server);
    let src = d.path().join("new.jar");
    let fails = || assert!(t.replace(&root, &src, None, false).is_err());
    for (desc, body) in [
        ("fabric.mod.json", r#"{"id":"other","provides":["wanted"]}"#),
        (
            "fabric.mod.json",
            r#"{"id":"wanted","environment":"client"}"#,
        ),
        ("fabric.mod.json", "{}"),
        ("fabric.mod.json", "invalid"),
        ("META-INF/mods.toml", "[[mods]]\nmodId='wanted'"),
    ] {
        jar(&src, desc, body);
        fails();
        assert_eq!(sha1_file(&old).unwrap(), t.sha1);
    }
    fs::write(&src, b"not a ZIP").unwrap();
    fails();
    fabric(&src, "wanted", "1");
    fs::write(root.join("mods/NEW.jar.disabled"), b"other").unwrap();
    fails();
    assert_eq!(
        fs::read(root.join("mods/NEW.jar.disabled")).unwrap(),
        b"other"
    );
    fs::remove_file(root.join("mods/NEW.jar.disabled")).unwrap();
    fs::write(&old, b"user edit").unwrap();
    fails();
    assert_eq!(fs::read(&old).unwrap(), b"user edit");
    assert!(!root.join(".hostdeck-mods.json").exists());
    assert_eq!(fs::read_dir(root.join("mods")).unwrap().count(), 1);
}

#[test]
fn failed_publication_restores_original_even_when_release_filenames_match() {
    let d = tempfile::tempdir().unwrap();
    let old = d.path().join("mod.jar");
    fs::write(&old, b"previous").unwrap();
    for name in ["mod.jar", "older.jar"] {
        let mut incoming = NamedTempFile::new_in(d.path()).unwrap();
        incoming.write_all(b"new").unwrap();
        assert!(publish(&old, &d.path().join(name), incoming, || Err(
            "metadata is read only".into()
        ))
        .is_err());
        assert_eq!(fs::read(&old).unwrap(), b"previous");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }
    let taken = d.path().join("taken.jar");
    fs::write(&taken, b"different").unwrap();
    assert!(publish(
        &old,
        &taken,
        NamedTempFile::new_in(d.path()).unwrap(),
        || panic!("must not commit")
    )
    .is_err());
    assert_eq!(fs::read(&taken).unwrap(), b"different");
    assert_eq!(fs::read(old).unwrap(), b"previous");
}

#[test]
fn local_quilt_forge_neoforge_replacements_check_primary_declarations_not_filenames() {
    let d = tempfile::tempdir().unwrap();
    for (loader, desc, body) in [
        (
            "quilt",
            "quilt.mod.json",
            r#"{"quilt_loader":{"id":"test","version":"1"}}"#,
        ),
        (
            "forge",
            "META-INF/mods.toml",
            "[[mods]]\nmodId='test'\nversion='1'",
        ),
        (
            "neoforge",
            "META-INF/neoforge.mods.toml",
            "[[mods]]\nmodId='test'\nversion='1'",
        ),
    ] {
        let root = d.path().join(loader);
        let installed = root.join("mods/original.jar");
        jar(&installed, desc, body);
        let src = d.path().join("download/original.jar");
        jar(&src, desc, &body.replace('1', "2"));
        let mut t = target(&root, "original.jar", Kind::Instance);
        t.loader = loader.into();
        t.mc_version = "1.21.1".into();
        t.replace(&root, &src, None, false).unwrap();
        assert_eq!(
            read_content_meta(&root).unwrap()["original.jar"]
                .version_number
                .as_deref(),
            Some("2")
        );
    }
}

#[cfg(unix)]
#[test]
fn refuses_symlinks_and_paths_outside_the_selected_mods_folder() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("server");
    let old = root.join("mods/a.jar");
    fabric(&old, "test", "1");
    let mut t = target(&root, "a.jar", Kind::Server);
    let other = d.path().join("other.jar");
    fs::rename(&old, &other).unwrap();
    std::os::unix::fs::symlink(&other, &old).unwrap();
    assert!(t.pin(&root, true).is_err());
    t.file = "../../other.jar".into();
    assert!(t.replace(&root, &other, None, false).is_err());
    fs::remove_file(&old).unwrap();
    fs::remove_dir(root.join("mods")).unwrap();
    std::os::unix::fs::symlink(d.path(), root.join("mods")).unwrap();
    t.file = "other.jar".into();
    assert!(t.pin(&root, true).is_err());
    assert_eq!(sha1_file(&other).unwrap(), t.sha1);
    assert!(!root.join(".hostdeck-mods.json").exists());
}
