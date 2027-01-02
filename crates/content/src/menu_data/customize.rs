use crate::prelude::*;

pub const FLEXIBLE_BATTLE_PARTY_OPTION: usize = 19;
pub const COMBINED_BATTLES_OPTION: usize = 20;
pub const LEARN_ELEMENTAL_ARTES_OPTION: usize = 21;
pub const LEARN_BOTH_ARTE_PATHS_OPTION: usize = 22;
pub const DISPLAY_MODE_OPTION: usize = 13;
pub const RESOLUTION_OPTION: usize = 14;
pub const ANTI_ALIASING_OPTION: usize = 15;
pub const GRAPHICS_BACKEND_OPTION: usize = 16;
pub const VSYNC_OPTION: usize = 17;
pub const EXPERIMENTAL_HIGH_FPS_OPTION: usize = 18;
pub const CUSTOMIZE_OPTIONS: usize = 23;
/// The editor adds each language row with multiple choices after the common options.
pub const TEXT_LANGUAGE_OPTION: usize = CUSTOMIZE_OPTIONS;
pub const AUDIO_LANGUAGE_OPTION: usize = CUSTOMIZE_OPTIONS + 1;

asset_choices! {
    mapped label_key -> &'static str;
    /// Portable saved preference; Automatic follows the host platform's default.
    #[derive(Default, Hash)]
    #[serde(rename_all = "snake_case")]
    pub enum GraphicsBackend {
        #[default]
        Automatic => "backend_automatic",
        Dx12 => "backend_dx12",
        Vulkan => "backend_vulkan",
        Metal => "backend_metal",
    }
}

asset_choices! {
    mapped label_key -> &'static str;
    /// Spatial techniques only: no history, reprojection or projection jitter.
    #[derive(Default, Hash)]
    #[serde(rename_all = "snake_case")]
    pub enum AntiAliasing {
        Off => "aa_off",
        SmaaLow => "aa_smaa_low",
        SmaaMedium => "aa_smaa_medium",
        SmaaHigh => "aa_smaa_high",
        SmaaUltra => "aa_smaa_ultra",
        Msaa2 => "aa_msaa2",
        #[default]
        Msaa4 => "aa_msaa4",
        Msaa8 => "aa_msaa8",
        SmaaS2x => "aa_smaa_s2x",
    }
}
impl AntiAliasing {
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

asset_choices! {
    mapped label_key -> &'static str;
    #[derive(Default)]
    #[serde(rename_all = "snake_case")]
    pub enum DisplayMode {
        #[default]
        Windowed => "display_windowed",
        Borderless => "display_borderless",
        Fullscreen => "display_fullscreen",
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

#[symphonia_script::asset(sparse(description))]
pub struct CustomizeOption {
    pub name: String,
    pub description: String,
}

// Saved fields, editor rows and reset values have one shared order. Output is
// the stereo switch, so it has a label but no volume slider.
macro_rules! indexed_settings {
    (
        $(#[$attr:meta])* $name:ident: $value:ty, $values:ident, $value_mut:ident,
        { $($field:ident: $default:expr),+ $(,)? } $(, $extra_label:literal)?
    ) => {
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
        $(#[$attr])*
        pub struct $name {
            $(pub $field: $value,)+
        }
        impl $name {
            const DEFAULT: Self = Self { $($field: $default,)+ };
            const COUNT: usize = [$(stringify!($field)),+].len();
            pub(crate) const LABELS: [&'static str; [$(stringify!($field)),+ $(, $extra_label)?].len()] =
                [$(stringify!($field)),+ $(, $extra_label)?];

            pub fn $values(&self) -> [$value; Self::COUNT] {
                [$(self.$field),+]
            }

            pub fn $value_mut(&mut self, index: usize) -> &mut $value {
                [$(&mut self.$field),+][index]
            }
        }
    };
}

indexed_settings! {
    WindowColors: [u8; 4], groups, group_mut, {
        menu: [48, 104, 120, 216],
        dialogue: [0, 72, 144, 232],
        choice: [136, 40, 40, 232],
        popup: [24, 88, 80, 232],
        shade_top: [24, 48, 48, 216],
        shade_bottom: [32, 80, 88, 216],
        selection: [112, 144, 24, 128],
    }
}

const MAX_VOLUME: u8 = 127;
indexed_settings! {
    #[derive(Copy)]
    Volumes: u8, channels, channel_mut, {
        music: MAX_VOLUME,
        effects: MAX_VOLUME,
        voice: MAX_VOLUME,
        battle_effects: MAX_VOLUME,
        battle_voice: MAX_VOLUME,
    }, "output"
}

// The script receives the stock switches in row order, then any switches
// without a stock row. Authored defaults cover only the stock options.
macro_rules! shared_settings {
    ($declare:ident) => {
        $crate::menu_data::shared_settings! {
            $declare
            original [battle_voiceover, event_voiceover, skit_notifications,
                      movie_subtitles, battle_auto_zoom, rumble]
            display [vsync, experimental_high_fps]
            battle [flexible_battle_party, combined_battles, learn_elemental_artes, learn_both_arte_paths]
        }
    };
    ($declare:ident original [$($original:ident),+] display [$($video:ident),+] battle [$($battle:ident),+]) => {
        $declare! {
            rows [
                "message_speed", "difficulty", "window", "background", "colors", "volume", "controls",
                $(stringify!($original),)+ "display_mode", "resolution", "anti_aliasing", "graphics_backend",
                $(stringify!($video),)+ $(stringify!($battle),)+
            ]
            switches [$($original,)+ $($video,)+ $($battle,)+ enhanced_lighting]
            $($original: bool = true;)+
            $($battle: bool = false;)+
            graphics_backend: GraphicsBackend = Default::default();
            anti_aliasing: AntiAliasing = Default::default();
            $($video: bool = false;)+
            display_mode: DisplayMode = Default::default();
            resolution: [u32; 2] = default_display_resolution();
        }
    };
}
pub(crate) use shared_settings;

macro_rules! runtime_settings {
    (rows $rows:tt switches [$($name:ident),+] $($field:ident: $ty:ty = $default:expr;)+) => {
        pub const OPTION_NAMES: [&str; CUSTOMIZE_OPTIONS] = $rows;
        impl CustomizeSettings {
            pub const SWITCHES: &'static [symphonia_script::authored::NativeField] = &[
                $(symphonia_script::authored::NativeField {
                    name: stringify!($name), ty: symphonia_script::authored::Type::Bool
                },)+
            ];
            pub fn switches(&self) -> [bool; Self::SWITCHES.len()] {
                [$(self.$name),+]
            }
            pub fn set_switches(&mut self, [$($name),+]: [bool; Self::SWITCHES.len()]) {
                $(self.$name = $name;)+
            }
        }

        #[symphonia_script::asset(strict, PartialEq, Eq)]
        pub struct CustomizeSettings {
            pub enhanced_lighting: bool,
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
            $(pub $field: $ty,)+
        }
        impl Default for CustomizeSettings {
            fn default() -> Self {
                Self {
                    enhanced_lighting: true,
                    text_language: crate::localization::english(),
                    audio_language: crate::localization::english(),
                    message_speed: 3,
                    battle_rank: 0,
                    window: 1,
                    background: 5,
                    colors: WindowColors::DEFAULT,
                    volumes: Volumes::DEFAULT,
                    stereo: true,
                    keymap: Default::default(),
                    $($field: $default,)+
                }
            }
        }
    };
}
shared_settings!(runtime_settings);

impl CustomizeSettings {
    pub fn validate(&self) -> Result<()> {
        self.keymap.validate()?;
        crate::localization::valid_id(&self.text_language)
            .require_with(|| format!("invalid text language ID {:?}", self.text_language))?;
        crate::localization::valid_id(&self.audio_language)
            .require_with(|| format!("invalid audio language ID {:?}", self.audio_language))?;
        (self.message_speed <= 9
            && usize::from(self.battle_rank) < crate::options::DIFFICULTIES.len()
            && usize::from(self.window) < crate::options::WINDOWS.len()
            && usize::from(self.background) < crate::options::BACKGROUNDS.len()
            && self.volumes.channels().iter().all(|&v| v <= MAX_VOLUME)
            && self.resolution.iter().all(|v| (1..=8192).contains(v)))
        .require("invalid customization settings")
    }
}
