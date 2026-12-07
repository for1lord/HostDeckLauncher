//! A console hint is a search term, never a project slug. Resolve only the
//! explicitly chosen project's filtered versions, with no fuzzy mirror fallback
//! or changes to other files in an existing server pack.
use super::{
    cf_version_list, get_curseforge_file, get_curseforge_versions, get_modrinth_versions,
    CatalogInstallReport, CatalogVersion, InstalledModMeta,
};
use crate::core::{catalog_progress::CatalogProgress, mod_repair};
use crate::models::CatalogProvider;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

pub struct Download {
    _dir: TempDir,
    staged: PathBuf,
    meta: InstalledModMeta,
}

fn choose(
    versions: Vec<CatalogVersion>,
    loader: &str,
    mc: &str,
    version: Option<&str>,
) -> Result<CatalogVersion, String> {
    versions
        .into_iter()
        .find(|v| version.is_none_or(|selected| v.id == selected) && compatible(v, loader, mc))
        .ok_or_else(|| format!("Нет выбранной версии для {loader} {mc}"))
}

pub(crate) async fn compatible_versions(
    loader: &str,
    mc: &str,
    source: CatalogProvider,
    key: &str,
    project: &str,
) -> Result<Vec<CatalogVersion>, String> {
    if project.is_empty() || !project.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Некорректный ID проекта".into());
    }
    let versions = match source {
        CatalogProvider::Modrinth => get_modrinth_versions(project, Some(loader), Some(mc)).await?,
        CatalogProvider::CurseForge => {
            cf_version_list(key, project, Some("mod"), Some(loader), Some(mc), true).await?
        }
    };
    Ok(versions
        .into_iter()
        .filter(|v| compatible(v, loader, mc))
        .collect())
}

fn compatible(v: &CatalogVersion, loader: &str, mc: &str) -> bool {
    v.game_versions.iter().any(|v| v == mc)
        && v.loaders.iter().any(|l| l.eq_ignore_ascii_case(loader))
}

pub async fn download(
    loader: &str,
    mc: &str,
    source: CatalogProvider,
    key: &str,
    project: &str,
    version: Option<&str>,
    progress: &CatalogProgress,
) -> Result<Download, String> {
    download_with_limit(loader, mc, source, key, project, version, progress, super::mod_versions::MAX_JAR).await
}

pub(crate) async fn download_with_limit(
    loader: &str, mc: &str, source: CatalogProvider, key: &str, project: &str,
    version: Option<&str>, progress: &CatalogProgress, max_size: u64,
) -> Result<Download, String> {
    let versions = match (source, version) {
        // The single-file endpoint verifies BOTH project ID and file ID; don't
        // download an entire version history a second time for a rollback.
        (CatalogProvider::CurseForge, Some(id)) => {
            vec![get_curseforge_file(key, project, id).await?]
        }
        (CatalogProvider::CurseForge, None) => {
            get_curseforge_versions(key, project, Some("mod"), Some(loader), Some(mc)).await?
        }
        (CatalogProvider::Modrinth, _) => {
            compatible_versions(loader, mc, source, key, project).await?
        }
    };
    let chosen = choose(versions, loader, mc, version)?;
    if chosen.url.is_empty() {
        return Err("Автор не разрешил скачивание этого файла через каталог. Выберите JAR, скачанный со страницы проекта.".into());
    }
    let dir = crate::core::drop_files::private_staging_dir("hostdeck-repair-")?;
    let staged = dir.path().join(mod_repair::jar_name(&chosen.file_name)?);
    let client = reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    progress
        .download_limited(
            &client,
            &chosen.url,
            &staged,
            chosen.sha1.as_deref(),
            max_size,
        )
        .await?;
    let meta = InstalledModMeta {
        source: Some(source),
        project_id: Some(project.to_owned()),
        version_id: Some(chosen.id),
        version_number: Some(chosen.version_number),
        ..Default::default()
    };
    Ok(Download {
        _dir: dir,
        staged,
        meta,
    })
}

impl Download {
    pub(crate) fn staged_path(&self) -> &Path { &self.staged }

    pub(crate) fn replace(
        self,
        t: &super::mod_versions::Target,
        root: &Path,
        automatic: bool,
    ) -> Result<String, String> {
        t.replace(root, &self.staged, Some(&self.meta), automatic)
    }

    pub fn install(
        self,
        root: &Path,
        loader: &str,
        mc: &str,
        id: &str,
    ) -> Result<CatalogInstallReport, String> {
        let name = mod_repair::install(root, &self.staged, loader, mc, id)?;
        let mut report = CatalogInstallReport {
            installed_files: vec![name.clone()],
            ..Default::default()
        };
        report.record_files(root, [(name, self.meta)].into());
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::super::load_content_meta;
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    // Public, fixed Modrinth data only. Run explicitly in the Windows CI job.
    #[tokio::test]
    #[ignore = "requires live Modrinth network access"]
    async fn live_modrinth_sodium_version_has_expected_manifest() {
        let versions = compatible_versions("fabric", "1.20.1", CatalogProvider::Modrinth, "", "AANobbMI").await.unwrap();
        let published = versions.iter().find(|v| v.id == "mhZtY2lR").expect("Sodium 0.5.8 missing");
        assert_eq!(published.version_number, "mc1.20.1-0.5.8");
        let file = download_with_limit("fabric", "1.20.1", CatalogProvider::Modrinth, "", "AANobbMI", Some("mhZtY2lR"),
            &CatalogProgress::default(), 64 * 1024 * 1024).await.unwrap();
        let manifest = mod_repair::jar_identity(file.staged_path(), "fabric", Some("1.20.1")).unwrap();
        assert_eq!(manifest.primary, ["sodium"]);
        assert!(manifest.version.as_deref().unwrap_or("").split('+').next() == Some("0.5.8"));
        let expected_sha = crate::core::fs_ops::sha1_file(file.staged_path()).unwrap();
        assert_eq!(expected_sha, published.sha1.as_ref().unwrap().to_lowercase());

        // Replace an isolated fixture using the same transaction as the launcher;
        // nothing in a real user's profile or server is touched.
        let root = tempfile::tempdir().unwrap();
        let mods = root.path().join("mods"); fs::create_dir(&mods).unwrap();
        let old = mods.join("old-sodium.jar");
        let mut zip = ZipWriter::new(File::create(&old).unwrap());
        zip.start_file("fabric.mod.json", SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"{"id":"sodium","version":"0.5.13","environment":"client"}"#).unwrap();
        zip.finish().unwrap();
        let target = super::super::mod_versions::Target {
            target_kind: super::super::mod_versions::Kind::Instance, target_id: "test".into(),
            loader: "fabric".into(), mc_version: "1.20.1".into(), file: "old-sodium.jar".into(),
            sha1: crate::core::fs_ops::sha1_file(&old).unwrap(),
        };
        let installed = file.replace(&target, root.path(), false).unwrap();
        assert!(!old.exists());
        assert_eq!(crate::core::fs_ops::sha1_file(&mods.join(&installed)).unwrap(), expected_sha);
        let meta = load_content_meta(root.path());
        let record = meta.get(&installed).unwrap();
        assert!(record.version_pinned);
        assert_eq!(record.project_id.as_deref(), Some("AANobbMI"));
        assert_eq!(record.version_id.as_deref(), Some("mhZtY2lR"));
    }

    #[test]
    fn selected_version_must_still_be_available_for_this_loader_and_minecraft() {
        let versions = || {
            [
                ("new", "fabric", "1.21"),
                ("wrong", "forge", "1.20.1"),
                ("compatible", "fabric", "1.20.1"),
            ]
            .map(|(id, l, mc)| CatalogVersion {
                id: id.into(),
                name: id.into(),
                version_number: "1".into(),
                loaders: vec![l.into()],
                game_versions: vec![mc.into()],
                file_name: "mod.jar".into(),
                url: String::new(),
                sha1: None,
                dependencies: vec![],
            })
            .to_vec()
        };
        assert_eq!(
            choose(versions(), "fabric", "1.20.1", None).unwrap().id,
            "compatible"
        );
        for vid in ["wrong", "new", "deleted"] {
            assert!(choose(versions(), "fabric", "1.20.1", Some(vid)).is_err());
        }
    }

    #[test]
    fn reject_wrong_catalog_result_before_installing_or_tracking_and_keep_chosen_project_id() {
        let root = tempfile::tempdir().unwrap();
        let staged = |id: &str| {
            let dir = tempfile::tempdir().unwrap();
            let staged = dir.path().join("ChosenProject.jar");
            let mut zip = ZipWriter::new(File::create(&staged).unwrap());
            zip.start_file("fabric.mod.json", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                serde_json::json!({ "id":id, "version":"1" })
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
            zip.finish().unwrap();
            Download {
                _dir: dir,
                staged,
                meta: InstalledModMeta {
                    source: Some(CatalogProvider::Modrinth),
                    project_id: Some("Chosen42".into()),
                    ..Default::default()
                },
            }
        };
        assert!(staged("other")
            .install(root.path(), "fabric", "1.20.1", "ftbquests")
            .is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        let res = staged("ftbquests")
            .install(root.path(), "fabric", "1.20.1", "ftbquests")
            .unwrap();
        assert_eq!(res.installed_files, ["ChosenProject.jar"]);
        assert!(res.skipped_warnings.is_empty());
        assert_eq!(
            load_content_meta(root.path())["ChosenProject.jar"]
                .project_id
                .as_deref(),
            Some("Chosen42")
        );
    }
}
