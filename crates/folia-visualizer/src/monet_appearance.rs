// Phrase and whole-ASCII-word colour ranges, matching the visualizers' shared wordColoring rules.

use folia_core::{SubtitleContentMode, WordColor};
use iced_core::Font;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    pub family: Option<iced_core::font::Family>,
    pub weight: Option<iced_core::font::Weight>,
    pub subtitle: Option<Font>,
    pub subtitle_scale: f32,
    pub subtitle_mode: SubtitleContentMode,
    pub hide_subtitle: bool,
}
impl Default for Typography {
    fn default() -> Self {
        Self {
            family: None,
            weight: None,
            subtitle: None,
            subtitle_scale: 1.0,
            subtitle_mode: SubtitleContentMode::Translation,
            hide_subtitle: false,
        }
    }
}
impl Typography {
    pub fn font(self, default: Font) -> Font {
        Font { family: self.family.unwrap_or(default.family), weight: self.weight.unwrap_or(default.weight), ..default }
    }

    pub fn fingerprint(self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (
            self.family,
            self.weight,
            self.subtitle,
            self.subtitle_scale.to_bits(),
            self.subtitle_mode as u8,
            self.hide_subtitle,
        )
            .hash(&mut hash);
        hash.finish()
    }
}

/// Monet-specific appearance from upstream; the Android player shares an older core theme ABI.
#[derive(Debug, Default)]
pub struct MonetAppearance {
    /// The Android shell draws the interactive theme capsule and its settings bubble.
    pub shell_capsule: bool,
    /// Android mounts its native ticker in the computed rail rectangle.
    pub native_ticker: bool,
    /// Android safe drawing insets in stage dp.
    pub mobile_insets: [f32; 4],
    pub typography: Typography,
    pub word_colors: Vec<WordColor>,
    pub lyrics_icons: Vec<String>,
    pub description: Option<String>,
}
