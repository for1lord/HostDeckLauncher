use super::{list_installed_content, load_content_meta, save_content_meta, InstalledModMeta};
use crate::models::CatalogProvider;
use std::fs;

#[test]
fn installed_rows_keep_provider_ids_for_disabled_files_and_exact_hashes_for_untracked_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mods = root.join("mods");
    fs::create_dir(&mods).unwrap();
    fs::write(mods.join("legacy.jar"), b"legacy").unwrap();
    fs::write(mods.join("tracked.jar.disabled"), b"tracked").unwrap();
    fs::write(mods.join("imported.jar"), b"abc").unwrap();
    fs::write(
        root.join(".hostdeck-mods.json"),
        r#"{"legacy.jar":{"project_id":"421"}}"#,
    )
    .unwrap();
    let mut meta = load_content_meta(root);
    meta.insert(
        "tracked.jar".into(),
        InstalledModMeta {
            source: Some(CatalogProvider::Modrinth),
            project_id: Some("12345678".into()),
            ..Default::default()
        },
    );
    save_content_meta(root, &meta);

    let rows = list_installed_content(root, "mod");
    let by_file = |name| rows.iter().find(|row| row.file == name).unwrap();
    let tracked = by_file("tracked.jar.disabled");
    assert!(!tracked.enabled);
    let payload = serde_json::to_value(tracked).unwrap();
    assert_eq!(payload["source"], "modrinth");
    assert_eq!(payload["projectId"], "12345678");
    let legacy = by_file("legacy.jar");
    assert_eq!(legacy.project_id.as_deref(), Some("421"));
    assert_eq!(legacy.source, None);
    let imported = by_file("imported.jar");
    assert_eq!(imported.project_id, None);
    assert_eq!(
        imported.sha1.as_deref(),
        Some("a9993e364706816aba3e25717850c26c9cd0d89d")
    );
}

#[test]
fn hash_lookup_repairs_the_exact_file_not_the_primary_jar_of_a_multi_file_version() {
    use serde_json::json;
    let h = "a".repeat(40);
    let ver = json!({"id":"same-version", "files":[
        {"primary":true,"filename":"forge.jar", "url":"forge", "hashes":{"sha1":"b".repeat(40)}},
        {"filename":"fabric.jar", "url":"fabric", "hashes":{"sha1":h}}
    ]});
    assert_eq!(
        super::exact_modrinth_match(&ver, &h.to_uppercase())
            .unwrap()
            .url,
        "fabric"
    );
    assert!(super::exact_modrinth_match(&ver, &"c".repeat(40)).is_none());
}
