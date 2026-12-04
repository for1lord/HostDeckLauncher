use super::*;
use crate::models::DimensionKind::{End, Nether, Overworld};
use std::collections::BTreeSet;
use std::fs::File;
use tempfile::tempdir;
use zip::ZipArchive;

// A tiny uncompressed level.dat: two independent saves can share *both* fields.
const LEVEL: &[u8] = b"\x0a\0\0\x08\0\x09LevelName\0\x03SMP\x04\0\x0aRandomSeed\0\0\0\0\0\0\0\x07\0";

fn put(root: &Path, rel: &str, data: &[u8]) {
    let file = root.join(rel);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, data).unwrap();
}

fn files_in_zip(path: &str) -> BTreeSet<String> {
    ZipArchive::new(File::open(path).unwrap())
        .unwrap()
        .file_names()
        .map(str::to_owned)
        .collect()
}

fn names(files: &[&str]) -> BTreeSet<String> {
    files.iter().map(|s| s.to_string()).collect()
}

#[test]
fn groups_split_folders_per_map_and_server_not_by_seed_or_name() {
    let temp = tempdir().unwrap();
    let a = temp.path().join("1");
    put(
        &a,
        "server.properties",
        b"# level-name=ignore\nlevel-name=old\nlevel-name = island\r\n",
    );
    for root in ["island", "duel", "duel_nether", "plugins"] {
        put(&a, &format!("{root}/level.dat"), LEVEL);
    }
    for (folder, mb) in [
        ("island/region", 1),
        ("island_nether/DIM-1/region", 2),
        ("island_the_end/DIM1/region", 3),
    ] {
        fs::create_dir_all(a.join(folder)).unwrap();
        File::create(a.join(folder).join("r.mca"))
            .unwrap()
            .set_len(mb * 1_048_576)
            .unwrap();
    }
    // A genuine second overworld that happens to have a suffix, and an orphan.
    put(&a, "duel_nether/region/surface", b"surface");
    put(&a, "duel_nether/DIM-1/region/nether", b"nether");
    put(&a, "lost_the_end/DIM1/region/outer", b"end");
    let worlds = list_server_worlds(&a, 1, "Same server name");
    assert_eq!(
        worlds
            .iter()
            .map(|w| w.folder.clone())
            .collect::<BTreeSet<_>>(),
        names(&["duel", "duel_nether", "island", "lost_the_end"])
    );
    let main = &worlds[0];
    assert_eq!(
        (
            &*main.folder,
            &*main.name,
            main.seed.as_deref(),
            main.size_mb
        ),
        ("island", "SMP", Some("7"), 6.0)
    );
    assert_eq!(
        main.dimensions
            .iter()
            .map(|d| (d.kind, d.folder.as_str(), d.size_mb))
            .collect::<Vec<_>>(),
        [
            (Overworld, "island", 1.0),
            (Nether, "island_nether", 2.0),
            (End, "island_the_end", 3.0)
        ]
    );
    assert_eq!(
        worlds
            .iter()
            .find(|w| w.folder == "lost_the_end")
            .unwrap()
            .dimensions[0]
            .kind,
        End
    );
    assert!(worlds.iter().all(|w| w.source_id == "1"));

    let b = temp.path().join("2");
    put(&b, "island/level.dat", LEVEL);
    let other = list_server_worlds(&b, 2, "Same server name");
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].source_id, "2");
    assert_eq!(other[0].dimensions.len(), 1);
    assert_eq!(Path::new(&other[0].dimensions[0].path), b.join("island"));
}

#[test]
fn nether_and_end_without_recognized_overworld_are_one_card() {
    let tmp = tempdir().unwrap();
    let srv = tmp.path();
    // Minimal on-disk reproduction: both dimensions round to 0.0 MB.
    fs::create_dir_all(srv.join("world_the_end/DIM1")).unwrap();
    fs::create_dir_all(srv.join("world_nether/DIM-1")).unwrap();
    let worlds = list_server_worlds(srv, 1, "Svaston");
    assert_eq!(worlds.len(), 1);
    let world = &worlds[0];
    assert_eq!(
        (&*world.folder, &*world.name, world.size_mb),
        ("world", "world", 0.0)
    );
    assert!(world.path.is_none() && world.last_played.is_none());
    assert_eq!(
        world
            .dimensions
            .iter()
            .map(|d| (d.kind, d.folder.as_str()))
            .collect::<Vec<_>>(),
        [(Nether, "world_nether"), (End, "world_the_end")]
    );
    assert!(world
        .dimensions
        .iter()
        .all(|d| Path::new(&d.path) == srv.join(&d.folder)));
    assert!(!srv.join("world").exists());

    // The surface directory may exist before its first recognisable save. A
    // session.lock is neither a selectable Overworld nor proof the JVM is live.
    put(srv, "world/session.lock", b"lock");
    let partial = list_server_worlds(srv, 1, "Svaston");
    assert_eq!(partial.len(), 1);
    assert_eq!(partial[0].folder, world.folder);
    assert!(partial[0].path.is_none() && partial[0].dimensions.len() == 2);

    // Model the files becoming visible on shutdown; no file has to be moved.
    put(srv, "world/level.dat", LEVEL);
    let saved = list_server_worlds(srv, 1, "Svaston");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].folder, world.folder);
    assert_eq!(
        Path::new(saved[0].path.as_deref().unwrap()),
        srv.join("world")
    );
    assert_eq!(
        saved[0]
            .dimensions
            .iter()
            .map(|d| d.kind)
            .collect::<Vec<_>>(),
        [Overworld, Nether, End]
    );
}

#[test]
fn virtual_group_actions_use_only_the_selected_root_not_the_group_key() {
    let tmp = tempdir().unwrap();
    let (srv, mc, backups) = (
        tmp.path().join("s"),
        tmp.path().join("mc"),
        tmp.path().join("out"),
    );
    // A non-world directory, NOT a source of metadata/datapacks. Also exercise
    // a verified pair belonging to a map other than the configured level.
    put(&srv, "island/icon.png", b"unrelated");
    put(&srv, "island/datapacks/other", b"unrelated");
    put(&srv, "island_nether/DIM-1/region/lava", b"lava");
    put(&srv, "island_the_end/DIM1/region/end", b"end");
    put(&srv, "island_the_end/level.dat_old", LEVEL);
    let worlds = list_server_worlds(&srv, 2, "srv");
    assert_eq!(worlds.len(), 1);
    let w = &worlds[0];
    assert_eq!(&w.folder, "island");
    assert!(w.path.is_none() && w.icon_base64.is_none() && w.last_played.is_none() && w.seed.is_none());
    assert!(serde_json::to_value(w).unwrap().get("path").is_none());
    for id in [None, Some("island")] {
        assert!(backup_server_world(&srv, "island", id, &backups).is_err());
        assert!(transfer_server_world_to_instance(&srv, "island", id, &mc).is_err());
    }
    let zip = backup_server_world(&srv, "island", Some("island_nether"), &backups).unwrap();
    assert_eq!(files_in_zip(&zip), names(&["DIM-1/region/lava"]));
    let copy = |dim: &str| transfer_server_world_to_instance(&srv, "island", Some(dim), &mc);
    assert!(copy("island_nether").unwrap_err().contains("level.dat"));
    assert_eq!(fs::read_dir(mc.join("saves")).unwrap().count(), 0);
    let save = mc.join("saves").join(copy("island_the_end").unwrap());
    assert_eq!(fs::read(save.join("DIM1/region/end")).unwrap(), b"end");
    assert_eq!(fs::read(save.join("level.dat")).unwrap(), LEVEL);
    assert!(!save.join("datapacks").exists() && !save.join("DIM-1").exists());
    fs::remove_dir_all(srv.join("island_nether")).unwrap();
    // The End still exists but is now a standalone orphan, not part of `island`.
    assert!(copy("island_the_end").is_err());
    assert!(backup_server_world(&srv, "island", Some("island_the_end"), &backups).is_err());
    assert_eq!(
        list_server_worlds(&srv, 2, "srv")[0].folder,
        "island_the_end"
    );
}

#[test]
fn metadata_only_siblings_need_corroboration_and_never_expand_the_replacement_plan() {
    let tmp = tempdir().unwrap();
    let (srv, history) = (tmp.path().join("server"), tmp.path().join("history"));
    put(&srv, "server.properties", b"level-name=ice");
    for folder in ["ice_nether", "other_nether", "other_the_end"] {
        put(&srv, &format!("{folder}/level.dat"), LEVEL);
    }
    let list = || list_server_worlds(&srv, 3, "srv");
    let replacements = || {
        preview_world_transfer(&srv, &history)
            .unwrap()
            .target
            .replace_folders
    };
    let keys = || {
        list()
            .into_iter()
            .map(|w| w.folder)
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        keys(),
        names(&["ice_nether", "other_nether", "other_the_end"])
    );
    put(&srv, "ice_the_end/level.dat_old", LEVEL);
    put(&srv, "ice_the_end/uid.dat", b"id");
    assert_eq!(keys(), names(&["ice", "other_nether", "other_the_end"]));
    let w = &list()[0];
    assert_eq!(&w.name, "ice"); // not the name/seed shared by all four NBT files
    assert_eq!(
        w.dimensions.iter().map(|d| d.kind).collect::<Vec<_>>(),
        [Nether, End]
    );
    assert!(replacements().is_empty());
    put(&srv, "ice_the_end/DIM1/region/void", b"end");
    assert_eq!(list()[0].dimensions.len(), 2);
    assert_eq!(replacements(), ["ice_the_end"]); // marked split only
    put(&srv, "ice/level.dat", LEVEL); // surface appears at a later scan
    let w = &list()[0];
    assert_eq!(
        w.dimensions.iter().map(|d| d.kind).collect::<Vec<_>>(),
        [Overworld, Nether, End]
    );
    assert_eq!(Path::new(w.path.as_deref().unwrap()), srv.join("ice"));
    assert_eq!(w.seed.as_deref(), Some("7"));
    // A suffix save with its own surface is independent, even under level-name.
    put(&srv, "ice_nether/region/surface", b"own terrain");
    assert!(keys().contains("ice_nether"));
    assert_eq!(list()[0].dimensions.len(), 2);
    assert_eq!(replacements(), ["ice", "ice_the_end"]);
}

#[test]
fn counts_embedded_bytes_once_and_keeps_conflicting_roots_visible() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    put(root, "world/level.dat", LEVEL);
    for folder in [
        "world/region",
        "world/DIM-1/region",
        "world/DIM1/region",
        "world_nether/DIM-1/region",
    ] {
        fs::create_dir_all(root.join(folder)).unwrap();
        File::create(root.join(folder).join("r.mca"))
            .unwrap()
            .set_len(1_048_576)
            .unwrap();
    }
    let worlds = list_server_worlds(root, 6, "mixed");
    assert_eq!(worlds.len(), 2); // ambiguous sibling is never swallowed
    assert_eq!((worlds[0].size_mb, worlds[1].size_mb), (3.0, 1.0));
    assert!(worlds[0].dimensions.iter().all(|p| p.size_mb == 1.0));
    let nether = &worlds[0].dimensions[1];
    assert_eq!(nether.kind, Nether);
    assert_eq!(root.join(&nether.folder), root.join("world").join("DIM-1"));

    put(root, "server.properties", b"level-name=world_nether\n");
    fs::remove_dir_all(root.join("world/DIM-1")).unwrap();
    let worlds = list_server_worlds(root, 6, "mixed");
    assert_eq!(worlds.len(), 2); // the configured level is never another world's child
    assert_eq!(worlds[0].folder, "world_nether");
}

#[test]
fn singleplayer_remains_one_card_per_save() {
    let mc = tempdir().unwrap();
    put(mc.path(), "saves/world/level.dat", LEVEL);
    put(mc.path(), "saves/world_nether/level.dat", LEVEL);
    put(
        mc.path(),
        "saves/world_nether/DIM-1/region/r.mca",
        b"nether",
    );
    let worlds = list_instance_worlds(mc.path(), "player", "Player");
    assert_eq!(worlds.len(), 2);
    assert!(worlds
        .iter()
        .all(|w| w.name == "SMP" && w.source_kind == "instance" && w.source_id == "player"));
    assert!(worlds
        .iter()
        .all(|w| serde_json::to_value(w).unwrap().get("dimensions").is_none()));
}

#[test]
fn split_actions_only_touch_selected_folder_and_never_replace_a_save() {
    let temp = tempdir().unwrap();
    let server = temp.path().join("server");
    let backups = temp.path().join("backups");
    let mc = temp.path().join("mc");
    put(&server, "world/level.dat", LEVEL);
    put(&server, "world/region/surface", b"surface");
    put(&server, "world_nether/DIM-1/region/lava", b"lava");
    put(&server, "world_nether/session.lock", b"lock");
    put(&server, "world_the_end/DIM1/region/void", b"end");
    let zip = backup_server_world(&server, "world", Some("world_nether"), &backups).unwrap();
    assert_eq!(files_in_zip(&zip), names(&["DIM-1/region/lava"]));
    let next_zip = backup_server_world(&server, "world", Some("world_nether"), &backups).unwrap();
    assert_ne!(zip, next_zip);
    let old_scope = backup_server_world(&server, "world", None, &backups).unwrap();
    assert_eq!(
        files_in_zip(&old_scope),
        names(&["region/surface", "level.dat"])
    );

    put(&mc, "saves/world_nether/keep", b"existing");
    let name = transfer_server_world_to_instance(&server, "world", Some("world_nether"), &mc).unwrap();
    assert_ne!(name, "world_nether");
    let save = mc.join("saves").join(name);
    assert_eq!(fs::read(save.join("DIM-1/region/lava")).unwrap(), b"lava");
    assert_eq!(fs::read(save.join("level.dat")).unwrap(), LEVEL);
    for excluded in ["session.lock", "region", "DIM1"] {
        assert!(!save.join(excluded).exists());
    }
    assert_eq!(
        fs::read(mc.join("saves/world_nether/keep")).unwrap(),
        b"existing"
    );
    assert!(!server.join("world_nether/level.dat").exists());
}

#[test]
fn embedded_zip_and_copy_respect_scope_and_preserve_dimension_layout() {
    let temp = tempdir().unwrap();
    let server = temp.path().join("srv");
    let backups = temp.path().join("backups");
    let mc = temp.path().join("profile");
    put(&server, "world/level.dat", LEVEL);
    for path in [
        "DIM-1/region/lava",
        "DIM1/region/void",
        "region/surface",
        "datapacks/pack/data/DIM1/keep",
    ] {
        put(&server, &format!("world/{path}"), b"ok");
    }
    let scope = Path::new("world").join("DIM1");
    let end = scope.to_str();
    let zip = backup_server_world(&server, "world", end, &backups).unwrap();
    assert_eq!(files_in_zip(&zip), names(&["region/void"]));
    let zip = backup_server_world(&server, "world", Some("world"), &backups).unwrap();
    assert_eq!(
        files_in_zip(&zip),
        names(&[
            "level.dat",
            "region/surface",
            "datapacks/pack/data/DIM1/keep"
        ])
    );

    let name = transfer_server_world_to_instance(&server, "world", end, &mc).unwrap();
    let save = mc.join("saves").join(name);
    assert_eq!(fs::read(save.join("level.dat")).unwrap(), LEVEL);
    assert!(save.join("DIM1/region/void").is_file());
    assert!(save.join("datapacks/pack/data/DIM1/keep").is_file());
    assert!(!save.join("region").exists() && !save.join("DIM-1").exists());
    let name = transfer_server_world_to_instance(&server, "world", Some("world"), &mc).unwrap();
    let primary = mc.join("saves").join(name);
    assert!(primary.join("region/surface").is_file());
    assert!(!primary.join("DIM1").exists() && !primary.join("DIM-1").exists());
}

#[test]
fn stale_or_invalid_selection_does_not_fall_back_and_failed_copy_is_removed() {
    let temp = tempdir().unwrap();
    let server = temp.path().join("srv");
    let out = temp.path().join("out");
    let mc = temp.path().join("mc");
    put(&server, "world/region/surface", b"surface");
    put(&server, "world_nether/DIM-1/region/lava", b"nether");
    put(&server, "other/level.dat", LEVEL);
    let listed = list_server_worlds(&server, 1, "srv");
    let old_folder = &listed[0].dimensions[1].folder;
    fs::rename(
        server.join("world_nether/DIM-1"),
        server.join("world/DIM-1"),
    )
    .unwrap();
    for id in [old_folder.as_str(), "other", "../other"] {
        assert!(backup_server_world(&server, "world", Some(id), &out).is_err());
        assert!(transfer_server_world_to_instance(&server, "world", Some(id), &mc).is_err());
    }
    assert!(backup_server_world(&server, "../world", None, &out).is_err());
    assert!(!out.exists() && !mc.exists());
    let dim = Path::new("world").join("DIM-1");
    assert!(
        transfer_server_world_to_instance(&server, "world", dim.to_str(), &mc)
            .unwrap_err()
            .contains("level.dat")
    );
    assert_eq!(fs::read_dir(mc.join("saves")).unwrap().count(), 0);
}

#[test]
fn client_preview_and_first_install_then_identical_retry_create_no_backups() {
    let tmp = tempdir().unwrap();
    let (mc, srv, history) = (
        tmp.path().join("mc"),
        tmp.path().join("2"),
        tmp.path().join("backups/2"),
    );
    put(&mc, "saves/New World/level.dat", LEVEL);
    put(&mc, "saves/New World/region/r.mca", b"first");
    put(&mc, "saves/New World/session.lock", b"client lock");
    put(&srv, "server.properties", b"level-name = island\n");
    let preview = preview_world_transfer(&srv, &history).unwrap();
    assert_eq!(preview.target.level_folder, "island");
    assert!(
        preview.target.replace_folders.is_empty() && !history.exists() && !srv.join("island").exists()
    );
    let copy = |target: &TransferTarget| {
        transfer_world_to_server(&mc, "New World", &srv, &history, target).unwrap()
    };
    let first = copy(&preview.target);
    assert!(!first.unchanged && first.previous_path.is_none());
    assert!(!srv.join("world").exists() && !srv.join("island/session.lock").exists());
    assert!(mc.join("saves/New World/session.lock").is_file());
    let preview = preview_world_transfer(&srv, &history).unwrap();
    assert_eq!(preview.target.replace_folders, ["island"]);
    put(&srv, "island/session.lock", b"old lock");
    assert!(copy(&preview.target).unchanged && !history.exists());
    // Same NBT, seed, file name and length. A changed region must still be installed.
    put(&mc, "saves/New World/region/r.mca", b"other");
    let backup = PathBuf::from(copy(&preview.target).previous_path.unwrap());
    assert_eq!(
        fs::read(backup.join("island/region/r.mca")).unwrap(),
        b"first"
    );
    assert_eq!(fs::read(srv.join("island/region/r.mca")).unwrap(), b"other");
    assert!(copy(&preview.target).unchanged);
    assert_eq!(fs::read_dir(&history).unwrap().count(), 1);
    assert_eq!(list_server_worlds(&srv, 2, "srv").len(), 1);
}

#[test]
fn previous_versions_and_displaced_split_dimensions_do_not_become_world_cards() {
    let tmp = tempdir().unwrap();
    let (mc, srv, history) = (
        tmp.path().join("mc"),
        tmp.path().join("srv"),
        tmp.path().join("history"),
    );
    put(&mc, "saves/New World/level.dat", LEVEL);
    put(&mc, "saves/New World/DIM1/region/end", b"new end");
    put(&mc, "saves/New World/DIM-1/region/nether", b"new nether");
    for path in [
        "world/level.dat",
        "world/DIM-1/region/in",
        "world/DIM1/region/in",
        "world_nether/DIM-1/region/n",
        "world_the_end/DIM1/region/e",
        "world-old-1796364280/level.dat",
        "world-old-town/level.dat",
        "arena-old-1796364280/level.dat",
    ] {
        put(&srv, path, b"old");
    }
    let preview = preview_world_transfer(&srv, &history).unwrap();
    assert_eq!(preview.legacy_folders, ["world-old-1796364280"]);
    assert_eq!(
        preview.target.replace_folders,
        ["world", "world_nether", "world_the_end"]
    );
    let result = transfer_world_to_server(&mc, "New World", &srv, &history, &preview.target).unwrap();
    let old = PathBuf::from(result.previous_path.unwrap());
    for rel in [
        "world/DIM-1/region/in",
        "world_nether/DIM-1/region/n",
        "world_the_end/DIM1/region/e",
    ] {
        assert_eq!(fs::read(old.join(rel)).unwrap(), b"old");
        assert!(!srv.join(rel).exists());
    }
    let listed = list_server_worlds(&srv, 1, "srv");
    assert_eq!(listed[0].dimensions.len(), 3);
    assert_eq!(
        listed
            .into_iter()
            .map(|w| w.folder)
            .collect::<BTreeSet<_>>(),
        names(&["world", "world-old-town", "arena-old-1796364280"])
    );
    assert_eq!(
        fs::read(srv.join("world-old-1796364280/level.dat")).unwrap(),
        b"old"
    );
    assert_eq!(
        fs::read(srv.join("world/DIM1/region/end")).unwrap(),
        b"new end"
    );
    assert!(preview_world_transfer(&srv, &history).unwrap().has_history);
    // A deliberately configured active map wins even if it uses the old naming convention.
    put(
        &srv,
        "server.properties",
        b"level-name=world-old-1796364280\n",
    );
    assert_eq!(
        list_server_worlds(&srv, 1, "srv")[0].folder,
        "world-old-1796364280"
    );
}

#[test]
fn stale_or_unsafe_destination_and_failed_archive_leave_originals_in_place() {
    let tmp = tempdir().unwrap();
    let (mc, srv, history) = (
        tmp.path().join("mc"),
        tmp.path().join("srv"),
        tmp.path().join("history"),
    );
    put(&mc, "saves/solo/level.dat", LEVEL);
    put(&srv, "world/level.dat", b"server");
    // A suffix isn't enough to replace an independent map.
    put(&srv, "world_nether/region/surface", b"independent");
    let expected = preview_world_transfer(&srv, &history).unwrap().target;
    assert_eq!(expected.replace_folders, ["world"]);
    let transfer = |source: &str| transfer_world_to_server(&mc, source, &srv, &history, &expected);
    assert!(transfer("missing").is_err() && transfer("../solo").is_err());
    put(
        &srv,
        "world_the_end/DIM1/region/end",
        b"appeared after review",
    );
    assert!(transfer("solo").is_err());
    fs::remove_dir_all(srv.join("world_the_end")).unwrap();
    for value in ["custom", "../outside", "plugins"] {
        put(
            &srv,
            "server.properties",
            format!("level-name={value}").as_bytes(),
        );
        assert!(transfer("solo").is_err());
    }
    assert!(!history.exists());
    put(&srv, "server.properties", b"level-name=world\n");
    fs::write(&history, b"not a directory").unwrap();
    assert!(transfer("solo").is_err());
    assert_eq!(fs::read(srv.join("world/level.dat")).unwrap(), b"server");
    assert_eq!(
        fs::read(srv.join("world_nether/region/surface")).unwrap(),
        b"independent"
    );
    assert!(fs::read_dir(srv).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".hostdeck-import-")));
}

#[cfg(unix)]
#[test]
fn linked_source_terrain_fails_before_replacing_a_live_folder() {
    use std::os::unix::fs::symlink;
    let tmp = tempdir().unwrap();
    let (mc, srv, history) = (
        tmp.path().join("mc"),
        tmp.path().join("srv"),
        tmp.path().join("history"),
    );
    put(&mc, "saves/solo/level.dat", LEVEL);
    put(&srv, "world/level.dat", b"existing");
    symlink("elsewhere", mc.join("saves/solo/region")).unwrap();
    let target = preview_world_transfer(&srv, &history).unwrap().target;
    assert!(transfer_world_to_server(&mc, "solo", &srv, &history, &target).is_err());
    assert_eq!(fs::read(srv.join("world/level.dat")).unwrap(), b"existing");
    assert!(!history.exists());
}
