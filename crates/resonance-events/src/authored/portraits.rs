//! Scene-owned portrait actors, with names local to their declared resource.
use super::*;
use resonance_content::skit::{PortraitAsset, document::portraits::Document};

const ACTOR: Type = Type::Handle("game::portraits::Actor");

impl NativeHost<'_> {
    fn portrait(
        &mut self,
        handle: i32,
    ) -> Result<(&mut crate::skit::Portrait, &PortraitAsset), String> {
        let portrait = self
            .world
            .skit
            .as_mut()
            .ok_or("portrait service outside a skit")?
            .portraits
            .values_mut()
            .find(|p| p.authored_handle == Some(handle))
            .ok_or("portrait actor is stale")?;
        let asset = self
            .resources
            .skits
            .as_ref()
            .ok_or("skit catalogue missing")?
            .portraits
            .get(&portrait.resource)
            .ok_or("portrait is not prepared")?;
        Ok((portrait, asset))
    }
    fn portrait_name(&self, index: i32) -> Result<String, String> {
        self.program
            .authored()
            .and_then(|module| {
                usize::try_from(index)
                    .ok()
                    .and_then(|index| module.strings.get(index))
            })
            .cloned()
            .ok_or_else(|| "portrait name is missing from the authored module".into())
    }
}
fn coordinate(bits: i32) -> Result<f32, String> {
    let value = f32::from_bits(bits as u32);
    if value.is_finite() {
        Ok(value)
    } else {
        Err("portrait coordinate must be finite".into())
    }
}
pub(super) const fn register(
    bindings: NativeBindings<NativeHost<'_>>,
) -> NativeBindings<NativeHost<'_>> {
    bindings
        .function_values(
            "game::portraits::create",
            &[
                Type::Asset("game::portraits::Portrait"),
                Type::F32,
                Type::F32,
            ],
            Some(ACTOR),
            false,
            |host, args, _| {
                let key = host.key::<Document>(&args[0])?;
                let catalogue = host
                    .resources
                    .skits
                    .as_ref()
                    .ok_or("skit catalogue missing")?;
                let resource = catalogue.portrait_handle(&key).map_err(|e| e.to_string())?;
                let asset = catalogue
                    .portraits
                    .get(&resource)
                    .ok_or("portrait is not prepared")?;
                let position = [
                    coordinate(args[1].as_scalar()?)?,
                    coordinate(args[2].as_scalar()?)?,
                ];
                let slot = host
                    .world
                    .skit
                    .as_ref()
                    .and_then(crate::skit::Scene::free_portrait_slot)
                    .ok_or("portrait service outside a skit or all actor slots occupied")?;
                let handle = host.world.allocate_effect()?;
                let mut portrait = crate::skit::Portrait::new(handle, resource, asset);
                portrait.position = [position[0], position[1], 0.];
                portrait.drawn_position = position;
                host.world
                    .skit
                    .as_mut()
                    .unwrap()
                    .portraits
                    .insert(slot, portrait);
                Ok(NativeResult::Continue(Some(handle)))
            },
        )
        .function(
            "game::portraits::remove",
            &[ACTOR],
            None,
            false,
            |host, args, _| {
                host.portrait(args[0])?;
                host.world
                    .skit
                    .as_mut()
                    .unwrap()
                    .portraits
                    .retain(|_, p| p.authored_handle != Some(args[0]));
                Ok(NativeResult::Continue(None))
            },
        )
        .function(
            "game::portraits::state",
            &[ACTOR, Type::String],
            None,
            false,
            |host, args, _| {
                let name = host.portrait_name(args[1])?;
                let (portrait, asset) = host.portrait(args[0])?;
                portrait
                    .select_state(asset, &name)
                    .map_err(|e| e.to_string())?;
                Ok(NativeResult::Continue(None))
            },
        )
        .function(
            "game::portraits::track",
            &[ACTOR, Type::String],
            None,
            false,
            |host, args, _| {
                let name = host.portrait_name(args[1])?;
                let (portrait, asset) = host.portrait(args[0])?;
                portrait
                    .play_track(asset, &name)
                    .map_err(|e| e.to_string())?;
                Ok(NativeResult::Continue(None))
            },
        )
        .function(
            "game::portraits::layer",
            &[ACTOR, Type::String, Type::I32, Type::I32],
            None,
            false,
            |host, args, _| {
                let name = host.portrait_name(args[1])?;
                let position = [
                    i16::try_from(args[2])
                        .map_err(|_| "portrait layer X exceeds signed coordinates")?,
                    i16::try_from(args[3])
                        .map_err(|_| "portrait layer Y exceeds signed coordinates")?,
                ];
                let (portrait, asset) = host.portrait(args[0])?;
                portrait
                    .copy_layer(asset, &name, position)
                    .map_err(|e| e.to_string())?;
                Ok(NativeResult::Continue(None))
            },
        )
        .function(
            "game::portraits::position",
            &[ACTOR, Type::F32, Type::F32],
            None,
            false,
            |host, args, _| {
                let position = [coordinate(args[1])?, coordinate(args[2])?];
                let portrait = host.portrait(args[0])?.0;
                portrait.position[..2].copy_from_slice(&position);
                portrait.drawn_position = position;
                Ok(NativeResult::Continue(None))
            },
        )
}
