//! Translate scenario constructors and properties into the live effect settings.
use super::{Emitter, Kind, PHASE_PROPERTY};
use crate::effect::BILLBOARD_LIMIT;
use symphonia_constants::{ActorProperty, EmitterRecipe};

macro_rules! setting {
    ($field:expr, $value:expr) => {
        setting!($field, $value, Ok::<i32, String>)
    };
    ($field:expr, $value:expr, $parse:expr) => {{
        let field = &mut $field;
        let previous = *field as i32;
        if let Some(value) = $value {
            *field = $parse(value)? as _;
        }
        Ok::<i32, String>(previous)
    }};
}

// The script slot, storage type and input rule form one declaration. Arrays
// list their slots in component order because several recipes interleave
// sizes and variations. State fields are never exposed to script writes.
macro_rules! parameters {
    ($name:ident { $($index:tt => $field:ident : $ty:ty $(=> $rule:ident)?,)+ }
        $(state { $($state:ident : $other:ty,)+ })?) => {
        #[derive(Debug, Clone, Default)]
        pub(super) struct $name {
            $(pub $field: $ty,)+
            $($(pub $state: $other,)+)?
        }
        impl $name {
            pub(super) fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
                $(parameters!(@slot slot, value, self.$field, $index $(, $rule)?);)+
                Ok(0)
            }
        }
    };
    (@slot $slot:ident, $v:ident, $field:expr, [$($i:literal),+] $(, $rule:ident)?) => {
        if let Some(axis) = [$($i),+].iter().position(|&i| i == $slot) {
            return parameters!(@set $field[axis], $v $(, $rule)?);
        }
    };
    (@slot $slot:ident, $v:ident, $field:expr, $i:literal $(, $rule:ident)?) => {
        if $slot == $i {
            return parameters!(@set $field, $v $(, $rule)?);
        }
    };
    (@set $field:expr, $v:ident, flag) => { super::native::flag(&mut $field, $v) };
    (@set $field:expr, $v:ident, whole_degrees) => { super::native::whole_degrees(&mut $field, $v) };
    (@set $field:expr, $v:ident, duration) => { super::native::duration(&mut $field, $v) };
    (@set $field:expr, $v:ident, hundredths) => { super::native::scaled(&mut $field, $v, 100.) };
    (@set $field:expr, $v:ident $(, $rule:ident)?) => {
        setting!($field, $v $(, super::native::$rule)?)
    };
}

impl Emitter {
    pub fn from_native(a: &[i32], assets: super::Assets) -> Result<Self, String> {
        if a.len() != 18 {
            return Err("invalid emitter arguments".into());
        }
        // Selectors 2 and 3 share the smoke variant of the fire emitter.
        let recipe = match a[5] {
            2 | 3 => EmitterRecipe::FireWithSmoke,
            id => EmitterRecipe::try_from(id).map_err(|_| format!("unsupported emitter {id}"))?,
        };
        let mut kind = Kind::new(recipe, assets)?;
        for (slot, &value) in a[8..].iter().enumerate() {
            kind.property(slot, Some(value))?;
        }
        Ok(Self {
            kind,
            phase: 0,
            age: 0,
        })
    }

    pub fn property(&mut self, property: i32, value: Option<i32>) -> Result<i32, String> {
        if property == PHASE_PROPERTY {
            return self.phase_property(value);
        }
        const FIRST_PARAMETER: i32 = ActorProperty::EmitterParameter0.raw() as i32;
        let Some(slot @ 0..10) = property
            .checked_sub(FIRST_PARAMETER)
            .and_then(|i| usize::try_from(i).ok())
        else {
            return Ok(0);
        };
        self.kind.property(slot, value)
    }

    fn phase_property(&mut self, value: Option<i32>) -> Result<i32, String> {
        let previous = i32::from(self.phase);
        let Some(value) = value else {
            return Ok(previous);
        };
        // Birth counters restart even when a script writes the current phase.
        // The delay selected at the start of charging survives edits to its template.
        let (last, name) = match &self.kind {
            Kind::Gathering(_) => (super::gathering::DONE, "gathering"),
            Kind::Seal(_) => (super::seal::DONE, "seal"),
            Kind::Column(_) => (super::column::DONE, "column"),
            Kind::Contract(_) => (super::contract::DONE, "contraction"),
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
        match (&mut self.kind, value) {
            (Kind::Stream(s), 1) if s.recipe == EmitterRecipe::Awakening => s.args[0] = 0,
            (Kind::Gathering(g), 1) => g.charge_ticks = g.delay,
            (Kind::Moving(motion), 0) => motion.velocity = None,
            (Kind::Arcing(motion), 0) => motion.path = None,
            (Kind::Contract(c), 0) => c.batches = 0,
            (Kind::Stream(s), 0) if s.recipe == EmitterRecipe::Smoke => s.emitted = 0,
            _ => {}
        }
        Ok(previous)
    }
}

impl super::rays::RisingOrbs {
    pub(super) fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
        match slot {
            0 => setting!(
                self.palette,
                value,
                if self.drifting {
                    PALETTE
                } else {
                    PALETTE_INDEX
                }
            ),
            1 => setting!(self.radius, value, NONNEGATIVE),
            2 => setting!(self.size, value),
            3 => setting!(self.variation, value, AT_LEAST_ONE),
            4 if self.destination.is_some() => flag(&mut self.field_fog, value),
            5 => setting!(self.speed_variation, value, AT_LEAST_ONE),
            6 if self.destination.is_some() => setting!(self.alpha, value, ALPHA),
            7 if self.destination.is_some() => {
                let previous = self.fade as i32;
                if let Some(v) = value {
                    self.fade = v.wrapping_mul(16) as i16 as f32 / 16.;
                }
                Ok(previous)
            }
            8 => setting!(self.interval, value, AT_LEAST_ONE),
            9 => {
                let old = i32::from(!self.preserve_particles);
                if let Some(v) = value {
                    self.preserve_particles = !self.drifting && v != 1;
                }
                Ok(old)
            }
            _ => Ok(0),
        }
    }
}
impl super::scatter::Scatter {
    pub(super) fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
        if let Some(cloud) = &mut self.cloud {
            return match slot {
                0 => setting!(self.palette, value, PALETTE_GROUP),
                1..=2 => setting!(self.size[slot - 1], value),
                3..=4 => setting!(self.lifetime[slot - 3], value, NONNEGATIVE),
                5..=6 => setting!(cloud.alpha[slot - 5], value, NONNEGATIVE),
                7..=8 => scaled(
                    &mut cloud.fade[slot - 7],
                    value.map(|v| i32::from(v as i16)),
                    16.,
                ),
                9 => flag(&mut cloud.cleanup, value),
                _ => Ok(0),
            };
        }
        match slot {
            0 => setting!(self.palette, value, |v| bounded(
                v,
                0,
                super::scatter::MAX_PALETTE
            )),
            1 => setting!(self.size[0], value),
            2 => setting!(self.variation[0], value, AT_LEAST_ONE),
            3 => setting!(self.size[1], value),
            4 => setting!(self.variation[1], value, AT_LEAST_ONE),
            5..=6 => duration(&mut self.lifetime[slot - 5], value),
            _ => Ok(0),
        }
    }
}
pub(super) fn whole_degrees(field: &mut f32, value: Option<i32>) -> Result<i32, String> {
    let old = (*field * 100.) as i32;
    if let Some(v) = value {
        *field = (v / 100) as f32;
    }
    Ok(old)
}
pub(super) fn flag(field: &mut bool, value: Option<i32>) -> Result<i32, String> {
    let previous = i32::from(*field);
    if let Some(v) = value {
        *field = v != 0;
    }
    Ok(previous)
}
pub(super) fn scaled(field: &mut f32, value: Option<i32>, divisor: f32) -> Result<i32, String> {
    let previous = (*field * divisor) as i32;
    if let Some(v) = value {
        *field = v as f32 / divisor;
    }
    Ok(previous)
}
pub(super) fn duration(field: &mut u32, value: Option<i32>) -> Result<i32, String> {
    let previous = field.saturating_sub(1) as i32;
    if let Some(v) = value {
        *field = NONNEGATIVE(v)? as u32 + 1;
    }
    Ok(previous)
}
pub(super) fn bounded(value: i32, min: i32, max: i32) -> Result<i32, String> {
    (min..=max)
        .contains(&value)
        .then_some(value)
        .ok_or_else(|| "invalid emitter settings".into())
}
// Constructor and runtime writes share both the rejection bounds and
// the handful of native slots that clamp or wrap instead.
pub(super) type Rule = fn(i32) -> Result<i32, String>;
const COLORS: i32 = resonance_content::effect::FIELD_PALETTE_COLORS as i32;
pub(super) const COUNT: Rule = |v| bounded(v, 0, BILLBOARD_LIMIT as i32);
pub(super) const CARDINAL_COUNT: Rule = |v| bounded(v, 0, 4);
pub(super) const POSITIVE: Rule = |v| bounded(v, 1, i32::MAX);
pub(super) const NONNEGATIVE: Rule = |v| bounded(v, 0, i32::MAX);
pub(super) const BYTE: Rule = |v| bounded(v, 0, 255);
pub(super) const PALETTE: Rule = |v| bounded(v, 0, 108);
pub(super) const PALETTE_INDEX: Rule = |v| bounded(v, 0, COLORS - 1);
pub(super) const PALETTE_GROUP: Rule = |v| bounded(v, 0, COLORS - 4);
pub(super) const AT_LEAST_ONE: Rule = |v| Ok(v.max(1));
pub(super) const AT_LEAST_ZERO: Rule = |v| Ok(v.max(0));
pub(super) const ALPHA: Rule = |v| Ok(v.clamp(0, 255));
pub(super) const CLUSTER: Rule = |v| Ok(v.clamp(1, 100));
// Settings with floating-point storage round on both writes and reads.
pub(super) const FLOAT: Rule = |v| Ok(v as f32 as i32);
pub(super) const SIZE: Rule = |v| FLOAT(NONNEGATIVE(v)?);
pub(super) const BOOL: Rule = |v| Ok(i32::from(v != 0));
pub(super) const SIGNED_SHORT: Rule = |v| Ok(i32::from(v as i16));
pub(super) const MAGNITUDE: Rule = |v| Ok(v.unsigned_abs() as i32);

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
        actor.emitter = Some(emitter);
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
    fn invalid_count_updates_leave_a_usable_emitter() {
        let mut emitter = recipe(60, &[4], false).unwrap();
        for count in [-1, 5, i32::MAX] {
            assert!(emitter.property(113, Some(count)).is_err());
            assert_eq!(emitter.property(113, None).unwrap(), 4);
        }
    }
}
