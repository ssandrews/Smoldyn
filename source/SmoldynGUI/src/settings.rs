//! Choices that last between sessions, saved as JSON in the user's
//! configuration folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Most files in the Recent menu.
pub const MAX_RECENT: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    /// Whether the log shows Smoldyn's verbose output.
    pub show_details: bool,
    /// Whether the plot's count axis is logarithmic.
    pub log_counts: bool,
    /// Whether the window shows the model editor.
    pub show_model: bool,
    /// Most time steps per second while running; `None` is full speed.
    pub speed: Option<f64>,
    /// Recently opened configuration files, newest first.
    pub recent: Vec<PathBuf>,
    /// Where examples are copied to before opening, so their output files
    /// don't go into the Smoldyn source tree.
    pub examples_copy: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Settings { Settings { dark: true, show_details: false, log_counts: false, show_model: true, speed: None, recent: Vec::new(), examples_copy: None } }
}

impl Settings {
    /// The settings file in the user's configuration folder, if there is one.
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("org", "Smoldyn", "Smoldyn GUI").map(|d| d.config_dir().join("settings.json"))
    }

    /// Reads settings, or returns the defaults if the file is missing or unreadable.
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }

    /// Puts `path` first in the recent files.
    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }

    /// The folder examples are copied to: the chosen one, or "Smoldyn
    /// Examples" in the user's Documents folder.
    pub fn examples_copy_folder(&self) -> Option<PathBuf> {
        self.examples_copy.clone().or_else(|| {
            let user = directories::UserDirs::new()?;
            let documents = user.document_dir().map(Path::to_path_buf).unwrap_or_else(|| user.home_dir().to_path_buf());
            Some(documents.join("Smoldyn Examples"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_RECENT, Settings};
    use std::path::PathBuf;

    #[test]
    fn saves_loads_and_tolerates_old_or_bad_files() {
        let dir = std::env::temp_dir().join(format!("smoldyn-gui-settings-{}", std::process::id()));
        let path = dir.join("nested").join("settings.json");
        let mut s = Settings { dark: false, ..Settings::default() };
        s.add_recent(&PathBuf::from("/a.txt"));
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        std::fs::write(&path, r#"{"dark": false, "unknown": 1}"#).unwrap();
        assert_eq!(Settings::load(&path), Settings { dark: false, ..Settings::default() }, "missing fields take defaults");
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_files_are_newest_first_without_repeats() {
        let mut s = Settings::default();
        for i in 0..15 {
            s.add_recent(&PathBuf::from(format!("/{i}.txt")));
        }
        s.add_recent(&PathBuf::from("/10.txt"));
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], PathBuf::from("/10.txt"));
        assert_eq!(s.recent[1], PathBuf::from("/14.txt"));
        assert_eq!(s.recent.iter().filter(|p| p.as_path() == std::path::Path::new("/10.txt")).count(), 1);
    }
}
