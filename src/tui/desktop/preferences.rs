use crate::config::Home;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

const FILE: &str = "config/desktop.toml";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    #[default]
    Standard,
    Compact,
    Overlay,
}

impl Mode {
    pub fn index(self) -> usize {
        match self {
            Self::Standard => 0,
            Self::Compact => 1,
            Self::Overlay => 2,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Compact => "Compact",
            Self::Overlay => "Overlay",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum BackgroundEffect {
    #[default]
    Clear,
    Glass,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Profile {
    pub x: i32,
    pub y: i32,
    pub positioned: bool,
    // Sizes are DIPs. The position is a point in the physical desktop.
    pub width: i32,
    pub height: i32,
    pub font: i32,
    pub top: bool,
    pub locked: bool,
    pub passive: bool,
    pub no_activate: bool,
    pub whole: u8,
    pub background: u8,
    pub ink: u8,
    pub effect: BackgroundEffect,
    pub compact_fields: u8,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            positioned: false,
            width: 980,
            height: 580,
            font: 12,
            top: false,
            locked: false,
            passive: false,
            no_activate: false,
            whole: 100,
            background: 100,
            ink: 100,
            effect: BackgroundEffect::Clear,
            compact_fields: 0x0f,
        }
    }
}

impl Profile {
    fn normalize(&mut self) {
        self.width = self.width.clamp(300, 2048);
        self.height = self.height.clamp(130, 1400);
        self.font = self.font.clamp(8, 24);
        self.whole = self.whole.clamp(20, 100);
        self.background = self.background.min(100);
        self.ink = self.ink.clamp(20, 100);
        self.compact_fields &= 0x0f;
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub mode: Mode,
    pub profiles: [Profile; 3],
}

impl Default for Preferences {
    fn default() -> Self {
        let compact = Profile {
            width: 565,
            height: 225,
            ..Profile::default()
        };
        Self {
            mode: Mode::Standard,
            profiles: [
                Profile::default(),
                compact,
                Profile {
                    top: true,
                    background: 65,
                    ..compact
                },
            ],
        }
    }
}

impl Preferences {
    pub fn profile(&self) -> Profile {
        self.profiles[self.mode.index()]
    }

    pub fn load(home: &Home) -> Result<Self> {
        let path = home.local(Path::new(FILE))?;
        let mut text = String::new();
        match File::open(path) {
            Ok(file) => {
                file.take(16_385).read_to_string(&mut text)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        }
        anyhow::ensure!(text.len() <= 16_384, "Desktop preferences exceed 16 KiB.");
        let mut result: Self = toml::from_str(&text)
            .map_err(|_| anyhow::anyhow!("Cannot read config/desktop.toml."))?;
        for profile in &mut result.profiles {
            profile.normalize();
        }
        Ok(result)
    }

    pub fn save(&self, home: &Home) -> Result<()> {
        let path = home.local(Path::new(FILE))?;
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        file.write_all(toml::to_string_pretty(self)?.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_survive_restart_without_changing_shared_config() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().into()).unwrap();
        let lock = home.lock("config/desktop.lock").unwrap();
        let cfg = home.init().unwrap();
        let mut prefs = Preferences {
            mode: Mode::Overlay,
            ..Preferences::default()
        };
        prefs.profiles[2].background = 0;
        prefs.profiles[2].x = -1900;
        prefs.save(&home).unwrap();
        let prefs = Preferences::load(&home).unwrap();
        assert_eq!(prefs.mode, Mode::Overlay);
        assert_eq!(prefs.profile().background, 0);
        assert_eq!(prefs.profile().x, -1900);
        assert_eq!(prefs.profiles[0].background, 100);
        assert_eq!(home.read().unwrap(), cfg);
        drop(lock);
    }

    #[test]
    fn legacy_profiles_default_to_clear_without_losing_opacity() {
        let mut profile: Profile =
            toml::from_str("whole = 20\nbackground = 0\nink = 100\n").unwrap();
        profile.normalize();
        assert_eq!(profile.effect, BackgroundEffect::Clear);
        assert_eq!(
            (profile.whole, profile.background, profile.ink),
            (20, 0, 100)
        );
    }

    #[test]
    fn each_profile_preserves_its_effect_and_opacity_across_restart() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().into()).unwrap();
        let _lock = home.lock("config/desktop.lock").unwrap();
        home.init().unwrap();
        let mut prefs = Preferences::default();
        for (profile, (effect, background)) in prefs.profiles.iter_mut().zip([
            (BackgroundEffect::Clear, 0),
            (BackgroundEffect::Glass, 65),
            (BackgroundEffect::Clear, 100),
        ]) {
            profile.effect = effect;
            profile.background = background;
        }
        prefs.save(&home).unwrap();

        let loaded = Preferences::load(&home).unwrap();
        assert_eq!(loaded.profiles[0].effect, BackgroundEffect::Clear);
        assert_eq!(loaded.profiles[1].effect, BackgroundEffect::Glass);
        assert_eq!(loaded.profiles[2].effect, BackgroundEffect::Clear);
        assert_eq!(
            loaded.profiles.map(|profile| profile.background),
            [0, 65, 100]
        );
    }

    #[test]
    fn effect_survives_normalization_and_a_failed_save_attempt() {
        let mut profile: Profile =
            toml::from_str("whole = 0\nbackground = 255\nink = 0\neffect = \"glass\"\n").unwrap();
        profile.normalize();
        assert_eq!(profile.effect, BackgroundEffect::Glass);
        assert_eq!(
            (profile.whole, profile.background, profile.ink),
            (20, 100, 20)
        );

        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().join("not-created")).unwrap();
        let prefs = Preferences {
            profiles: [profile, Profile::default(), Profile::default()],
            ..Preferences::default()
        };
        assert!(prefs.save(&home).is_err());
        assert_eq!(prefs.profiles[0].effect, BackgroundEffect::Glass);
        assert_eq!(prefs.profiles[0].background, 100);
    }
}
