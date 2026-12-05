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
