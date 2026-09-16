//! Stored finishers share an initializer for the camera, stage and protective
//! timers. Their per-frame callbacks schedule projectiles and presentation.
use super::*;
use resonance_content::battle_action::WeaponSlot;

impl Callback<'_> {
    /// A cut-in and its voice share an action-clock check. Kratos and Zelos
    /// select enemy art in the initializer and enemy voices in the callback.
    pub(super) fn portrait(&self, enemy: Option<u16>) -> Result<(u16, u8, Option<u32>)> {
        let member = self.member;
        let call = self
            .calls(0x441b60)
            .next()
            .context("missing cut-in voice")?;
        let age = self.age(call)?;
        // Falcon's Crest uses LEA to subtract a displacement from the clock.
        if member == 140 {
            let voice = age
                .checked_add_signed(i16::from(self.code[call - 1] as i8))
                .context("invalid cut-in voice")?;
            return Ok((
                age,
                u8::from(enemy.is_some()),
                enemy.is_none().then_some(voice.into()),
            ));
        }
        // Zelos's voice load is followed by two alternate enemy branches.
        let line = Some(pe::word(
            self.code,
            call - if member == 151 { 45 } else { 4 },
        )?);
        let Some(id) = enemy.filter(|_| matches!(member, 148 | 151)) else {
            return Ok((age, u8::from(member == 148), line));
        };
        let test = self
            .initializer
            .windows(7)
            .position(|w| w == [0x0f, 0xb7, 0x86, 0xf0, 0x17, 0, 0])
            .context("missing enemy portrait selector")?;
        let first = pe::word(self.initializer, test + 8)?;
        let second = pe::word(self.initializer, test + 18)?;
        let id = u32::from(id);
        if member == 148 {
            return Ok((age, u8::from(id == first || id == second), line));
        }
        let picture = if id == first {
            0
        } else if id == second {
            1
        } else {
            2
        };
        let line = if id == pe::word(self.code, call - 31)? {
            None
        } else if id == pe::word(self.code, call - 21)? {
            Some(pe::word(self.code, call - 16)?)
        } else {
            Some(pe::word(self.code, call - 6)?)
        };
        Ok((age, picture, line))
    }
}

/// 0x489700 takes the stored skill effect number immediately before the bank
/// and position arguments. PUSH imm8 precedes both position-copy variants.
fn effect(code: &[u8], call: usize) -> Result<u16> {
    let push = code[call.saturating_sub(30)..call]
        .windows(2)
        .rfind(|w| w[0] == 0x6a)
        .context("missing stored skill effect")?;
    Ok(push[1].into())
}

pub(super) fn attach(
    source: &Source,
    image: &pe::Image,
    text: &crate::text::Bank,
    member: u16,
    bytes: &[u8],
    attack: &mut Attack,
) -> Result<()> {
    let script = Callback::read(image, member)?;
    let package = skill_package(source, image, member)?;
    let projectiles =
        battle_scenes::member(&package, 0x18c)?.context("missing finisher projectiles")?;
    let rules = bytes
        .get(pe::word(bytes, 0)? as usize..pe::word(bytes, 4)? as usize)
        .context("missing finisher hits")?;
    for launch in script.launches()? {
        let row = projectiles
            .get(launch.offset..launch.offset + 400)
            .context("missing finisher projectile")?;
        let mut definition = projectile(image, row)?;
        if launch.floor {
            definition.motion.origin = ProjectileOrigin::ActorFloor;
        }
        attack.events.push((
            launch.age,
            Event::EmitProjectile {
                definition: Box::new(definition),
                hit: projectile_hit(rules, launch.hit, row)?,
                feedback: None,
            },
        ));
    }

    let mut track = script.initialize(image, attack)?;
    script.weapons(image, &mut track, &mut attack.events)?;
    script.cutins(image, &mut track, &mut attack.events)?;

    // The language directory immediately precedes the handler pair.
    let directory = script.descriptor - 24 + source.language.slot() * 4;
    let table = pe::word(image.slice(directory, 4)?, 0)?;
    for (index, notice) in script.notices()?.iter().enumerate() {
        let label = pe::word(image.slice(table + index as u32 * 4, 4)?, 0)?;
        let text = text.menu(label, encoding_rs::WINDOWS_1252)?;
        track.push((
            notice.age,
            Presentation::Notice {
                text,
                duration: notice.duration,
            },
        ));
    }
    track.sort_by_key(|(at, _)| *at);
    attack.presentation = Some(track);
    Ok(())
}

impl Callback<'_> {
    fn initialize(
        &self,
        image: &pe::Image,
        attack: &mut Attack,
    ) -> Result<Vec<(u16, Presentation)>> {
        let init = self.initializer;
        let start = self.address - init.len() as u32;
        let initial_call = |target| {
            schedule::calls(init, start, target)
                .next()
                .context("missing finisher setup")
        };
        // The tint, two camera bounds and transition guard occupy the same
        // instruction sequence around the camera call in all six initializers.
        let tint_at = initial_call(0x42dfc0)?
            .checked_sub(0x84)
            .context("missing stage tint")?;
        let tint = &init[tint_at..];
        let red = tint
            .windows(7)
            .position(|w| w[0] == 0xc6 && w[2..6] == [0x4c, 0xe8, 0x10, 0])
            .context("missing stage color")?
            + 6;
        let bounds = resonance_content::battle_scene::CameraBounds {
            minimum_distance: image.float(pe::word(tint, 0x71)?)?,
            minimum_elevation: image.float(pe::word(tint, 0x5d)?)?,
        };
        let party_protection = pe::word(init, initial_call(0x463310)? - 6)?.try_into()?;
        attack.chain_at = None;
        attack.events.extend([
            (
                0,
                Event::TransitionProtection(pe::word(tint, 0xbd)?.try_into()?),
            ),
            (0, Event::ActionScene { party_protection }),
        ]);
        let mut track = vec![
            (
                0,
                Presentation::StageTint {
                    color: [tint[red], tint[red + 16], tint[red + 32]],
                    duration: pe::word(tint, 1)?.try_into()?,
                },
            ),
            (
                0,
                Presentation::Camera {
                    bounds,
                    duration: pe::word(tint, 0x7d)?.try_into()?,
                },
            ),
        ];

        let initial = effect(init, initial_call(0x489700)?)?;
        // Use the ordinary stored effect slot for a single program. Multi-stage
        // effects and sword attachments need the presentation track instead.
        let mut effects = self.calls(0x489700).peekable();
        if effects.peek().is_none() && self.calls(0x40cd10).next().is_none() {
            attack.effect = Some(initial);
            attack.skill_effects = true;
        } else {
            track.push((
                0,
                Presentation::SkillEffect {
                    member: initial,
                    bone: None,
                },
            ));
        }
        for call in effects {
            track.push((
                self.age(call)?,
                Presentation::SkillEffect {
                    member: effect(self.code, call)?,
                    bone: None,
                },
            ));
        }

        Ok(track)
    }

    fn weapons(
        &self,
        image: &pe::Image,
        track: &mut Vec<(u16, Presentation)>,
        events: &mut Vec<(u16, Event)>,
    ) -> Result<()> {
        let code = self.code;
        // Kratos and Lloyd equip a stored sword, then restore their equipment.
        let mut swaps = self.calls(0x43e600);
        if let Some(equip) = swaps.next() {
            let at = self.age(equip)?;
            track.push((at, Presentation::EquipSkillWeapon));
            let mut swords = self.calls(0x40cd10).peekable();
            if swords.peek().is_some() {
                track.push((
                    at,
                    Presentation::WeaponVisibility {
                        slot: WeaponSlot(1),
                        visible: false,
                    },
                ));
                // Each call to the sword helper plays its sound before looking up
                // the bone. Both swords get an effect on the restoration frame.
                let sound = positional_sound(image.slice(0x40cd17, 13)?)?;
                for call in swords {
                    let bone = image.text(pe::word(code, call - 4)?)?.to_ascii_lowercase();
                    let at = self.age(call)?;
                    events.push((at, sound.clone()));
                    track.push((
                        at,
                        Presentation::SkillEffect {
                            member: image.byte(0x40cd8f)?.into(),
                            bone: Some(bone),
                        },
                    ));
                }
            }
            let restore = swaps.next().context("missing weapon restoration")?;
            track.push((self.age(restore)?, Presentation::RestoreWeapons));
        }
        // The branch after testing the enemy flag gates the party write.
        // Crimson Devastation has separate visibility writes for enemies.
        for (i, op) in code.windows(9).enumerate() {
            if op[0] == 0x75 && op[2..8] == [0xc6, 0x86, 0x60, 0x35, 1, 0] {
                events.push((
                    self.age(i)?,
                    Event::ActionWeaponVisibility {
                        slot: WeaponSlot(0),
                        visible: op[8] != 0,
                    },
                ));
            }
        }

        Ok(())
    }

    fn cutins(
        &self,
        image: &pe::Image,
        track: &mut Vec<(u16, Presentation)>,
        events: &mut Vec<(u16, Event)>,
    ) -> Result<()> {
        let code = self.code;
        let (at, picture, line) = self.portrait(None)?;
        if let Some(line) = line {
            events.push((at, Event::Voice(crate::battle_voices::sound(line)?)));
        }
        let mut cutins = self.calls(0x460c10);
        let primary = cutins.next().context("missing portrait")?;
        let hold = code[primary.saturating_sub(28)..primary]
            .windows(5)
            .find(|w| w[..4] == [0x32, 0xd2, 0x8d, 0x41])
            .context("missing portrait hold")?[4];
        // The style-5 HUD decrements alpha every two ticks after its hold.
        let fade = (image.byte(0x451187)? as i8).unsigned_abs();
        ensure!(fade != 0, "missing portrait fade");
        let duration = u16::from(image.byte(0x451139)?) + 2 + 2 * 255u16.div_ceil(fade.into());
        let mut costume_images = std::collections::BTreeMap::new();
        if self.member == 148 {
            let costume = crate::titles::costume_key(
                symphonia_constants::PartyCharacterId::Kratos.into(),
                image.byte(0x40df65)?,
            )?;
            costume_images.insert(costume, 0);
        }
        track.push((
            at,
            Presentation::Cutin {
                image: picture,
                costume_images,
                duration,
                hold_ticks: hold.into(),
            },
        ));
        // Crimson Devastation also uses the second, tall portrait (style 3/4).
        for call in cutins {
            track.push((
                self.age(call)?,
                Presentation::Cutin {
                    image: 1,
                    costume_images: Default::default(),
                    duration: u16::from(image.byte(0x451583)?) + 2,
                    hold_ticks: pe::word(code, call - 4)?.try_into()?,
                },
            ));
        }

        Ok(())
    }
}
