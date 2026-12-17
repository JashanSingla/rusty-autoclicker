use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

fn default_false() -> bool {
    false
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub target_x: i32,
    pub target_y: i32,
    pub interval_minutes: u64,
    pub interval_seconds: u64,
    pub click_count: u32, // 0 = infinite
    pub infinite: bool,
    pub button: MouseButton,
    pub randomize: bool,
    pub random_min_seconds: u64,
    pub random_max_seconds: u64,
    #[serde(default = "default_false")]
    pub visual_flash: bool,
    #[serde(default = "default_false")]
    pub click_sound: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            target_x: 800,
            target_y: 500,
            interval_minutes: 3,
            interval_seconds: 0,
            click_count: 10,
            infinite: false,
            button: MouseButton::Left,
            randomize: false,
            random_min_seconds: 180,
            random_max_seconds: 300,
            visual_flash: false,
            click_sound: false,
        }
    }
}

impl AppConfig {
    pub fn path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("autoclick").join("config.toml"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        toml::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::path() else {
            return Err("Could not determine config directory".to_string());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let text =
            toml::to_string_pretty(self).map_err(|e| format!("Failed to serialize config: {e}"))?;
        fs::write(path, text).map_err(|e| format!("Failed to write config: {e}"))
    }

    pub fn interval_total_seconds(&self) -> u64 {
        self.interval_minutes
            .saturating_mul(60)
            .saturating_add(self.interval_seconds)
    }
}
