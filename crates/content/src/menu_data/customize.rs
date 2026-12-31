use super::*;

pub const DISPLAY_MODE_OPTION: usize = 13;
pub const RESOLUTION_OPTION: usize = 14;
pub const ANTI_ALIASING_OPTION: usize = 15;
pub const GRAPHICS_BACKEND_OPTION: usize = 16;
pub const FRAME_PACING_OPTION: usize = 17;
pub const FLEXIBLE_BATTLE_PARTY_OPTION: usize = 18;
pub const COMBINED_BATTLES_OPTION: usize = 19;
pub const LEARN_ELEMENTAL_ARTES_OPTION: usize = 20;
pub const LEARN_BOTH_ARTE_PATHS_OPTION: usize = 21;
pub const CUSTOMIZE_OPTIONS: usize = 22;
/// The editor adds each language row with multiple choices after the common options.
pub const TEXT_LANGUAGE_OPTION: usize = CUSTOMIZE_OPTIONS;
pub const AUDIO_LANGUAGE_OPTION: usize = CUSTOMIZE_OPTIONS + 1;

/// Presentation policy for live play, independent of the simulation tick rate.
#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FramePacing {
    #[default]
    Off,
    Vsync,
    SmartVsync,
}

impl FramePacing {
    pub const ALL: [Self; 3] = [Self::Off, Self::Vsync, Self::SmartVsync];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Off => "pacing_off",
            Self::Vsync => "pacing_vsync",
            Self::SmartVsync => "pacing_smart_vsync",
        }
    }
}

/// Portable saved preference; Automatic follows the host platform's default.
#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsBackend {
    #[default]
    Automatic,
    Dx12,
    Vulkan,
    Metal,
}
impl GraphicsBackend {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Automatic => "backend_automatic",
            Self::Dx12 => "backend_dx12",
            Self::Vulkan => "backend_vulkan",
            Self::Metal => "backend_metal",
        }
    }
}

/// Spatial techniques only: no history, reprojection or projection jitter.
#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AntiAliasing {
    Off,
    SmaaLow,
    SmaaMedium,
    SmaaHigh,
    SmaaUltra,
    Msaa2,
    #[default]
    Msaa4,
    Msaa8,
    SmaaS2x,
}
impl AntiAliasing {
    pub const ALL: [Self; 9] = [
        Self::Off,
        Self::SmaaLow,
        Self::SmaaMedium,
        Self::SmaaHigh,
        Self::SmaaUltra,
        Self::Msaa2,
        Self::Msaa4,
        Self::Msaa8,
        Self::SmaaS2x,
    ];
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Off => "aa_off",
            Self::SmaaLow => "aa_smaa_low",
            Self::SmaaMedium => "aa_smaa_medium",
            Self::SmaaHigh => "aa_smaa_high",
            Self::SmaaUltra => "aa_smaa_ultra",
            Self::Msaa2 => "aa_msaa2",
            Self::Msaa4 => "aa_msaa4",
            Self::Msaa8 => "aa_msaa8",
            Self::SmaaS2x => "aa_smaa_s2x",
        }
    }
    /// Preserve the selected technique when available, otherwise use a
    /// supported spatial fallback. The renderer always offers Off and SMAA.
    pub fn supported_or_fallback(self, supported: &[Self]) -> Self {
        if supported.contains(&self) {
            self
        } else if matches!(self, Self::Msaa2 | Self::Msaa4 | Self::Msaa8)
            && supported.contains(&Self::Msaa4)
        {
            Self::Msaa4
        } else if supported.contains(&Self::SmaaUltra) {
            Self::SmaaUltra
        } else {
            Self::Off
        }
    }
    pub fn samples(self) -> u32 {
        match self {
            Self::Msaa2 | Self::SmaaS2x => 2,
            Self::Msaa4 => 4,
            Self::Msaa8 => 8,
            _ => 1,
        }
    }
}

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    #[default]
    Windowed,
    Borderless,
    Fullscreen,
}
impl DisplayMode {
    pub const ALL: [Self; 3] = [Self::Windowed, Self::Borderless, Self::Fullscreen];
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Windowed => "display_windowed",
            Self::Borderless => "display_borderless",
            Self::Fullscreen => "display_fullscreen",
        }
    }
}

/// Physical render sizes, also used for the window size in windowed mode.
pub const DISPLAY_RESOLUTIONS: [[u32; 2]; 18] = [
    [640, 480],
    [800, 600],
    [960, 720],
    [1024, 768],
    [1280, 720],
    [1280, 960],
    [1366, 768],
    [1600, 900],
    [1920, 1080],
    [1920, 1200],
    [1920, 1440],
    [2560, 1080],
    [2560, 1440],
    [2560, 1600],
    [3440, 1440],
    [3840, 1600],
    [3840, 2160],
    [5120, 1440],
];
pub fn default_display_resolution() -> [u32; 2] {
    [640, 480]
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CustomizeOption {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct WindowColors {
    pub menu: [u8; 4],
    pub dialogue: [u8; 4],
    pub choice: [u8; 4],
    pub popup: [u8; 4],
    pub shade_top: [u8; 4],
    pub shade_bottom: [u8; 4],
    pub selection: [u8; 4],
}
impl WindowColors {
    pub fn groups(&self) -> [[u8; 4]; 7] {
        [
            self.menu,
            self.dialogue,
            self.choice,
            self.popup,
            self.shade_top,
            self.shade_bottom,
            self.selection,
        ]
    }
    pub fn group_mut(&mut self, index: usize) -> &mut [u8; 4] {
        [
            &mut self.menu,
            &mut self.dialogue,
            &mut self.choice,
            &mut self.popup,
            &mut self.shade_top,
            &mut self.shade_bottom,
            &mut self.selection,
        ][index]
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct Volumes {
    pub music: u8,
    pub effects: u8,
    pub voice: u8,
    pub battle_effects: u8,
    pub battle_voice: u8,
}
impl Volumes {
    pub fn channels(&self) -> [u8; 5] {
        [
            self.music,
            self.effects,
            self.voice,
            self.battle_effects,
            self.battle_voice,
        ]
    }
    pub fn channel_mut(&mut self, index: usize) -> &mut u8 {
        [
            &mut self.music,
            &mut self.effects,
            &mut self.voice,
            &mut self.battle_effects,
            &mut self.battle_voice,
        ][index]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct CustomizeSettings {
    #[serde(
        default = "crate::localization::english",
        skip_serializing_if = "crate::localization::is_english"
    )]
    pub text_language: String,
    #[serde(
        default = "crate::localization::english",
        skip_serializing_if = "crate::localization::is_english"
    )]
    pub audio_language: String,
    /// Updates between characters; zero reveals the text immediately.
    pub message_speed: u8,
    pub battle_rank: u8,
    pub window: u8,
    pub background: u8,
    pub colors: WindowColors,
    pub volumes: Volumes,
    pub stereo: bool,
    pub keymap: crate::input::Keymap,
    pub battle_voiceover: bool,
    pub event_voiceover: bool,
    pub skit_notifications: bool,
    pub movie_subtitles: bool,
    pub battle_auto_zoom: bool,
    pub rumble: bool,
    pub flexible_battle_party: bool,
    pub combined_battles: bool,
    pub learn_elemental_artes: bool,
    pub learn_both_arte_paths: bool,
    pub graphics_backend: GraphicsBackend,
    pub anti_aliasing: AntiAliasing,
    pub frame_pacing: FramePacing,
    pub display_mode: DisplayMode,
    pub resolution: [u32; 2],
}
impl Default for CustomizeSettings {
    fn default() -> Self {
        Self {
            text_language: crate::localization::english(),
            audio_language: crate::localization::english(),
            message_speed: 3,
            battle_rank: 0,
            window: 1,
            background: 5,
            colors: WindowColors {
                menu: [48, 104, 120, 216],
                dialogue: [0, 72, 144, 232],
                choice: [136, 40, 40, 232],
                popup: [24, 88, 80, 232],
                shade_top: [24, 48, 48, 216],
                shade_bottom: [32, 80, 88, 216],
                selection: [112, 144, 24, 128],
            },
            volumes: Volumes {
                music: 127,
                effects: 127,
                voice: 127,
                battle_effects: 127,
                battle_voice: 127,
            },
            stereo: true,
            keymap: Default::default(),
            battle_voiceover: true,
            event_voiceover: true,
            skit_notifications: true,
            movie_subtitles: true,
            battle_auto_zoom: true,
            rumble: true,
            flexible_battle_party: false,
            combined_battles: false,
            learn_elemental_artes: false,
            learn_both_arte_paths: false,
            graphics_backend: Default::default(),
            anti_aliasing: Default::default(),
            frame_pacing: FramePacing::default(),
            display_mode: Default::default(),
            resolution: default_display_resolution(),
        }
    }
}
impl CustomizeSettings {
    pub fn validate(&self) -> Result<()> {
        self.keymap.validate()?;
        ensure!(
            crate::localization::valid_id(&self.text_language),
            "invalid text language ID {:?}",
            self.text_language
        );
        ensure!(
            crate::localization::valid_id(&self.audio_language),
            "invalid audio language ID {:?}",
            self.audio_language
        );
        ensure!(
            self.message_speed <= 9
                && self.battle_rank <= 2
                && self.window < 3
                && self.background < 6
                && self.volumes.channels().iter().all(|&v| v <= 127)
                && self.resolution.iter().all(|v| (1..=8192).contains(v)),
            "invalid customization settings"
        );
        Ok(())
    }
}
