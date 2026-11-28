use super::*;

pub(super) fn resources(
    files: &Files,
    character: u8,
    model: &resonance_battle::ModelDefinition,
) -> Result<(
    Vec<ActionDefinition>,
    Arc<resonance_battle::ControlDefinition>,
)> {
    let mut resources = ActionResources::default();
    let mut snapshot = files
        .library()
        .context("normal fixture requires a library")?
        .snapshot();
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
    let profiles = resonance_content::battle_rules::party(&files)?;
    let tints = snapshot.json(
        resonance_content::battle_effect::TINTS_PATH,
        resonance_content::preparation::JSON_LIMIT,
    )?;
    let owner = native_key::<resonance_content::characters::Entry>(files, u32::from(character))?;
    let recoil = battle::recoil::Parameters::load(files)?;
    let profile = profiles.member(&owner)?;
    let bindings = resonance_content::battle_normal::document::Role::ALL
        .into_iter()
        .map(|role| {
            let normal = &profile.normal_attacks[&role];
            let definition = files
                .catalogue::<resonance_content::action::Definition>()?
                .get(&normal.action)?;
            let resonance_content::action::Execution::NativeNormal {
                original_character,
                role: source_role,
            } = definition.execution
            else {
                bail!("native normal fixture requires an explicit native recipe");
            };
            let attack = profiles.native_normal(original_character, source_role)?;
            let mut action = battle::normal::prepare_native(
                &battle::normal::Resources {
                    voices_enabled: profile.profile.voices.is_some(),
                    recoil: &recoil,
                    model: Some(model),
                    common: &common,
                    tints: Some(&tints),
                },
                attack,
                role,
                &mut resources,
                &mut |request| Ok(Some(request)),
            )?;
            if let battle::ActionExecution::Attack(attack) = &mut action.execution {
                attack.chain_retry_at = normal.chain_retry_at;
            }
            Ok(action)
        })
        .collect::<Result<_>>()?;
    let controls = resonance_battle::NormalAttack::ALL.map(|role| {
        resonance_battle::NormalControl::bind(
            &profile.normal_attacks[&role],
            resonance_battle::ActionKey(role as usize),
        )
    });
    let definition = battle::control::party(
        &profile.profile.body,
        controls,
        battle::control::motions(Some(model)),
    );
    Ok((bindings, Arc::new(definition)))
}
