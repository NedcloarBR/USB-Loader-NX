use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// `settings.json` in the app's config folder.
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub keys_path: Option<PathBuf>,
    pub language: Option<String>,
    /// Files and folders of the Files tab.
    pub sources: Vec<PathBuf>,
    /// Where conversions are written.
    pub output_dir: Option<PathBuf>,
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            path,
            serde_json::to_string_pretty(self).map_err(std::io::Error::other)?,
        )
    }
}
