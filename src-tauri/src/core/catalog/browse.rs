use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub(super) const MINECRAFT_GAME_ID: &str = "432";

/// Opaque search value (Modrinth tag name or CurseForge category ID), separate
/// from the name and optional display group.
#[derive(Debug, Serialize, PartialEq)]
pub struct CatalogCategory {
    pub id: String,
    pub name: String,
    pub group: Option<String>,
}

pub(super) fn modrinth_categories(
    body: &Value,
    project_type: &str,
) -> Result<Vec<CatalogCategory>, String> {
    let tags = body
        .as_array()
        .ok_or("Modrinth: не получен список категорий")?;
    let mut seen = HashSet::new();
    Ok(tags
        .iter()
        .filter_map(|tag| {
            // Modrinth's browse UI shares mod themes with plugins and datapacks;
            // also include any tags explicitly assigned to those project types.
            let kind = tag["project_type"].as_str()?;
            if kind != project_type && !(kind == "mod" && matches!(project_type, "plugin" | "datapack"))
            {
                return None;
            }
            let name = tag["name"].as_str()?.trim();
            if name.is_empty() || !seen.insert(name) {
                return None;
            }
            Some(CatalogCategory {
                id: name.into(),
                name: name.into(),
                group: tag["header"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            })
        })
        .collect())
}

pub(super) fn curseforge_categories(
    body: &Value,
    class_id: u32,
) -> Result<Vec<CatalogCategory>, String> {
    let tags = body["data"]
        .as_array()
        .ok_or("CurseForge: не получен список категорий")?;
    let mut seen = HashSet::new();
    let topics: Vec<_> = tags
        .iter()
        .filter_map(|tag| {
            let id = tag["id"].as_u64()?;
            let name = tag["name"].as_str()?.trim();
            if id == 0
                || id == u64::from(class_id)
                || name.is_empty()
                || tag["isClass"].as_bool() == Some(true)
                || tag["classId"]
                    .as_u64()
                    .is_some_and(|n| n != u64::from(class_id))
                || !seen.insert(id)
            {
                return None;
            }
            Some((id, name, tag["parentCategoryId"].as_u64()))
        })
        .collect();
    // Both a parent and its children are selectable. Keep newly added topics
    // even if this response lacks their parent.
    let names: HashMap<_, _> = topics.iter().map(|(id, name, _)| (*id, *name)).collect();
    Ok(topics
        .into_iter()
        .map(|(id, name, parent)| CatalogCategory {
            id: id.to_string(),
            name: name.into(),
            group: parent.and_then(|p| names.get(&p).map(|s| (*s).into())),
        })
        .collect())
}

pub(super) fn cf_class_id(project_type: &str) -> u32 {
    match project_type {
        "plugin" => 5,
        "resourcepack" => 12,
        "modpack" => 4471,
        "shader" => 6552,
        "datapack" => 6945,
        _ => 6, // mods
    }
}

pub(super) fn cf_loader_type(loader: Option<&str>) -> Option<u32> {
    match loader.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("forge") => Some(1),
        Some("fabric") => Some(4),
        Some("quilt") => Some(5),
        Some("neoforge") => Some(6),
        _ => None,
    }
}

pub struct CatalogQuery<'a> {
    pub text: &'a str,
    pub project_type: &'a str,
    pub loader: Option<&'a str>,
    pub mc_version: Option<&'a str>,
    pub category: Option<&'a str>,
    pub sort: &'a str,
    pub server_only: bool,
    pub limit: usize,
    pub offset: usize,
}

type Params = Vec<(&'static str, String)>;

impl CatalogQuery<'_> {
    pub(super) fn modrinth_params(&self) -> Params {
        // Separate facet groups are ANDed. Only the two server-side values
        // are alternatives; the theme must never be ORed with a loader.
        let mut facets = vec![vec![format!("project_type:{}", self.project_type)]];
        if matches!(self.project_type, "mod" | "plugin" | "modpack") {
            if let Some(l) = self
                .loader
                .filter(|s| !s.trim().is_empty() && *s != "vanilla")
            {
                facets.push(vec![format!("categories:{}", l.to_lowercase())]);
            }
        }
        if self.project_type == "mod" && self.server_only {
            facets.push(vec![
                "server_side:required".into(),
                "server_side:optional".into(),
            ]);
        }
        if let Some(v) = self.mc_version.filter(|v| !v.is_empty()) {
            facets.push(vec![format!("versions:{v}")]);
        }
        if let Some(c) = self.category.filter(|c| !c.is_empty()) {
            facets.push(vec![format!("categories:{c}")]);
        }
        let index = match self.sort {
            "downloads" | "follows" | "newest" | "updated" => self.sort,
            _ => "relevance",
        };
        vec![
            ("query", self.text.trim().into()),
            ("facets", serde_json::json!(facets).to_string()),
            ("index", index.into()),
            ("limit", self.limit.clamp(1, 60).to_string()),
            ("offset", self.offset.to_string()),
        ]
    }

    pub(super) fn curseforge_params(&self) -> Result<Params, String> {
        let sort_field = match self.sort {
            "downloads" => "6",
            "updated" => "3",
            "newest" => "11",
            _ => "2",
        };
        let index = self.offset.min(9_999);
        let size = self.limit.clamp(1, 50).min(10_000 - index);
        let mut params = vec![
            ("gameId", MINECRAFT_GAME_ID.into()),
            ("classId", cf_class_id(self.project_type).to_string()),
            ("sortField", sort_field.into()),
            ("sortOrder", "desc".into()),
            ("pageSize", size.to_string()),
            ("index", index.to_string()),
        ];
        if let Some(c) = self.category.map(str::trim).filter(|s| !s.is_empty()) {
            let id = c
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("Некорректный ID категории CurseForge")?;
            params.push(("categoryId", id.to_string()));
        }
        if !self.text.trim().is_empty() {
            params.push(("searchFilter", self.text.trim().into()));
        }
        if let Some(v) = self.mc_version.map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("gameVersion", v.into()));
        }
        if matches!(self.project_type, "mod" | "modpack") {
            if let Some(l) = cf_loader_type(self.loader) {
                params.push(("modLoaderType", l.to_string()));
            }
        }
        Ok(params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn modrinth_uses_provider_groups_and_shares_mod_themes_with_plugins_and_datapacks() {
        let tags = json!([
            {"project_type":"shader","name":"new-renderer","header":"features"},
            {"project_type":"mod","name":"optimization"},
            {"project_type":"shader","name":"new-renderer","header":"features"},
            {"project_type":"plugin","name":"economy"}, {"project_type":"datapack","name":"adventure"}
        ]);
        let shaders = modrinth_categories(&tags, "shader").unwrap();
        assert_eq!(shaders.len(), 1);
        assert_eq!(shaders[0].id, "new-renderer");
        assert_eq!(shaders[0].group.as_deref(), Some("features"));
        let ids = |pt| {
            modrinth_categories(&tags, pt)
                .unwrap()
                .into_iter()
                .map(|t| t.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("plugin"), ["optimization", "economy"]);
        assert_eq!(ids("datapack"), ["optimization", "adventure"]);
        assert_eq!(ids("mod"), ["optimization"]);
        assert!(ids("resourcepack").is_empty());
        assert!(modrinth_categories(&json!({}), "mod").is_err());
    }

    #[test]
    fn curseforge_keeps_nested_and_unfamiliar_ids_but_not_classes_or_duplicates() {
        let body = json!({"data":[
            {"id":6,"name":"Mods","isClass":true}, {"id":12,"name":"Resource Packs","isClass":true},
            {"id":400,"classId":6,"name":"Technology","parentCategoryId":6},
            {"id":500,"classId":6,"name":"Energy","parentCategoryId":400},
            {"id":500,"name":"duplicate"}, {"id":800,"classId":12,"name":"Textures"},
            {"id":600,"name":"New Topic","parentCategoryId":999}
        ]});
        let found = curseforge_categories(&body, 6).unwrap();
        assert_eq!(
            found.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["400", "500", "600"]
        );
        assert_eq!(found[1].group.as_deref(), Some("Technology"));
        assert!(found[2].group.is_none());
        assert!(curseforge_categories(&json!({}), 6).is_err());
    }

    fn query() -> CatalogQuery<'static> {
        CatalogQuery {
            text: " test ",
            project_type: "mod",
            loader: Some("fabric"),
            mc_version: Some("1.21"),
            category: Some("magic"),
            sort: "downloads",
            server_only: true,
            offset: 12,
            limit: 12,
        }
    }

    #[test]
    fn modrinth_sends_one_theme_in_addition_to_all_compatibility_filters() {
        let params: HashMap<_, _> = query().modrinth_params().into_iter().collect();
        assert_eq!(params["query"], "test");
        assert_eq!(params["offset"], "12");
        assert_eq!(params["limit"], "12");
        assert_eq!(
            serde_json::from_str::<Value>(&params["facets"]).unwrap(),
            json!([
                ["project_type:mod"],
                ["categories:fabric"],
                ["server_side:required", "server_side:optional"],
                ["versions:1.21"],
                ["categories:magic"]
            ])
        );
    }

    #[test]
    fn curseforge_combines_numeric_theme_class_text_sort_loader_version_and_page() {
        for (pt, class) in [
            ("mod", 6),
            ("plugin", 5),
            ("modpack", 4471),
            ("shader", 6552),
            ("datapack", 6945),
            ("resourcepack", 12),
        ] {
            let q = CatalogQuery {
                category: Some("500"),
                project_type: pt,
                limit: 48,
                offset: 9984,
                ..query()
            };
            let params: HashMap<_, _> = q.curseforge_params().unwrap().into_iter().collect();
            assert_eq!(params["classId"], class.to_string());
            assert_eq!(params["categoryId"], "500");
            assert_eq!(params["gameId"], "432");
            assert_eq!(params["searchFilter"], "test");
            assert_eq!(params["gameVersion"], "1.21");
            assert_eq!(params["sortField"], "6");
            assert_eq!(
                params.get("modLoaderType").map(String::as_str),
                matches!(pt, "mod" | "modpack").then_some("4")
            );
            assert_eq!(params["pageSize"], "16");
            assert_eq!(params["index"], "9984");
        }
        assert!(query().curseforge_params().is_err()); // never send a Modrinth slug to CurseForge
        let q = CatalogQuery {
            category: None,
            ..query()
        };
        assert!(!q
            .curseforge_params()
            .unwrap()
            .iter()
            .any(|(k, _)| *k == "categoryId"));
    }
}
