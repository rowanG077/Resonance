//! Translate scenario constructors and properties into the live effect settings.
use super::{Emitter, PHASE_PROPERTY};
use crate::effect::BILLBOARD_LIMIT;
use symphonia_constants::{
    ActorProperty,
    EmitterRecipe::{self, *},
};

// Each row follows the ten editable slots in the scenario ABI. Omitted
// trailing slots and gaps read as zero and ignore writes. The constructor
// runs exactly the same conversions as a live property edit.
#[derive(Clone, Copy)]
enum Input {
    Skip,
    Int,
    Float,
    Size,
    Positive,
    Natural,
    AtLeastOne,
    AtLeastZero,
    CardinalCount,
    Count,
    Byte,
    Color,
    Group,
    Palette,
    Alpha,
    Cluster,
    Flag,
    Short,
    LowByte,
    Magnitude,
    Orientation,
    FixedAlpha,
    FixedFade,
    Degrees,
    Hundredths,
    Cleanup,
    AlwaysClear,
}
use Input::*;

fn slots(recipe: EmitterRecipe) -> &'static [Input] {
    match recipe {
        Fire | FireWithSmoke | Awakening => &[Size],
        Splash | FilledSplash => &[
            Color, Natural, Natural, Positive, Positive, Float, Alpha, Float, Float, Natural,
        ],
        VioletProjectile | WhiteProjectile => &[
            Int, Size, Skip, Skip, Float, Float, Float, Float, Float, Float,
        ],
        ColorChangingProjectile | ColorChangingProjectileWithImpact => &[
            Int, Size, Skip, Float, Float, Float, Float, Float, Float, Float,
        ],
        PaletteProjectile => &[
            Int, Color, Size, Skip, Float, Float, Float, Float, Float, Float,
        ],
        Gathering | SparkFlash => &[Natural],
        Glow => &[Color, Int, Skip, Skip, Skip, Skip, Skip, Skip, Skip, Flag],
        Scatter => &[
            Group, Float, AtLeastOne, Float, AtLeastOne, Natural, Natural,
        ],
        Portal => &[Color, Size, Skip, Skip, Skip, Skip, Skip, Skip, Skip, Flag],
        RisingOrbs => &[
            Color, Size, Float, AtLeastOne, Skip, AtLeastOne, Skip, Skip, AtLeastOne, Cleanup,
        ],
        DriftingOrbs => &[
            Palette,
            Size,
            Float,
            AtLeastOne,
            Skip,
            AtLeastOne,
            Skip,
            Skip,
            AtLeastOne,
            AlwaysClear,
        ],
        DestinationOrbs => &[
            Palette,
            Size,
            Float,
            AtLeastOne,
            Flag,
            AtLeastOne,
            Alpha,
            FixedFade,
            AtLeastOne,
            AlwaysClear,
        ],
        Crown => &[Color, Float, Float],
        Rain | ConvergingShafts | Spiral | Quake | Flash => &[],
        Mote => &[Int, Float, Skip, Skip, Float, Float, Float],
        Charge => &[Color, Positive, Flag, Int, Float, Float, Float],
        Column | ExpandingColumn => &[Color, Float, Count, Int, Skip, Float, Natural, Float],
        Smoke => &[
            Natural, Positive, Natural, Natural, Float, Float, Natural, Alpha, Skip, Short,
        ],
        RisingSmoke => &[
            Natural, Natural, Natural, Natural, Float, Float, Natural, Alpha, Natural,
        ],
        Flame => &[
            Natural, Color, LowByte, LowByte, LowByte, Skip, Skip, Skip, Skip, Flag,
        ],
        Shafts => &[
            Palette, AtLeastOne, Float, Float, AtLeastOne, Float, AtLeastOne, Float, Cluster,
        ],
        Convergence => &[Color, Float, Float, AtLeastZero, AtLeastOne],
        Aura => &[Palette, Float],
        Burst => &[
            Skip, Skip, Skip, Float, Positive, Float, Skip, Float, Float, Float,
        ],
        Contract => &[
            Color, Float, Natural, Positive, Float, Float, Float, Int, Short, Float,
        ],
        Ray => &[Color, Float, Skip, Skip, Float, Float, Float],
        TwinTrail => &[Palette, Float, Float, FixedAlpha, Short],
        Bloom => &[Color, Natural, Count, Float, AtLeastOne, Float, AtLeastOne],
        TargetedStars => &[Group, Natural, Float, Natural, Float, Float, Float, Natural],
        Inward => &[
            Palette, Natural, Count, Degrees, Int, Skip, Skip, Skip, Int, Int,
        ],
        Lightning => &[Color, Natural, Natural],
        TwinGlow => &[Skip, Int, Int, Float, Float],
        Explosion => &[Color, Float, Natural, Count, Int],
        FilledStars => &[
            Color, Size, Float, Natural, Natural, Natural, Alpha, Short, Positive,
        ],
        RadialSpray | Cylinder => &[Color],
        Travel | TravelWithAfterimages => &[Color, Int, Int, Int, Float, Float, Float],
        Rising => &[
            Color, Size, Float, AtLeastOne, Float, AtLeastOne, Byte, AtLeastOne, Magnitude, Natural,
        ],
        Seal => &[Group, Float, Float, Natural, Float],
        ModelTrail => &[Skip, Natural, Skip, Skip, Float, Float, Float],
        Fireball => &[Size, Positive, Skip, Skip, Float, Float, Float],
        Stars => &[
            Color, Size, Float, Natural, Skip, Natural, Flag, Natural, Positive,
        ],
        AttachedTrail => &[
            Palette,
            Float,
            Natural,
            Float,
            Alpha,
            Flag,
            Float,
            Positive,
            Orientation,
        ],
        LinearTrail => &[Color, Float, Natural, Short, Float, Float, Float],
        PlanarLights => &[
            Natural, Natural, Float, Natural, Alpha, FixedFade, Positive, Float,
        ],
        ChargedTrail => &[Skip, Float, Skip, Float, Float, Float, Float],
        Cloud => &[
            Group, Float, Float, Natural, Natural, Natural, Natural, Short, Short, Flag,
        ],
        Cardinal => &[CardinalCount],
        Embers => &[Natural, Float, Natural],
        RisingCircle => &[Float, Float, Natural, Natural, Natural],
        Orbiting | ExpandingOrbit => &[
            Float, Count, Float, Natural, Float, Float, Float, Float, Float, Float,
        ],
        ChargedRay => &[
            Group, Float, AtLeastOne, AtLeastOne, Float, Float, Float, Float, AtLeastOne,
            Hundredths,
        ],
        Sheet | BurstSheet => &[
            Color, Float, Natural, Float, Float, Alpha, Float, Float, Count,
        ],
        SoftBurst => &[
            Count, Natural, AtLeastOne, Float, AtLeastOne, AtLeastOne, AtLeastOne,
        ],
    }
}

impl Input {
    fn store(self, v: i32) -> Result<i32, String> {
        const COLORS: i32 = resonance_content::effect::FIELD_PALETTE_COLORS as i32;
        let bounded = |min, max| {
            (min..=max)
                .contains(&v)
                .then_some(v)
                .ok_or("invalid emitter settings")
        };
        Ok(match self {
            Skip => 0,
            Int | FixedFade | Hundredths => v,
            Float => v as f32 as i32,
            Size => bounded(0, i32::MAX)? as f32 as i32,
            Positive => bounded(1, i32::MAX)?,
            Natural => bounded(0, i32::MAX)?,
            Count => bounded(0, BILLBOARD_LIMIT as i32)?,
            CardinalCount => bounded(0, 4)?,
            Byte => bounded(0, 255)?,
            Palette => bounded(0, 108)?,
            Color => bounded(0, COLORS - 1)?,
            Group => bounded(0, COLORS - 4)?,
            AtLeastOne => v.max(1),
            AtLeastZero => v.max(0),
            Alpha => v.clamp(0, 255),
            Cluster => v.clamp(1, 100),
            Flag => i32::from(v != 0),
            Short => i32::from(v as i16),
            LowByte => i32::from(v as u8),
            Magnitude => v.unsigned_abs() as i32,
            Orientation => bounded(0, 1).map_err(|_| "invalid sprite orientation")?,
            FixedAlpha => (v / 16).clamp(0, 255) * 16,
            Degrees => v / 100,
            Cleanup => i32::from(v == 1),
            AlwaysClear => 1,
        })
    }

    fn read(self, v: i32) -> i32 {
        match self {
            Degrees => (v as f32 * 100.) as i32,
            Hundredths => (v as f32 / 100. * 100.) as i32,
            FixedFade => fixed_fade(v) as i32,
            _ => v,
        }
    }
}

pub(super) fn fixed_fade(v: i32) -> f32 {
    v.wrapping_mul(16) as i16 as f32 / 16.
}

impl Emitter {
    pub fn from_native(a: &[i32], assets: super::Assets) -> Result<Self, String> {
        if a.len() != 18 {
            return Err("invalid emitter arguments".into());
        }
        // Selectors 2 and 3 share the smoke variant of the fire emitter.
        let recipe = match a[5] {
            2 | 3 => FireWithSmoke,
            id => EmitterRecipe::try_from(id).map_err(|_| format!("unsupported emitter {id}"))?,
        };
        match recipe {
            Cylinder => {
                assets.textures[0].ok_or("cylinder texture 0 is not bound")?;
                assets.textures[1].ok_or("cylinder texture 1 is not bound")?;
            }
            DestinationOrbs => {
                assets
                    .rising_light_destination
                    .ok_or("light destination is not cooked")?;
            }
            WhiteProjectile => {
                assets.textures[0].ok_or("projectile impact texture is not bound")?;
            }
            _ => {}
        }
        let mut emitter = Self::new(recipe, assets);
        for ((target, rule), &value) in emitter.args.iter_mut().zip(slots(recipe)).zip(&a[8..]) {
            *target = rule.store(value)?;
        }
        Ok(emitter)
    }

    pub fn property(&mut self, property: i32, value: Option<i32>) -> Result<i32, String> {
        if property == PHASE_PROPERTY {
            return self.phase_property(value);
        }
        const FIRST: i32 = ActorProperty::EmitterParameter0.raw() as i32;
        let slot = property.wrapping_sub(FIRST) as usize;
        let Some(&rule) = slots(self.recipe).get(slot) else {
            return Ok(0);
        };
        // Most flights expose their live displacement in the original target words.
        if (4..=6).contains(&slot)
            && self.recipe != LinearTrail
            && let Some(v) = &mut self.velocity
        {
            let field = &mut v[slot - 4];
            let old = *field as i32;
            if let Some(value) = value {
                *field = value as f32;
            }
            return Ok(old);
        }
        let old = rule.read(self.args[slot]);
        if let Some(value) = value {
            self.args[slot] = rule.store(value)?;
        }
        Ok(old)
    }

    fn phase_property(&mut self, value: Option<i32>) -> Result<i32, String> {
        let previous = i32::from(self.phase);
        let Some(value) = value else {
            return Ok(previous);
        };
        let (last, name) = match self.recipe {
            Gathering => (super::gathering::DONE, "gathering"),
            Seal => (super::seal::DONE, "seal"),
            Column | ExpandingColumn => (super::column::DONE, "column"),
            Contract => (super::contract::DONE, "contraction"),
            _ => (4, ""),
        };
        if !(0..=i32::from(last)).contains(&value) {
            return Err(if name.is_empty() {
                "invalid emitter settings".into()
            } else {
                format!("invalid {name} phase")
            });
        }
        self.phase = value as u8;
        self.age = 0;
        // Restart the live flight or batch, keeping editable templates intact.
        match (self.recipe, value) {
            (Awakening, 1) => self.args[0] = 0,
            (Gathering, 1) => self.charge_ticks = self.args[0] as u32,
            (Contract | Smoke, 0) => self.emitted = 0,
            (ChargedRay, _) => {}
            (_, 0) => {
                self.velocity = None;
                self.path = None;
            }
            _ => {}
        }
        Ok(previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Actor, GameWorld, ResourceLibrary, emitter::Assets};

    fn recipe(
        id: i32,
        settings: &[i32],
        single_tick_column_stacks: bool,
    ) -> Result<Emitter, String> {
        let mut args = [0; 18];
        args[0] = 500;
        args[5] = id;
        args[8..8 + settings.len()].copy_from_slice(settings);
        Emitter::from_native(
            &args,
            Assets {
                single_tick_column_stacks,
                ..Default::default()
            },
        )
    }

    fn scene(emitter: Emitter, speed: f32) -> GameWorld {
        let mut world = GameWorld::default();
        world.random_state = 1;
        let mut actor = Actor::empty([0.; 3]);
        actor.set_movement_speed(speed);
        actor.emitter = Some(Box::new(emitter));
        world.insert_actor(500, actor);
        world
    }

    fn emit(world: &mut GameWorld, tick: u32) {
        world.tick = tick;
        world.effect_tick = tick;
        world
            .step_emitter(500, &ResourceLibrary::default())
            .unwrap();
    }
    #[test]
    fn emitters_reject_invalid_palettes_without_losing_their_settings() {
        for (preset, maximum) in [(13, 106), (26, 108), (27, 109), (36, 106), (49, 106)] {
            let mut live = recipe(preset, &[33], false).unwrap();
            for palette in [-1, maximum + 1, i32::MAX] {
                symphonia_script::observe!(format_args!("preset {preset}, palette {palette}");
                    recipe(preset, &[palette], false).is_err();
                    live.property(113, Some(palette)).is_err();
                    live.property(113, None).unwrap() => 33;
                );
            }
            live.property(113, Some(maximum)).unwrap();
            // Emit into the real palette to check every generated color.
            let mut world = scene(live, 0.);
            for tick in 0..30 {
                emit(&mut world, tick);
            }
        }
    }

    #[test]
    fn stationary_column_layers_follow_the_authored_overlap() -> Result<(), String> {
        for column in [EmitterRecipe::Column, EmitterRecipe::ExpandingColumn] {
            let id = i32::from(column.raw());
            for (single_tick_column_stacks, layers) in [(false, 120), (true, 60)] {
                let column = recipe(id, &[48, 250, 60, 15, 0, 4], single_tick_column_stacks)?;
                let mut world = scene(column, 0.);
                for tick in 0..2 {
                    world.tick = tick;
                    world.step_billboards(tick);
                    emit(&mut world, tick);
                }
                let discs = &world.effects.billboards;
                symphonia_script::observe!(format_args!("column {id}, single tick {single_tick_column_stacks}");
                    discs.len() => layers;
                    discs.values().all(|disc| disc.rgba[3] == 15);
                );
            }
        }
        Ok(())
    }

    #[test]
    fn changing_seal_opacity_preserves_its_descent() {
        let seal = recipe(31, &[33, 20, 60, 1, 10, 20, 20, 255], false).unwrap();
        let mut world = scene(seal, -2.);
        for tick in 0..=5 {
            if tick == 2 {
                let actor = world.actors.get_mut(&500).unwrap();
                let emitter = actor.emitter.as_mut().unwrap();
                emitter.property(120, Some(128)).unwrap();
            }
            emit(&mut world, tick);
        }
        assert_eq!(world.actors[&500].position, [0., 0., -48.]);
        let particles = &world.effects.billboards;
        let latest = particles
            .values()
            .next_back()
            .expect("expected a descending sprite");
        assert_eq!(latest.rgba[3], 128);
    }

    #[test]
    fn orbit_trails_reuse_drawn_slots_on_the_next_frame() -> Result<(), String> {
        use crate::effect::{BillboardEffect, RefractionPulse};
        let inward = recipe(38, &[33, 20, 2, 100, 5], false)?;
        let mut world = scene(inward, 1.);
        world.effects.emit_billboard(BillboardEffect {
            lifetime: 1,
            ..Default::default()
        })?;
        world
            .effects
            .emit_refraction(RefractionPulse::ripple([0.; 3], 0, 1))?;
        emit(&mut world, 0);
        world.emit_orbit_trails()?;
        // Sprites and refractions occupy 0 and 1 for their last draw. Only
        // the two trails submitted beyond both leading orbs appear today.
        let trails = world
            .effects
            .billboards
            .values()
            .skip(3)
            .map(|p| (p.draw_order, p.born))
            .collect::<Vec<_>>();
        assert_eq!(trails, [(0, 1), (1, 1), (4, 0), (5, 0)]);
        Ok(())
    }

    #[test]
    fn invalid_count_updates_leave_a_usable_emitter() {
        let mut emitter = recipe(60, &[4], false).unwrap();
        for count in [-1, 5, i32::MAX] {
            assert!(emitter.property(113, Some(count)).is_err());
            assert_eq!(emitter.property(113, None).unwrap(), 4);
        }
    }
}
