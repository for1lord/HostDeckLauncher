use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    Microsoft,
    Offline,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub kind: AccountKind,
    pub username: String,
    pub uuid: String,
    // Accept old accounts.json records for migration. Never serialize live credentials.
    #[serde(skip_serializing)]
    pub access_token: Option<String>,
    #[serde(skip_serializing)]
    pub refresh_token: Option<String>,
    #[serde(skip)]
    pub(crate) protected_session: Option<String>,
    pub expires_at: Option<i64>,
    pub skin_url: Option<String>,
    pub skin_variant: String, // "classic" | "slim"
    #[serde(default)]
    pub auth_client_id: Option<String>,
    pub active: bool,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LoaderKind {
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
}

impl Default for LoaderKind {
    fn default() -> Self {
        Self::Fabric
    }
}

impl LoaderKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Fabric => "fabric",
            Self::Quilt => "quilt",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: LoaderKind,
    pub loader_version: Option<String>,
    pub ram_mb: u32,
    pub jvm_args: String,
    pub width: u32,
    pub height: u32,
    pub cpu_limit: u32,
    pub java_path: Option<String>,
    pub companion_server_id: Option<u32>,
    /// Origin of a read-only pack snapshot, never a destination for companion sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<u32>,
    pub companion_mod_enabled: bool,
    pub status: String, // "stopped" | "preparing" | "running"
    pub last_played: Option<i64>,
    pub play_time_sec: u64,
    pub icon: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum CatalogProvider {
    Modrinth,
    CurseForge,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    #[serde(default)]
    pub version_pinned: bool,
    pub file: String,
    pub size_bytes: u64,
    pub enabled: bool,
    pub sha1: Option<String>,
    pub source: Option<CatalogProvider>,
    pub project_id: Option<String>,
    pub slug: Option<String>,
    pub title: Option<String>,
    pub version_id: Option<String>,
    pub version_number: Option<String>,
    pub server_side: Option<String>,
    pub client_side: Option<String>,
    #[serde(default)]
    pub icon_data: Option<String>,
    #[serde(default)]
    pub side_override: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DimensionKind {
    Overworld,
    Nether,
    End,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerWorldDimension {
    pub kind: DimensionKind,
    pub folder: String,
    pub path: String,
    pub size_mb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfo {
    // Source-local save key; a dimensions-only group need not have this physical folder.
    pub folder: String,
    pub name: String,
    pub game_mode: String,
    pub hardcore: bool,
    pub version_name: Option<String>,
    // A 64-bit Minecraft seed must cross the WebView JSON boundary losslessly.
    pub seed: Option<String>,
    pub last_played: Option<i64>,
    pub size_mb: f64,
    pub icon_base64: Option<String>,
    #[serde(default)]
    pub custom_icon: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default)]
    pub source_kind: String,
    #[serde(default)]
    pub source_id: String,
    #[serde(default)]
    pub source_name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<ServerWorldDimension>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuLimitApplied {
    pub limit: u32,
    pub how: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuLimitCheck {
    pub ok: bool,
    pub limit: u32,
    pub how: String,
    pub peak: Option<f64>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupItem {
    pub file: String,
    pub size_mb: f64,
    pub mtime: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerBackups {
    pub mode: String, // "off" | "daily" | "weekly"
    pub count: usize,
    pub keep: usize,
    pub size_mb: f64,
    pub last: String,
    pub items: Vec<BackupItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerEntry {
    pub id: u32,
    pub name: String,
    pub core: String, // "Paper" | "Purpur" | "Vanilla" | "Fabric" | "NeoForge" | "Forge"
    pub mc_version: String,
    pub loader_version: Option<String>,
    pub port: u16,
    pub ram_gb: f64,
    pub max_players: u32,
    pub seed: String,
    pub cpu_limit: u32,
    pub status: String, // "stopped" | "running"
    pub cpu: f64,
    pub ram_use_gb: f64,
    pub disk_gb: f64,
    pub ping_ms: Option<u32>,
    pub uptime_sec: u64,
    pub linked_instance_id: Option<String>,
    pub command: Vec<String>,
    pub sw: HashMap<String, bool>,
    pub backups: ServerBackups,
    pub cpu_limit_applied: Option<CpuLimitApplied>,
    pub cpu_limit_check: Option<CpuLimitCheck>,
    #[serde(default)]
    pub jvm_args: String,
    #[serde(default)]
    pub java_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quick_commands: Vec<String>,
}

/// Fields edited on the Overview tab. Neither the installed core nor Minecraft
/// properties may be overwritten by an old launcher resource draft.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerResources {
    pub id: u32,
    pub name: String,
    pub ram_gb: f64,
    pub cpu_limit: u32,
    #[serde(default)]
    pub jvm_args: String,
    // None preserves the setting for older callers; an empty string resets it.
    #[serde(default)]
    pub java_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaRuntime {
    pub major: u32,
    pub path: String,
    pub label: String,
    pub managed: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSettings {
    pub ui_scale: u32,
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
    pub hide_on_game_launch: bool,
    pub default_ram_mb: u32,
    pub default_cpu_limit: u32,
    pub custom_ms_client_id: String,
    pub playit_enabled: bool,
    pub zerotier_enabled: bool,
    pub companion_ipc_port: u16,
    #[serde(default = "default_true")]
    pub show_tooltips: bool,
    #[serde(default)]
    pub auto_update_mods: bool,
    #[serde(default = "default_true")]
    pub repair_client_pack_mods: bool,
    #[serde(default)]
    pub curseforge_api_key: String,
    #[serde(default)]
    pub side_panel_collapsed: bool,
}

impl Default for LauncherSettings {
    fn default() -> Self {
        Self {
            ui_scale: 100,
            minimize_to_tray: false,
            close_to_tray: true,
            hide_on_game_launch: false,
            default_ram_mb: 4096,
            default_cpu_limit: 80,
            custom_ms_client_id: String::new(),
            playit_enabled: false,
            zerotier_enabled: false,
            companion_ipc_port: 29485,
            show_tooltips: true,
            auto_update_mods: false,
            repair_client_pack_mods: true,
            curseforge_api_key: String::new(),
            side_panel_collapsed: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub task_id: String,
    pub label: String,
    pub current: u64,
    pub total: u64,
    pub pct: u32,
    pub done: bool,
    pub error: Option<String>,
}
