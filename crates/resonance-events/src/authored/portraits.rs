//! Scene-owned portrait actors, with names local to their declared resource.
use super::*;
use resonance_content::skit::document::portraits::Document;

const ACTOR: Type = Type::Handle("game::portraits::Actor");

impl NativeHost<'_> {
    fn portrait(&mut self, handle: i32) -> Result<&mut crate::skit::Portrait, String> {
        self.world
            .portrait_scene()?
            .portraits
            .values_mut()
            .find(|p| p.authored_handle == Some(handle))
            .ok_or_else(|| "portrait actor is stale".into())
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

field_api! {
    #[values]
    portraits::create(Type::Asset("game::portraits::Portrait"), Type::F32, Type::F32) -> ACTOR => |host, args, _| {
        let key = host.key::<Document>(&args[0])?;
        let catalogue = host.resources.skit_catalogue()?;
        let resource = catalogue.portrait_handle(&key).script()?;
        let asset = catalogue
            .portrait(resource)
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
        let handle = host.world.effects.allocate_effect()?;
        let mut portrait = crate::skit::Portrait::new(handle, resource, asset, position);
        portrait.authored_handle = Some(handle);
        portrait.timeline = catalogue.native_portraits.default_timeline(&key);
        if portrait.timeline.is_some() {
            portrait.counters = host.world.portrait_counters();
        }
        host.world.portrait_scene()?.portraits.insert(slot, portrait);
        answer(handle)
    };
    #[scalar]
    portraits::remove(ACTOR) => |host, args, _| {
        let portraits = &mut host.world.portrait_scene()?.portraits;
        let before = portraits.len();
        portraits.retain(|_, p| p.authored_handle != Some(args[0]));
        if portraits.len() == before { return Err("portrait actor is stale".into()); }
        DONE
    };
    #[scalar]
    portraits::talking(ACTOR, Bool) => |host, args, _| {
        host.portrait(args[0])?.set_talking(args[1] != 0);
        DONE
    };
    #[scalar]
    portraits::track(ACTOR, Type::String) => |host, args, _| {
        let name = host.script_string(args[1])?;
        let catalogue = host.resources.skit_catalogue()?;
        let portrait = host.portrait(args[0])?;
        let (asset, _) = portrait.source(catalogue).script()?;
        portrait
            .play_track(asset, name)
            .script()?;
        DONE
    };
    #[scalar]
    portraits::layer(ACTOR, Type::String, I32, I32) => |host, args, _| {
        let name = host.script_string(args[1])?;
        let [x,y]=[args[2],args[3]].map(i16::try_from);
        let position = [
            x.map_err(|_| "portrait layer X exceeds signed coordinates")?,
            y.map_err(|_| "portrait layer Y exceeds signed coordinates")?,
        ];
        let catalogue = host.resources.skit_catalogue()?;
        let portrait = host.portrait(args[0])?;
        let (asset, recipe) = portrait.source(catalogue).script()?;
        portrait
            .copy_layer(asset, recipe, name, position)
            .script()?;
        DONE
    };
    #[scalar]
    portraits::position(ACTOR, Type::F32, Type::F32) => |host, args, _| {
        let position = [coordinate(args[1])?, coordinate(args[2])?];
        let portrait = host.portrait(args[0])?;
        portrait.position[..2].copy_from_slice(&position);
        portrait.drawn_position = position;
        DONE
    };
}
