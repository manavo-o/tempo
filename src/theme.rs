use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ffi",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
pub enum Theme {
    Light,
    Dark,
    HighContrast,
    Custom,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::Light, Self::Dark, Self::HighContrast, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::HighContrast => "High contrast",
            Self::Custom => "Custom",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::HighContrast => "high-contrast",
            Self::Custom => "custom",
        }
    }

    pub fn load(folder: &Path) -> (Self, Palette) {
        let saved = fs::read_to_string(folder.join("theme")).unwrap_or_default();
        let choice = Self::ALL
            .into_iter()
            .find(|theme| theme.key() == saved.trim())
            .unwrap_or(Self::Light);
        choice
            .palette(folder)
            .map(|palette| (choice, palette))
            .unwrap_or((Self::Light, Palette::LIGHT))
    }

    pub fn apply(self, folder: &Path) -> Result<Palette> {
        let palette = self.palette(folder)?;
        fs::create_dir_all(folder)?;
        let temporary = tempfile::NamedTempFile::new_in(folder)?;
        fs::write(temporary.path(), self.key())?;
        temporary.persist(folder.join("theme"))?;
        Ok(palette)
    }

    fn palette(self, folder: &Path) -> Result<Palette> {
        match self {
            Self::Light => Ok(Palette::LIGHT),
            Self::Dark => Ok(Palette::DARK),
            Self::HighContrast => Ok(Palette::CONTRAST),
            Self::Custom => {
                let path = folder.join("theme.json");
                let file =
                    fs::File::open(&path).with_context(|| format!("Open {}", path.display()))?;
                let document = serde_json::from_reader(file).context("Invalid theme JSON")?;
                Palette::custom(document)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(serde::Serialize, serde::Deserialize))]
pub struct Palette {
    pub window: u32,
    pub toolbar: u32,
    pub surface: u32,
    pub alternate: u32,
    pub hover: u32,
    pub border: u32,
    pub text: u32,
    pub subdued: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub selected: u32,
    pub new: u32,
    pub learning: u32,
    pub due: u32,
    pub dark: bool,
    pub high_contrast: bool,
}

impl Palette {
    pub const LIGHT: Self = Self {
        window: 0xf5f5f7,
        toolbar: 0xffffff,
        surface: 0xffffff,
        alternate: 0xe5e5ea,
        hover: 0xe5e5ea,
        border: 0xd1d1d6,
        text: 0x1d1d1f,
        subdued: 0x6e6e73,
        accent: 0x007aff,
        on_accent: 0xffffff,
        selected: 0xd6e8ff,
        new: 0x007aff,
        learning: 0xff3b30,
        due: 0x34c759,
        dark: false,
        high_contrast: false,
    };

    pub const DARK: Self = Self {
        window: 0x1c1c1e,
        toolbar: 0x2c2c2e,
        surface: 0x2c2c2e,
        alternate: 0x3a3a3c,
        hover: 0x3a3a3c,
        border: 0x48484a,
        text: 0xffffff,
        subdued: 0x98989d,
        accent: 0x0a84ff,
        on_accent: 0xffffff,
        selected: 0x1c3a5e,
        new: 0x0a84ff,
        learning: 0xff453a,
        due: 0x30d158,
        dark: true,
        high_contrast: false,
    };

    pub const CONTRAST: Self = Self {
        window: 0xffffff,
        toolbar: 0xffffff,
        surface: 0xffffff,
        alternate: 0xf1f1f1,
        hover: 0xe4e4e4,
        border: 0x313131,
        text: 0x000000,
        subdued: 0x242424,
        accent: 0x003b76,
        on_accent: 0xffffff,
        selected: 0xcadeff,
        new: 0x00438e,
        learning: 0x8f0000,
        due: 0x194d00,
        dark: false,
        high_contrast: true,
    };

    /// Extracts `(r, g, b)` bytes from `self.surface`.
    pub fn surface_rgb(self) -> (u8, u8, u8) {
        hex_to_rgb(self.surface)
    }

    /// Extracts `(r, g, b)` bytes from `self.window`.
    #[allow(dead_code)]
    pub fn window_rgb(self) -> (u8, u8, u8) {
        hex_to_rgb(self.window)
    }

    fn custom(value: Value) -> Result<Self> {
        let mut palette = match value.get("base").and_then(Value::as_str) {
            Some("dark") => Self::DARK,
            Some("high-contrast") => Self::CONTRAST,
            Some("light") | None => Self::LIGHT,
            Some(_) => bail!("Theme base must be light, dark, or high-contrast."),
        };
        let object = value.as_object().context("Theme must be a JSON object.")?;
        for (key, value) in object {
            let color = match key.as_str() {
                "base" => continue,
                "window" => &mut palette.window,
                "toolbar" => &mut palette.toolbar,
                "surface" => &mut palette.surface,
                "alternate" => &mut palette.alternate,
                "hover" => &mut palette.hover,
                "border" => &mut palette.border,
                "text" => &mut palette.text,
                "subdued" => &mut palette.subdued,
                "accent" => &mut palette.accent,
                "on_accent" => &mut palette.on_accent,
                "selected" => &mut palette.selected,
                "new" => &mut palette.new,
                "learning" => &mut palette.learning,
                "due" => &mut palette.due,
                _ => bail!("Unknown theme color {key}."),
            };
            let hex = value
                .as_str()
                .and_then(|hex| hex.strip_prefix('#'))
                .filter(|hex| hex.len() == 6)
                .with_context(|| format!("Use #RRGGBB for {key}."))?;
            *color = u32::from_str_radix(hex, 16)
                .with_context(|| format!("Invalid color for {key}."))?;
        }
        Ok(palette)
    }
}

fn hex_to_rgb(hex: u32) -> (u8, u8, u8) {
    (((hex >> 16) & 0xff) as u8, ((hex >> 8) & 0xff) as u8, (hex & 0xff) as u8)
}

#[cfg(all(feature = "desktop", target_os = "macos"))]
mod gpui_ext {
    use super::Palette;
    use gpui::{Global, Hsla, rgb, rgba};

    impl Global for Palette {}

    impl Palette {
        /// Translucent window glass tint derived from `self.window` (opaque in high-contrast mode).
        pub fn window_glass(self) -> Hsla {
            let alpha = if self.high_contrast {
                1.0
            } else if self.dark {
                0.38
            } else {
                0.52
            };
            with_alpha(self.window, alpha)
        }

        /// Translucent surface glass tint derived from `self.surface` (opaque in high-contrast mode).
        pub fn surface_glass(self) -> Hsla {
            let alpha = if self.high_contrast {
                1.0
            } else if self.dark {
                0.76
            } else {
                0.82
            };
            with_alpha(self.surface, alpha)
        }

        /// Translucent grouped card background (opaque in high-contrast mode).
        pub fn card_bg(self) -> Hsla {
            let alpha = if self.high_contrast {
                1.0
            } else if self.dark {
                0.78
            } else {
                0.85
            };
            with_alpha(self.surface, alpha)
        }

        /// Elevated control / popover background (opaque in high-contrast mode).
        pub fn elevated_bg(self) -> Hsla {
            let alpha = if self.high_contrast {
                1.0
            } else if self.dark {
                0.82
            } else {
                0.88
            };
            with_alpha(self.alternate, alpha)
        }

        /// 1px specular hairline border (`rgba(255,255,255,0.12)` dark, `rgba(0,0,0,0.08)` light, solid border in high-contrast).
        pub fn hairline(self) -> Hsla {
            if self.high_contrast {
                rgb(self.border).into()
            } else if self.dark {
                rgba(0xffffff1f).into()
            } else {
                rgba(0x00000014).into()
            }
        }

        /// Subtle 1px top inner highlight for glass cards and capsule controls.
        pub fn inner_highlight(self) -> Hsla {
            if self.high_contrast {
                rgb(self.border).into()
            } else if self.dark {
                rgba(0xffffff1a).into()
            } else {
                rgba(0xffffff99).into()
            }
        }

        /// Capsule / pill resting background.
        pub fn pill_bg(self) -> Hsla {
            if self.high_contrast {
                rgb(self.alternate).into()
            } else if self.dark {
                rgba(0xffffff14).into()
            } else {
                rgba(0x0000000d).into()
            }
        }

        /// Capsule / pill hover background.
        pub fn pill_hover(self) -> Hsla {
            if self.high_contrast {
                rgb(self.hover).into()
            } else if self.dark {
                rgba(0xffffff33).into()
            } else {
                rgba(0x00000024).into()
            }
        }

        /// Active segmented pill fill.
        #[allow(dead_code)]
        pub fn pill_active(self) -> Hsla {
            if self.high_contrast {
                rgb(self.surface).into()
            } else if self.dark {
                rgba(0xffffff29).into()
            } else {
                rgba(0xffffffeb).into()
            }
        }

        /// Soft translucent accent tint for active selections and badges.
        pub fn accent_tint(self) -> Hsla {
            with_alpha(
                self.accent,
                if self.high_contrast {
                    0.24
                } else if self.dark {
                    0.22
                } else {
                    0.14
                },
            )
        }

        /// Text selection highlight color derived from `self.accent`.
        pub fn selection_bg(self) -> Hsla {
            with_alpha(
                self.accent,
                if self.high_contrast {
                    0.28
                } else if self.dark {
                    0.30
                } else {
                    0.20
                },
            )
        }

        /// Backdrop scrim for modal sheets.
        #[allow(dead_code)]
        pub fn scrim(self) -> Hsla {
            rgba(if self.dark { 0x00000073 } else { 0x00000040 }).into()
        }

        pub fn green(self) -> Hsla {
            rgb(if self.dark { 0x30d158 } else { 0x34c759 }).into()
        }

        pub fn orange(self) -> Hsla {
            rgb(if self.dark { 0xff9f0a } else { 0xff9500 }).into()
        }

        pub fn red(self) -> Hsla {
            rgb(if self.dark { 0xff453a } else { 0xff3b30 }).into()
        }
    }

    fn with_alpha(hex: u32, alpha: f32) -> Hsla {
        let mut color = rgb(hex);
        color.a = alpha;
        color.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_builtin_and_custom_themes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        Theme::Dark.apply(dir.path())?;
        assert_eq!(Theme::load(dir.path()).0, Theme::Dark);
        fs::write(
            dir.path().join("theme.json"),
            r##"{"base":"light","accent":"#174620"}"##,
        )?;
        assert_eq!(Theme::Custom.apply(dir.path())?.accent, 0x174620);
        assert_eq!(Theme::load(dir.path()).0, Theme::Custom);
        Ok(())
    }

    #[test]
    fn surface_rgb_matches_palette() {
        assert_eq!(Palette::DARK.surface_rgb(), (0x2c, 0x2c, 0x2e));
    }
}
