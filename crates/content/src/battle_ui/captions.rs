//! Text drawn outside command and action banners. Keep the original defaults
//! for libraries that predate the editable battle captions.
use crate::{font::BitmapFont, sound};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! captions {
    (
        hud { $($hud:ident: $label:literal,)* }
        pairs { $($pair:ident: $lines:expr,)* }
        dialogue { $($dialogue:ident: $message:literal,)* }
    ) => {
        #[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
        #[serde(default, deny_unknown_fields)]
        pub struct Captions {
            $(pub $hud: String,)*
            $(pub $pair: [String; 2],)*
            $(pub $dialogue: String,)*
            /// One caption per recording, including line breaks for group exchanges.
            #[serde(skip_serializing_if = "BTreeMap::is_empty")]
            pub voice_subtitles: BTreeMap<sound::Key, String>,
        }

        impl Default for Captions {
            fn default() -> Self {
                Self {
                    $($hud: $label.into(),)*
                    $($pair: $lines.map(str::to_owned),)*
                    $($dialogue: $message.into(),)*
                    voice_subtitles: BTreeMap::new(),
                }
            }
        }

        impl Captions {
            pub(super) fn validate_hud(&self, font: &BitmapFont) -> Result<()> {
                $(font.validate_text(&self.$hud)?;)*
                // Some translations fit the entire announcement on the first line.
                for [first, second] in [$(&self.$pair,)*] {
                    font.validate_text(first)?;
                    if !second.is_empty() {
                        font.validate_text(second)?;
                    }
                }
                Ok(())
            }

            pub(super) fn validate_dialogue(&self, font: &BitmapFont) -> Result<()> {
                $(font.validate_text(&self.$dialogue)?;)*
                Ok(())
            }
        }
    };
}

captions! {
    hud {
        formation_default: "FORMATION DEFAULT",
        formation_reverse: "FORMATION REVERSE",
        reserve: "RESERVE.",
        target: "TARGET",
        manual: "MANUAL",
        semi_auto: "SEMIAUTO",
        auto: "AUTO",
        tp: "TP",
        damage: "DAMAGE",
        hits: "HITS",
        technical_smash: "TECHNICAL SMASH!",
        no_damage: "NO DAMAGE",
        aerial: "AERIAL",
        summon: "SUMMON",
        high_speed: "HIGH SPEED",
        consecutive: "CONTINUE",
        counter: "COUNTER",
        skill: "SKILL",
        experience: "EXP",
        bonus: "BONUS",
        gald: "GALD",
        time: "TIME",
        grade: "GRADE",
        decimal_separator: ".",
        items_found: "ITEM(S) FOUND",
        info: "INFO",
        cooking: "COOK",
    }
    pairs {
        over_limit: ["OVER", "LIMIT"],
        guard_break: ["GUARD", "BREAK"],
        status_effect: ["STATUS", "EFFECT"],
        status_down: ["STATUS", "DOWN"],
        status_cancel: ["STATUS", "CANCEL"],
        drain_hp: ["DRAIN", "HP"],
        drain_tp: ["DRAIN", "TP"],
        recover_down: ["RECOVER", "DOWN"],
        speed_up: ["SPEED", "UP"],
        status_set: ["STATUS", "SET!"],
        status_up: ["STATUS", "UP"],
        summon_accuracy_up: ["ACC", "UP"],
        summon_magic_up: ["MAGIC", "UP"],
        ex_skill: ["EX SKILL", "EFFECT"],
        level_up: ["LEVEL", "UP"],
        new_ex_skill: ["NEW", "EX SKILL"],
        ability_failed: ["ABILITY", "FAILED"],
        item_effect: ["ITEM", "EFFECT"],
        magic_effect: ["MAGIC", "EFFECT"],
        revival_effect: ["REVIVAL", "EFFECT"],
        attack_up: ["ATTACK", "UP"],
        defense_up: ["DEFENSE", "UP"],
        accuracy_up: ["ACCURACY", "UP"],
        magic_attack_up: ["MAGIC ATTACK", "UP"],
        magic_defense_up: ["MAGIC DEFENSE", "UP"],
        maximum_combo: ["MAX", "HIT"],
    }
    dialogue {
        unknown_enemy: "Unknown",
        cancel_orders: "Cancel orders",
        acquired_skill: "-Acquired Skill-",
        acquired_spell: "-Acquired Spell-",
        toss_hammer: "Toss Hammer",
        stole: "Stole",
        stolen_gald: "Gald",
        compound_attack: "-Compound Special Attack-",
        max_hp: "Max HP",
        max_tp: "Max TP",
        bonus_experience: "Bonus EXP",
        bonus_gald: "Bonus Gald",
        learned_technique: "%s acquired \"%s\"",
        earned_title: "Earned the title, \"%s\"",
        compound_ex: "Discovered a compound EX skill",
        cook_prompt: "Cook",
        cooked: "Cooked %s",
        cooking_failed: "Failed to cook %s",
    }
}
