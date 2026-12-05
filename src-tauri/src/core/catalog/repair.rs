//! A console hint is a search term, never a project slug. Resolve only the
//! explicitly chosen project's filtered versions, with no fuzzy mirror fallback
//! or changes to other files in an existing server pack.
use super::{
    get_curseforge_versions, get_modrinth_versions, load_content_meta, write_content_meta,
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
        .find(|v| {
            version.is_none_or(|selected| v.id == selected)
                && v.game_versions.iter().any(|v| v == mc)
                && v.loaders.iter().any(|l| l.eq_ignore_ascii_case(loader))
        })
        .ok_or_else(|| format!("Нет выбранной версии для {loader} {mc}"))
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
    if project.is_empty() || !project.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Некорректный ID проекта".into());
    }
    let versions = match source {
        CatalogProvider::Modrinth => get_modrinth_versions(project, Some(loader), Some(mc)).await?,
        CatalogProvider::CurseForge => {
            get_curseforge_versions(key, project, Some("mod"), Some(loader), Some(mc)).await?
        }
    };
    let chosen = choose(versions, loader, mc, version)?;
    if chosen.url.is_empty() {
        return Err("Автор не разрешил скачивание этого файла через каталог. Скачайте .jar со страницы проекта и перетащите на подсказку в консоли.".into());
    }
    let dir = crate::core::drop_files::private_staging_dir("hostdeck-repair-")?;
    let staged = dir.path().join(mod_repair::jar_name(&chosen.file_name)?);
    let client = reqwest::Client::builder()
        .user_agent(concat!("HostDeckLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    progress
        .download(&client, &chosen.url, &staged, chosen.sha1.as_deref())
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
    pub fn install(
        self,
        root: &Path,
        loader: &str,
        mc: &str,
        id: &str,
    ) -> Result<CatalogInstallReport, String> {
        let name = mod_repair::install(root, &self.staged, loader, mc, id)?;
        let mut entries = load_content_meta(root);
        entries.insert(name.clone(), self.meta);
        let skipped_warnings = write_content_meta(root, &entries)
            .err()
            .map(|e| format!("Мод добавлен, но не удалось записать его источник: {e}"))
            .into_iter()
            .collect();
        Ok(CatalogInstallReport {
            installed_files: vec![name],
            skipped_warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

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
