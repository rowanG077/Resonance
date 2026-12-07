//! Preparation resolves source bank identities and rejects invalid gameplay data.
use super::*;

resonance_content::scenarios! {
    setup { let files = files(); }
    preparation_binds_gameplay_and_distinct_effect_banks {
        let mut table = resonance_content::battle_rules::projectiles(&files)?;
        let row = &mut table.records[0];
        row.bindings.birth_effect.bank = 2;
        row.contact.clashes = true;
        row.contact.hit = resonance_battle::RecoilDirection::Travel;
        let mut hit = fixture_hit();
        hit.cooldown = 7;
        hit.recoil_direction = resonance_battle::RecoilDirection::TowardContact;
        hit.hitstun = 40;
        hit.recoil_delay = 2;
        hit.stagger = 5;
        hit.hits_down = true;
        let local = fixture_effect(&files)?;
        let common = EffectResource {
            resource: resonance_battle::ResourceId(9),
            ..local.clone()
        };
        let mut resources = ActionResources::default();
        let definition = resources.projectile(&files, row, hit, &[(0, &common), (2, &local)])?;
        assert_eq!(definition.birth.unwrap().resource, local.resource);
        let contact = definition.contact.as_ref().unwrap();
        assert_eq!(contact.hit.cooldown, 7);
        assert!(contact.clashes);
        assert!(contact.hit.bypass_guard);
        assert_eq!(definition.effects.clash.unwrap().resource, common.resource);
        assert_eq!(resources.effects[&common.resource].members, [11]);
        assert_eq!(resources.effects[&local.resource].members, [28]);
        let mut expected = hit;
        expected.cooldown = 7;
        expected.bypass_guard = true;
        expected.recoil_direction = resonance_battle::RecoilDirection::Travel;
        assert_eq!(contact.hit, expected);

        let error = ActionResources::default()
            .projectile(&files, row, hit, &[])
            .err()
            .context("projectile accepted missing required artwork")?;
        assert!(
            format!("{error:#}").contains("effect 28 has no prepared bank 2"),
            "{error:#}"
        );
    }

    preparation_rejects_unsupported_gameplay {
        let table = resonance_content::battle_rules::projectiles(&files)?;
        let mut hit = fixture_hit();
        hit.cooldown = 7;
        let bank = fixture_effect(&files)?;
        let invalid = |row, hit| {
            ActionResources::default()
                .projectile(&files, row, hit, &[(1, &bank)])
                .is_err()
        };
        let mut unsupported = table.records[0].clone();
        unsupported.bindings.unsupported_reason = Some("unsupported projectile".into());
        assert!(invalid(&unsupported, hit));
        let mut jitter = table.records[0].clone();
        jitter.motion.velocity_jitter[0] = f32::NAN;
        assert!(invalid(&jitter, hit));
        hit.recoil.impulse[0] = f32::NAN;
        assert!(invalid(&table.records[0], hit));
    }
}

#[test]
fn resident_pattern_binds_each_launch_and_preserves_the_shared_template() -> Result<()> {
    use resonance_battle::{Power, Sound, SpellLaunch, SpellOrigin, SpellStartup};
    use resonance_content::battle_projectile::ResidentSpell;
    let files = files();
    let mut table = resonance_content::battle_rules::projectiles(&files)?;
    table.records[0].bindings.ground_effect.member = 11;
    table.records[0].contact.clashes = true;
    let recoil = resonance_content::battle_rules::recoil(&files)?;
    let techniques = fixture_effect(&files)?;
    let common = EffectResource {
        resource: ResourceId(9),
        ..techniques.clone()
    };
    let prepare = |rule: &ResidentSpell| {
        battle::resident_spells::prepare(
            &table,
            rule,
            &mut battle::stored_spells::SpellResources {
                files: &files,
                recoil: &recoil,
                effects: &mut ActionResources::default(),
                sound: &mut |sound| match sound {
                    Sound::Cue(42) => Ok(Some(Sound::Cue(43))),
                    Sound::Cue(44) => Ok(Some(Sound::Named(7))),
                    Sound::Cue(45) => Ok(None),
                    _ => bail!("unexpected spell sound {sound:?}"),
                },
                common: &common,
                techniques: &techniques,
            },
        )
    };
    let mut rule: ResidentSpell = serde_json::from_value(serde_json::json!({
        "duration": 30, "origin": {"kind": "caster_root"}, "sound": {"cue": 42},
        "startup": {"tick": 2, "member": 9, "deferred": true},
        "volume": {"radius": 17, "height": 21, "recoil_direction": "travel"},
        "contacts": [
            {"tick": 3, "projectile": 0, "velocity": [2, 5, 6],
             "aim": {"caster_above": {"center_height_scale": 3, "height_offset": 4}}},
            {"tick": 3, "projectile": 0, "hit_variant": 1, "offset": [2, 1, 0]},
            {"tick": 20, "projectile": 0}
        ],
        "hits": [
            {"kind": "magic", "power": {"fixed": 7}, "sound": 44},
            {"kind": "magic", "power": {"fixed": 12}, "cooldown": 8, "sound": 45}
        ]
    }))?;
    let spell = prepare(&rule)?;
    assert_eq!(spell.origin, SpellOrigin::CasterRoot);
    assert_eq!(spell.sound, Some(Sound::Cue(43)));
    assert!(
        matches!(spell.startup.as_slice(), [(2, SpellStartup::DeferredEffect(effect))] if effect.member == 9)
    );
    let [first, second, last] = spell.projectiles.as_slice() else {
        bail!("missing volley")
    };
    assert_eq!([first.at, second.at, last.at], [4, 4, 21]);
    assert!(matches!(
        first.launch,
        SpellLaunch::CasterAbove {
            center_height_scale: 3.,
            height_offset: 4.
        }
    ));
    let projectile = &first.definition;
    assert_eq!(projectile.velocity, [2., 5., 6.]);
    assert_eq!(projectile.birth.unwrap().resource, techniques.resource);
    assert_eq!(projectile.effects.ground.unwrap().resource, common.resource);
    assert_eq!(projectile.effects.clash.unwrap().resource, common.resource);
    assert_eq!(last.definition.velocity, [0.; 3]);
    for shot in [first, last] {
        let contact = shot.definition.contact.as_ref().unwrap();
        assert_eq!(contact.hit.sound, Some(Sound::Named(7)));
    }
    assert_eq!(second.origin_offset, [2., 1., 0.]);
    let contact = second.definition.contact.as_ref().unwrap();
    observe!("prepared projectile hit";
        contact.hit.sound => None;
        (contact.hit.power, contact.hit.cooldown, contact.radius) => (Power::Fixed(12), 8, 17.);
        table.records[0].contact.radius => 10.;
    );
    rule.sound = Some(Sound::Stream(42));
    assert!(rule.validate().is_err());
    rule.sound = None;
    rule.contacts[1].hit_variant = Some(2);
    assert!(prepare(&rule).is_err());
    rule.contacts[1].hit_variant = None;
    rule.contacts[2].tick = u16::MAX;
    assert!(prepare(&rule).is_err());
    Ok(())
}

#[test]
fn stored_contacts_share_a_repaired_hit_without_falling_back_to_another_slot() -> Result<()> {
    use resonance_content::battle_scene::SceneProjectile;
    let table = resonance_content::battle_rules::projectiles(&files())?;
    let mut row: SceneProjectile = serde_json::from_value(serde_json::json!({
        "projectile": table.records[0],
        "default_hit": 1,
        "hits": [{"kind": "magic", "power": {"fixed": 7}}, null],
        "hit_errors": {"1": "unsupported recoil"}
    }))?;
    for variant in [None, Some(1)] {
        let error = row.hit(variant).unwrap_err().to_string();
        assert!(error.contains("variant 1") && error.contains("unsupported recoil"));
    }
    let mut repaired = *row.hit(Some(0))?;
    repaired.sound = Some(42);
    row.hits[1] = Some(repaired);
    assert_eq!(row.hit(None)?, &repaired);
    assert_eq!(row.hit(Some(1))?, &repaired);
    assert!(row.hit(Some(2)).is_err());
    row.default_hit = Some(2);
    assert!(row.hit(None).is_err());
    row.default_hit = None;
    assert!(row.hit(None).is_err());
    assert_eq!(row.hit(Some(1))?, &repaired);
    Ok(())
}

#[test]
fn stored_pattern_binds_only_selected_hit_sounds_before_launch() -> Result<()> {
    use resonance_battle::Sound;
    use resonance_content::battle_scene::document;
    let files = files();
    let table = resonance_content::battle_rules::projectiles(&files)?;
    let scene = serde_json::json!({
        "duration": 60, "stage_color": [64, 64, 64],
        "camera": {"minimum_distance": 10, "minimum_elevation": 1},
        "spell_recipe": {
            "kind": "fixed_pattern", "origin": {"kind": "scene_caster_root"},
            "heading_offset": 0, "startup_member": 0, "startup_deferred": false,
            "resident_banks": true,
            "contacts": [
                {"tick": 1, "projectile": 0},
                {"tick": 2, "projectile": 0, "hit_variant": 1},
                {"tick": 3, "projectile": 0}
            ]
        },
        "projectiles": [{
            "projectile": table.records[0],
            "default_hit": 2,
            "hits": [
                {"kind": "magic", "power": {"fixed": 10}, "sound": 64001},
                {"kind": "magic", "power": {"fixed": 12}, "sound": 64002},
                {"kind": "magic", "power": {"fixed": 7}, "sound": 64000}
            ]
        }]
    });
    let key = document::Key::new("battle/scenes/test")?;
    let (choreography, _) = document::read(
        &key,
        files.diagnostics(),
        resonance_content::media::plain(|_| Ok(serde_json::to_vec(&scene)?.into())),
    )?;
    let selected = battle::encounter::EncounterScene {
        bank: Arc::new(fixture_effect(&files)?),
        choreography: Arc::new(choreography),
    };
    let mut resolved = Vec::new();
    let spell = battle::stored_spells::prepare(
        &selected,
        &mut battle::stored_spells::SpellResources {
            files: &files,
            recoil: &resonance_content::battle_rules::recoil(&files)?,
            effects: &mut ActionResources::default(),
            sound: &mut |cue| {
                resolved.push(cue);
                Ok((cue == Sound::Cue(64000)).then_some(Sound::Named(7)))
            },
            common: &selected.bank,
            techniques: &selected.bank,
        },
    )?;
    assert_eq!(resolved, [Sound::Cue(64000), Sound::Cue(64002)]);
    let sounds: Vec<_> = spell
        .projectiles
        .iter()
        .map(|shot| shot.definition.contact.as_ref().unwrap().hit.sound)
        .collect();
    assert_eq!(sounds, [Some(Sound::Named(7)), None, Some(Sound::Named(7))]);
    Ok(())
}
