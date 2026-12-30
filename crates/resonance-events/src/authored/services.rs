//! Field events can keep a party snapshot in local variables across an encounter.
//! This leaves the story's saved party and result registers alone.
use super::*;
use resonance_content::session::MAX_FORMATION_SIZE;
use symphonia_constants::{BattleControlMode, BattleRule};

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
const TEAM: Type = Type::Array {
    element: &Type::Enum {
        name: "game::party::Slot",
        variants: &[variant("Empty", 0, &[]), variant("Member", 1, &[CHARACTER])],
    },
    len: MAX_FORMATION_SIZE as u16,
};
const VITALS: Type = field_enum!(
    "game::party::Vitals",
    PartyVitalsMode,
    Rest,
    ReviveIncapacitated,
    RestoreHp100Percent,
    RestoreHp50Percent,
    RestoreHp10Percent,
    RestoreHp5Percent,
    RestoreHp1Percent,
    RestoreTp100Percent,
    RestoreTp50Percent,
    RestoreTp10Percent,
    RestoreTp5Percent,
    RestoreTp1Percent,
    DamageHp100Percent,
    DamageHp50Percent,
    DamageHp20Percent,
    DamageHp10Percent,
    DamageHp5Percent,
    DamageHp1Percent,
    DrainTp100Percent,
    DrainTp50Percent,
    DrainTp10Percent,
    DrainTp5Percent,
    DrainTp1Percent,
);

impl NativeHost<'_> {
    fn member(&self, character: &NativeValue) -> Result<&crate::party::Member, String> {
        self.active_party()?
            .member(&self.character(character)?)
            .ok_or_else(|| "unknown party member".into())
    }
}

fn membership(status: NativeResult) -> Result<NativeResult, String> {
    let NativeResult::Continue(Some(code)) = status else {
        return Err("missing party status".into());
    };
    Ok(NativeResult::Continue(Some(i32::from(code == 0))))
}

field_api! {
    field::release_control() => |h, _, _| {
        h.tasks.release_control(h.handle);
        Ok(NativeResult::Continue(None))
    };
    #[suspends]
    field::wait_ticks(duration: Type::Ticks) => |h, a, _| h.wait_ticks(a[0].as_scalar()? as u32);
    #[suspends]
    field::next_update() => |h, _, _| h.wait_ticks(1);
    #[suspends]
    field::notice(body: Type::Message) => |h, a, _| h.notice(a, 0);
    text::character(character: CHARACTER) -> Type::TextReference {
        name: "game::text::Character", kind: TextReferenceKind::Character,
    } => |h, a, _| {
        h.text_reference(TextReferenceKind::Character, &a[0])?;
        Ok(NativeResult::Resource(a[0].clone()))
    };
    text::item(item: ITEM) -> Type::TextReference {
        name: "game::text::Item", kind: TextReferenceKind::Item,
    } => |h, a, _| {
        h.text_reference(TextReferenceKind::Item, &a[0])?;
        Ok(NativeResult::Resource(a[0].clone()))
    };

    #[suspends]
    ui::open(screen: Type::Asset("game::ui::Screen")) -> I32 => |h, a, _| {
        let key = h.key::<resonance_content::menu_screen::Screen>(&a[0])?;
        h.queue_menu(crate::menu::Target::Script { key, input: None })
    };
    #[suspends]
    ui::main_menu() => |h, _, _| h.queue_menu(crate::menu::Target::Main);
    #[suspends]
    ui::shop(shop: Type::Asset("game::ui::Shop")) => |h, a, m| h.scenario(NativeCall::OpenMenu, a, m);
    #[suspends]
    ui::crafting(vendor: Type::Asset("game::ui::Vendor")) => |h, a, m| h.scenario(NativeCall::OpenMenu, a, m);

    #[suspends]
    battle::start(formation: FORMATION, arena: ARENA, defeat: DEFEAT) -> OUTCOME => StartBattleSimple;
    #[suspends]
    battle::start_with_music(formation: FORMATION, arena: ARENA, defeat: DEFEAT, music: MUSIC) -> OUTCOME => |h, a, m| {
        let mut args = [const { NativeValue::Scalar(0) }; NativeCall::StartBattle.procedure().arguments.len()];
        args[..a.len()].clone_from_slice(a);
        h.scenario(NativeCall::StartBattle, &args, m)
    };
    #[suspends]
    battle::start_enemy(actor: ACTOR, defeat: DEFEAT) -> OUTCOME => StartEnemyBattle;
    battle::set_coliseum(enabled: Bool) -> Bool => |h, a, m| {
        h.scenario(NativeCall::ConfigureBattleRules, &[(BattleRule::Coliseum as i32).into(), a[0].clone()], m)
    };
    battle::control(slot: SLOT) -> CONTROL => |h, a, m| {
        h.scenario(NativeCall::ConfigureBattleControl, &[a[0].clone(), BattleControlMode::Query.raw().into()], m)
    };
    battle::set_control(slot: SLOT, mode: CONTROL) -> CONTROL => ConfigureBattleControl;

    // The formation leader and the visible actor can differ during a cutscene.
    actors::show_member(character: CHARACTER) => |h, a, m| {
        h.scenario(NativeCall::SelectPartyMember, a, m)?;
        Ok(NativeResult::Continue(None))
    };
    actors::show_leader() => |h, _, m| {
        h.scenario(NativeCall::SelectPartyMember, &[crate::CONTROLLED_ACTOR.into()], m)?;
        Ok(NativeResult::Continue(None))
    };
    party::formation() -> TEAM => |h, _, _| {
        let mut slots = Vec::with_capacity(MAX_FORMATION_SIZE * 2);
        for character in &h.active_party()?.formation {
            slots.extend([1.into(), ResourceLibrary::asset(character)]);
        }
        slots.resize(MAX_FORMATION_SIZE * 2, 0.into());
        Ok(NativeResult::TypedValues(slots))
    };
    party::formation_at(slot: I32) -> CHARACTER => |h, a, _| {
        let member = h.active_party()?.formation.get(a[0].as_scalar()? as usize).ok_or("invalid formation slot")?;
        Ok(NativeResult::Resource(ResourceLibrary::asset(member)))
    };
    party::add_member(character: CHARACTER) -> Bool => |h, a, m| {
        membership(h.scenario(NativeCall::AddPartyMember, a, m)?)
    };
    party::remove_member(character: CHARACTER) -> Bool => |h, a, m| {
        membership(h.scenario(NativeCall::RemovePartyMember, a, m)?)
    };
    party::leader() -> CHARACTER => |h, _, _| {
        let leader = h.active_party()?.field_leader.as_ref().ok_or("no field leader")?;
        Ok(NativeResult::Resource(ResourceLibrary::asset(leader)))
    };
    party::set_leader(character: CHARACTER) -> Bool => |h, a, _| {
        let key = h.character(&a[0])?;
        let party = h.party_mut()?;
        let allowed = party.formation.contains(&key) && party.member(&key).is_some_and(crate::party::Member::can_lead_field);
        if allowed { party.field_leader = Some(key); }
        Ok(NativeResult::Continue(Some(i32::from(allowed))))
    };
    party::can_lead(character: CHARACTER) -> Bool => |h, a, _| {
        Ok(NativeResult::Continue(Some(h.member(&a[0])?.can_lead_field().into())))
    };
    party::level(character: CHARACTER) -> I32 => |h, a, _| {
        Ok(NativeResult::Continue(Some(h.member(&a[0])?.level.into())))
    };
    party::hp(character: CHARACTER) -> I32 => |h, a, _| {
        Ok(NativeResult::Continue(Some(h.member(&a[0])?.hp.into())))
    };
    party::tp(character: CHARACTER) -> I32 => |h, a, _| {
        Ok(NativeResult::Continue(Some(h.member(&a[0])?.tp.into())))
    };
    party::adjust_vitals(mode: VITALS) => AdjustPartyVitals;
    party::recover(character: CHARACTER) => |h, a, _| {
        let key = h.character(&a[0])?;
        let party = h.party_mut()?;
        let index = party.member_index(&key)?;
        party.members[index].recover();
        Ok(NativeResult::Continue(None))
    };
    party::affinity(character: CHARACTER) -> I32 => |h, a, _| {
        Ok(NativeResult::Continue(Some(h.member(&a[0])?.affinity)))
    };
    party::adjust_affinity(character: CHARACTER, delta: I32) -> I32 => AdjustCharacterAffinity;
    party::raise_level(character: CHARACTER, level: I32) => RaisePartyMemberLevel;

    story::synopsis(index: I32) -> I32 => GetSynopsisStatus;
    story::set_synopsis(index: I32, status: I32, extra: I32) => |h, a, m| {
        for arg in &a[1..] {
            u8::try_from(arg.as_scalar()?).map_err(|_| "synopsis value outside 0..255")?;
        }
        h.scenario(NativeCall::SetSynopsisRecord, a, m)
    };
    story::flag(index: I32) -> Bool => |h, a, _| {
        Ok(NativeResult::Continue(Some(h.world.event_flags.contains(&flag(a[0].as_scalar()?)?).into())))
    };
    story::set_flag(index: I32, enabled: Bool) => |h, a, _| {
        let key = flag(a[0].as_scalar()?)?;
        if a[1].as_scalar()? != 0 { h.world.event_flags.insert(key); } else { h.world.event_flags.remove(&key); }
        Ok(NativeResult::Continue(None))
    };
    story::global(index: I32) -> I32 => |_, a, m| {
        let address = symphonia_script::scenario::global_address(i64::from(a[0].as_scalar()?)).ok_or("invalid story global index")?;
        Ok(NativeResult::Continue(Some(m.read(address, symphonia_script::Width::S32).map_err(|e| e.to_string())?)))
    };
    story::named_flag(name: Type::String) -> Bool => |h, a, _| {
        let name = h.script_string(a[0].as_scalar()?)?;
        Ok(NativeResult::Continue(Some(h.active_party()?.travel.named_flags.contains(name).into())))
    };
    story::set_named_flag(name: Type::String, enabled: Bool) => |h, a, _| {
        let name = h.script_string(a[0].as_scalar()?)?;
        if name.trim().is_empty() { return Err("empty story flag name".into()); }
        let flags = &mut h.party_mut()?.travel.named_flags;
        if a[1].as_scalar()? != 0 { flags.insert(name.to_owned()); } else { flags.remove(name); }
        Ok(NativeResult::Continue(None))
    };
}
