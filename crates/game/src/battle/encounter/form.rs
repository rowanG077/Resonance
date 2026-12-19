//! Apply a form only to this encounter's private party and rule tables.
use crate::battle::unison::{FormTrack, FormTracks};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte::Catalogue, battle_normal::document::Role, battle_rules::Captured, characters,
    library::Snapshot, menu_data::BattleForm, sound,
};
use resonance_events::party::Member;

pub(super) fn apply(
    snapshot: &mut Snapshot,
    rules: &mut Captured<Catalogue>,
    owner: &characters::Key,
    member: &mut Member,
    form: &BattleForm,
) -> Result<FormTracks> {
    let profile = snapshot.capture_resource(&form.profile)?;
    rules
        .techniques
        .set_repertoire(owner.clone(), &form.artes)?;
    if let Some(settings) = rules.unison.members.get_mut(owner) {
        settings.opener = profile
            .normal_attacks
            .get(&Role::Neutral)
            .context("missing neutral attack")?
            .action
            .clone();
        settings.voice = None;
    }
    rules.party.members.insert(owner.clone(), profile);
    member.techniques = form
        .artes
        .iter()
        .filter(|id| member.active_arte(id))
        .cloned()
        .collect();
    let progress = member
        .doll_progress
        .as_ref()
        .context("missing battle form progress")?;
    member.technique_uses.clone_from(&progress.uses);
    member.shortcuts.clone_from(&progress.shortcuts);
    member.unison_arte.clone_from(&progress.unison_arte);

    let sounds = snapshot.library().catalogue::<sound::Definition>()?;
    let mut tracks = FormTracks::new();
    for (scene, track) in &form.unison {
        ensure!(
            track.role < 2 && rules.unison.combinations.iter().any(|c| &c.scene == scene),
            "invalid battle form Unison scene {scene} or role {}",
            track.role
        );
        let mut events = Vec::new();
        for (tick, event) in &track.events {
            let event = event.clone().try_map(
                Ok,
                Ok,
                Ok,
                |key| sounds.bind_sound(&key, sound::Role::ActionVoice),
                Ok,
                Ok,
                Ok,
            )?;
            events.push((*tick, event));
        }
        tracks.insert(
            scene.clone(),
            FormTrack {
                role: track.role,
                phase: track.phase,
                release_bone: track.release_bone.clone(),
                events,
            },
        );
    }
    Ok(tracks)
}
