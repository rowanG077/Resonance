use super::*;

pub(super) fn track<'a>(
    files: &'a Files,
    normal: &resonance_content::battle_rules::Normal,
) -> Result<&'a resonance_content::battle_normal::Attack> {
    use resonance_content::action::{Definition, Execution};
    let action = files.catalogue::<Definition>()?.get(&normal.action)?;
    let Execution::Normal { track } = &action.execution else {
        bail!("{} has no normal attack track", normal.action);
    };
    Ok(track)
}

pub(super) fn resources(
    files: &Files,
    member: &resonance_events::party::Member,
    model: &resonance_battle::ModelDefinition,
) -> Result<(
    resonance_battle::ActionDefinitions,
    Arc<resonance_battle::ControlDefinition>,
)> {
    let mut resources = ActionResources::default();
    let library = namespace(files)?;
    let mut snapshot = library.snapshot();
    let body = library
        .catalogue::<resonance_content::costumes::Entry>()?
        .get(member.costume.battle_costume(library)?)?
        .battle
        .as_ref()
        .context("normal fixture requires a battle model")?;
    let null_motions = snapshot.capture_resource(body)?.null_motions;
    let common = EffectResource {
        bank: Some(Arc::new(
            resonance_content::battle_effect::document::capture(
                &mut snapshot,
                resonance_content::battle_effect::document::COMMON,
                files.diagnostics(),
                &|| false,
            )?,
        )),
        resource: resonance_battle::ResourceId(30),
        members: vec![],
        models: Default::default(),
    };
    let profiles = resonance_content::battle_rules::party(files)?;
    let tints = snapshot.json(
        resonance_content::battle_effect::TINTS_PATH,
        resonance_content::preparation::JSON_LIMIT,
    )?;
    let recoil = resonance_content::battle_rules::recoil(files)?;
    let profile = profiles.member(&member.character)?;
    let actor = battle::normal::Resources {
        voices_enabled: profile.profile.voices.is_some(),
        recoil: &recoil,
        model: Some(model),
        null_motions: &null_motions,
        common: &common,
        tints: Some(&tints),
    };
    let mut bindings = resonance_battle::ActionDefinitions::default();
    let controls = battle::control::party(profile, Some(model), |normal, role| {
        let attack = battle::normal::prepare(
            &actor,
            track(files, normal)?,
            &mut resources,
            &mut |request| Ok(Some(request)),
        )?;
        Ok(bindings.insert(ActionDefinition::normal(attack, role, normal)))
    })?;
    Ok((bindings, controls))
}
