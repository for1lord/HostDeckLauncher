use crate::core::mc_meta::{download_bounded, FileProgress};
use serde::Serialize;
use std::path::Path;
use tauri::ipc::{Channel, JavaScriptChannelId};
use tauri::Webview;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum CatalogTransfer {
    File {
        file: String,
        #[serde(flatten)]
        progress: FileProgress,
    },
    Dependency { project: String },
    Importing,
    PackFiles { processed: u64, total: u64 },
}

// Per invocation, never a global event: simultaneous auto-updates and local
// imports must not report bytes/files against the user's catalog selection.
#[derive(Default)]
pub struct CatalogProgress(Option<Channel<CatalogTransfer>>);

impl CatalogProgress {
    pub fn new(webview: Webview, id: Option<JavaScriptChannelId>) -> Self {
        Self(id.map(|id| id.channel_on(webview)))
    }

    fn send(&self, event: CatalogTransfer) {
        if let Some(channel) = &self.0 {
            // A closed view must not abort a disk installation.
            let _ = channel.send(event);
        }
    }

    pub fn dependency(&self, project: &str) {
        self.send(CatalogTransfer::Dependency { project: project.to_owned() });
    }

    pub fn importing(&self) {
        self.send(CatalogTransfer::Importing);
    }

    pub fn pack_files(&self, processed: u64, total: u64) {
        if total != 0 && (total <= 20 || processed <= 1 || processed % 5 == 0 || processed == total) {
            self.send(CatalogTransfer::PackFiles { processed, total });
        }
    }

    pub async fn download(
        &self,
        client: &reqwest::Client,
        url: &str,
        dest: &Path,
        sha1: Option<&str>,
    ) -> Result<(), String> {
        self.download_limited(client, url, dest, sha1, u64::MAX).await
    }

    pub async fn download_limited(&self, client: &reqwest::Client, url: &str, dest: &Path, sha1: Option<&str>, limit: u64) -> Result<(), String> {
        let name = dest.file_name().unwrap_or_default().to_string_lossy();
        download_bounded(client, url, dest, sha1, limit, |progress| {
            if let Some(channel) = &self.0 {
                let _ = channel.send(CatalogTransfer::File { file: name.to_string(), progress });
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn channel_payload_distinguishes_unknown_bytes_from_a_manifest_file_count() {
        let file = CatalogTransfer::File {
            file: "dep.jar".into(),
            progress: FileProgress::Downloading { received: 12, total: None },
        };
        assert_eq!(to_value(file).unwrap(), json!({
            "kind": "file", "stage": "downloading", "file": "dep.jar", "received": 12, "total": null
        }));
        assert_eq!(to_value(CatalogTransfer::PackFiles { processed: 2, total: 5 }).unwrap(),
            json!({ "kind": "packFiles", "processed": 2, "total": 5 }));
    }
}
