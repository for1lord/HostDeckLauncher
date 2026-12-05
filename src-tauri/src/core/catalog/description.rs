use crate::models::CatalogProvider;
use serde_json::Value;

/// Untracked pack files can only be identified by the exact bytes installed.
pub(super) fn modrinth_version_file_path(sha1: &str) -> Result<String, String> {
    if sha1.len() != 40 || !sha1.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Некорректный SHA-1 файла".into());
    }
    Ok(format!(
        "/version_file/{}?algorithm=sha1",
        sha1.to_ascii_lowercase()
    ))
}

impl CatalogProvider {
    /// Search hits carry a stable project ID on both services. Never accept an
    /// arbitrary URL (especially on the authenticated CurseForge request).
    pub(super) fn description_path(self, id: &str) -> Result<String, String> {
        match self {
            Self::Modrinth if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()) => {
                Ok(format!("/project/{id}"))
            }
            Self::CurseForge => {
                let id = id
                    .parse::<u32>()
                    .ok()
                    .filter(|id| *id != 0)
                    .ok_or("Некорректный ID проекта CurseForge")?;
                Ok(format!("/mods/{id}/description"))
            }
            _ => Err("Некорректный ID проекта Modrinth".into()),
        }
    }

    pub(super) fn description_body(self, mut response: Value) -> Result<String, String> {
        let field = match self {
            Self::Modrinth => "body", // full Markdown, not the short `description` in search
            Self::CurseForge => "data", // HTML from the description endpoint
        };
        match response.get_mut(field).map(Value::take) {
            Some(Value::String(body)) => Ok(body),
            _ => Err(format!("{self:?}: в ответе нет поля с описанием проекта")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CatalogProvider::*;
    use serde_json::json;

    #[test]
    fn only_exact_sha1_hashes_can_address_a_modrinth_version_file() {
        let hash = "ABCDEF0123456789ABCDEF0123456789ABCDEF01";
        assert_eq!(
            super::modrinth_version_file_path(hash).unwrap(),
            format!("/version_file/{}?algorithm=sha1", hash.to_lowercase())
        );
        for invalid in [
            "",
            "abcdef",
            "some.jar",
            &"x".repeat(40),
            &format!("{hash}/other"),
        ] {
            assert!(super::modrinth_version_file_path(invalid).is_err());
        }
    }

    #[test]
    fn description_endpoints_use_the_provider_id_not_a_url_or_content_type() {
        assert_eq!(
            serde_json::from_value::<super::CatalogProvider>(json!("curseforge")).unwrap(),
            CurseForge
        );
        assert_eq!(
            serde_json::from_value::<super::CatalogProvider>(json!("modrinth")).unwrap(),
            Modrinth
        );
        assert_eq!(Modrinth.description_path("A1b2").unwrap(), "/project/A1b2");
        assert_eq!(
            CurseForge.description_path("421").unwrap(),
            "/mods/421/description"
        );
        for id in ["", "some/path", "https://example.org"] {
            assert!(Modrinth.description_path(id).is_err());
            assert!(CurseForge.description_path(id).is_err());
        }
        assert!(CurseForge.description_path("A1b2").is_err());
    }

    #[test]
    fn reads_the_full_body_and_distinguishes_absent_text_from_an_invalid_response() {
        assert_eq!(
            Modrinth
                .description_body(json!({"description":"Summary","body":"## Full"}))
                .unwrap(),
            "## Full"
        );
        assert_eq!(
            CurseForge
                .description_body(json!({"data":"<p>Full</p>"}))
                .unwrap(),
            "<p>Full</p>"
        );
        assert_eq!(Modrinth.description_body(json!({"body":""})).unwrap(), "");
        assert!(CurseForge.description_body(json!({"data":{}})).is_err());
        assert!(Modrinth
            .description_body(json!({"description":"Summary"}))
            .is_err());
    }
}
