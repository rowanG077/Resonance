//! A field battle uses the original encounter service. Its lineup is
//! selected before the request is published and never edits the field party.
use super::*;
use symphonia_script::authored::NativeField;

const OUTCOME: Type = field_enum!(
    "game::battle::Outcome",
    BattleOutcome,
    Escaped,
    Victory,
    Defeat
);
const DEFEAT: Type = field_enum!(
    "game::battle::DefeatPolicy",
    BattleDefeatPolicy,
    GameOver,
    ResumeEvent
);
const CONTROL: Type = field_enum!(
    "game::battle::Control",
    BattleControlMode,
    Manual,
    SemiAuto,
    Auto
);
const SLOT: Type = field_enum!(
    "game::battle::Slot",
    BattleControlSlot,
    Slot1,
    Slot2,
    Slot3,
    Slot4
);
const FORMATION: Type = Type::Asset("game::battle::Formation");
const ARENA: Type = Type::Asset("game::battle::Arena");
const MUSIC: Type = Type::Asset("game::audio::Music");
const THEME: Type = Type::Enum {
    name: "game::battle::Theme",
    variants: &[variant("Default", 0, &[]), variant("Track", 1, &[MUSIC])],
};
const FIGHTER: Type = Type::Enum {
    name: "game::battle::Fighter",
    variants: &[
        variant("Empty", 0, &[]),
        variant("Member", 1, &[CHARACTER, CONTROL]),
    ],
};
const LINEUP: Type = Type::Enum {
    name: "game::battle::Lineup",
    variants: &[
        variant("Party", 0, &[]),
        variant(
            "Selected",
            1,
            &[Type::Array {
                element: &FIGHTER,
                len: 4,
            }],
        ),
    ],
};
const OPTIONS: Type = Type::Record {
    name: "game::battle::Options",
    fields: &[
        NativeField {
            name: "coliseum",
            ty: Bool,
        },
        NativeField {
            name: "music",
            ty: THEME,
        },
        NativeField {
            name: "lineup",
            ty: LINEUP,
        },
    ],
};

field_api! {
    #[suspends]
    battle::start(formation: FORMATION, arena: ARENA, defeat: DEFEAT) -> OUTCOME => StartBattleSimple;
    #[suspends]
    battle::start_with(formation: FORMATION, arena: ARENA, defeat: DEFEAT, options: OPTIONS) -> OUTCOME => |h, a, m| {
        let (base, options) = a.split_at(3);
        let coliseum = options[0].as_scalar()? != 0;
        let (theme, lineup) = options[1..].split_at(THEME.slots());
        let music = if theme[0].as_scalar()? == 0 { None } else {
            Some(h.key::<resonance_content::music::Definition>(&theme[1])?)
        };
        let selected = if lineup[0].as_scalar()? == 0 { None } else {
            let party = h.active_party()?;
            let mut members = Vec::new();
            let mut controls = party.settings.battle_controls;
            for fighter in lineup[1..].chunks_exact(FIGHTER.slots()) {
                if fighter[0].as_scalar()? == 0 { continue; }
                let key = h.character(&fighter[1])?;
                if !party.formation.contains(&key) {
                    return Err(format!("{key} is not in the party"));
                }
                if members.contains(&key) {
                    return Err(format!("duplicate battle participant {key}"));
                }
                controls[members.len()] = fighter[2].as_scalar()? as u8;
                members.push(key);
            }
            if members.is_empty() { return Err("select at least one battle participant".into()); }
            Some(crate::battle::Lineup { members, controls })
        };
        let result = h.scenario(NativeCall::StartBattleSimple, base, m)?;
        let request = h.world.battle_request.as_mut().ok_or("battle was not started")?;
        request.setup.music = music;
        request.rules.coliseum = coliseum;
        request.lineup = selected;
        Ok(result)
    };
    battle::control(slot: SLOT) -> CONTROL => |h, a, m| {
        let query = symphonia_constants::BattleControlMode::Query.raw();
        h.scenario(NativeCall::ConfigureBattleControl, &[a[0].clone(), query.into()], m)
    };
    battle::set_control(slot: SLOT, mode: CONTROL) -> CONTROL => ConfigureBattleControl;
}
