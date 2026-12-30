//! Field travel, persistent clocks, skit replay and scene presentation.
use super::*;
use symphonia_constants::{FieldSystemCommand, RenderingCommand, SoundBinding, WorldTransferId};
use symphonia_script::authored::Type::Ticks;

const FIELD: Type = Type::Asset("game::field::Field");
const LOCATION: Type = Type::Asset("game::world::Location");
const SKIT: Type = Type::Asset("game::skits::Skit");
const SOUND: Type = Type::Asset("game::audio::Sound");
const MUSIC_CONTROL: Type = field_enum!(
    "game::audio::MusicControl",
    MusicControl,
    Stop,
    Suspend,
    Resume
);
// The three sound bus presets have decay times of 1, 3.6 and 4 seconds.
const REVERB: Type = Type::Enum {
    name: "game::audio::Reverb",
    variants: &[
        variant("Short", 1, &[]),
        variant("Long", 2, &[]),
        variant("VeryLong", 3, &[]),
    ],
};
const TRANSITION: Type = field_enum!(
    "game::effects::Transition",
    TransitionMode,
    FadeFromBlack,
    FadeToBlack,
    FadeFromWhite,
    FadeToWhite,
    Dissolve
);

impl NativeHost<'_> {
    pub(super) fn check_transfer_control(&self) -> Result<(), String> {
        match self.interaction {
            Some(owner) if owner == self.tasks.root(self.handle) => Ok(()),
            None if self.world.input_enabled => Ok(()),
            _ => Err("another event owns field control".into()),
        }
    }
}

// Transfers and skit requests originate in the scene's operation scope.
// Keep cancellation ownership in the authored task as well.
fn request(
    host: &mut NativeHost<'_>,
    call: NativeCall,
    args: &[NativeValue],
    memory: &mut Memory,
) -> Result<NativeResult, String> {
    if call == NativeCall::ChangeField {
        host.check_transfer_control()?;
    }
    let result = host.scenario(call, args, memory)?;
    if let Some(wait) = host.wait.as_ref() {
        wait.track(host.operations)?;
    }
    Ok(result)
}

field_api! {
    clock::field_ticks() -> Ticks => GetFieldTicks;
    clock::reset_field_ticks() => ResetFieldTicks;
    clock::scenario_ticks() -> Ticks => GetScenarioTicks;
    clock::reset_scenario_ticks() => ResetScenarioTicks;
    clock::ring_timer() -> Ticks => GetRingTimer;
    clock::set_ring_timer(duration: Ticks) => SetRingTimer;
    clock::field_countdown() -> Ticks => GetFieldCountdown;
    clock::set_field_countdown(duration: Ticks) => SetFieldCountdown;
    clock::played_ticks() -> Ticks => |h, _, _| {
        let ticks = i32::try_from(h.world.played_ticks).map_err(|_| "play time exceeds script range")?;
        Ok(NativeResult::Continue(Some(ticks)))
    };

    field::random_below(limit: I32) -> I32 => |h, a, m| {
        // The field's random stream yields 15-bit samples.
        if !(1..=32768).contains(&a[0].as_scalar()?) {
            return Err("random limit outside 1..32768".into());
        }
        h.scenario(NativeCall::RandomMod, a, m)
    };
    field::is_current(map: FIELD) -> Bool => |h, a, m| {
        let NativeResult::Resource(current) = h.scenario(NativeCall::GetCurrentField, &[], m)? else {
            return Err("invalid current field result".into());
        };
        Ok(NativeResult::Continue(Some(i32::from(current == a[0]))))
    };
    #[suspends]
    field::change(map: FIELD, x: I32, y: I32, z: I32, heading: I32) => |h, a, m| {
        request(h, NativeCall::ChangeField, a, m)
    };
    #[suspends]
    world::enter(location: LOCATION, direction: I32) => |h, a, m| {
        let world = NativeValue::Scalar(WorldTransferId::Standard.into());
        request(h, NativeCall::ChangeField, &[world, a[0].clone(), 0.into(), 0.into(), a[1].clone()], m)
    };

    skits::subtitle(body: Type::Message) => |h, a, _| {
        let text = h.message(a)?;
        let scene = h.world.skit.as_mut().ok_or("subtitle outside a skit")?;
        scene.set_subtitle(text, h.world.tick);
        Ok(NativeResult::Continue(None))
    };
    skits::viewed(skit: SKIT) -> Bool => IsSkitViewed;
    skits::set_prompts(enabled: Bool) -> Bool => |h, a, m| {
        let command = NativeValue::Scalar(FieldSystemCommand::SetSkitPrompts.into());
        let NativeResult::Continue(Some(previous)) = h.scenario(NativeCall::FieldSystem, &[command, a[0].clone()], m)? else {
            return Err("missing skit prompt status".into());
        };
        Ok(NativeResult::Continue(Some(i32::from(previous != 0))))
    };
    skits::replay_count() -> I32 => |h, _, m| {
        h.scenario(NativeCall::GetReplaySkit, &[(-1).into()], m)
    };
    skits::replay_at(index: I32) -> SKIT => |h, a, m| {
        match h.scenario(NativeCall::GetReplaySkit, a, m)? {
            result @ NativeResult::Resource(NativeValue::Asset(_)) => Ok(result),
            _ => Err("skit replay index out of range".into()),
        }
    };
    #[suspends]
    skits::preview(skit: SKIT) => |h, a, m| {
        request(h, NativeCall::PreviewSkit, a, m)
    };
    #[suspends]
    skits::play(skit: SKIT, skippable: Bool) => |h, a, m| {
        request(h, NativeCall::PlaySkit, &[a[0].clone(), a[1].clone(), 1.into()], m)
    };
    #[suspends]
    skits::play_once(skit: SKIT, skippable: Bool) => |h, a, m| {
        request(h, NativeCall::PlaySkit, &[a[0].clone(), a[1].clone(), 0.into()], m)
    };

    audio::control_music(control: MUSIC_CONTROL) => AudioCommand;
    audio::fade_music(volume: I32, duration: Ticks) => |h, a, m| {
        if !(0..=127).contains(&a[0].as_scalar()?) {
            return Err("music volume outside 0..127".into());
        }
        h.scenario(NativeCall::SetAudioFade, &[0.into(), a[0].clone(), a[1].clone()], m)
    };
    audio::sound_with_pan(sound: SOUND, pan_offset: I32, volume: I32) => |h, a, m| {
        if !(-128..=127).contains(&a[1].as_scalar()?) || !(0..=127).contains(&a[2].as_scalar()?) {
            return Err("sound pan outside -128..127 or volume outside 0..127".into());
        }
        let unbound = NativeValue::Scalar(SoundBinding::Unbound.into());
        h.scenario(NativeCall::PlaySound, &[a[0].clone(), a[1].clone(), a[2].clone(), unbound], m)
    };
    audio::set_reverb(preset: REVERB) => |h, a, m| {
        if h.world.audio_commands.len() >= 512 {
            return Err("audio command queue is not being consumed".into());
        }
        h.scenario(NativeCall::SetSoundReverb, a, m)
    };

    effects::transition(mode: TRANSITION, duration: Ticks) => SetTransitionMode;
    effects::rumble(port: I32, duration: Ticks, brake_on_stop: Bool) => RumbleController;
    environment::set_texture_animation(enabled: Bool) => |h, a, m| {
        let command = NativeValue::Scalar(RenderingCommand::Enabled.into());
        h.scenario(NativeCall::ConfigureRendering, &[command, a[0].clone()], m)
    };
    environment::reset_texture_animation() => |h, _, m| {
        let command = NativeValue::Scalar(RenderingCommand::Reinitialize.into());
        h.scenario(NativeCall::ConfigureRendering, &[command, 0.into()], m)
    };
}
