//! Named conversations use the same suspended field-to-skit handoff as originals.
use super::*;

pub(super) const fn register(
    bindings: AuthoredBindings<NativeHost<'_>>,
) -> AuthoredBindings<NativeHost<'_>> {
    bindings
        .function_values(
            "game::skits::play",
            &[Type::Asset("game::skits::Skit"), Type::Bool],
            None,
            true,
            |host, args, _| {
                let key = host.key::<resonance_content::skit::document::Definition>(&args[0])?;
                let catalogue = host
                    .resources
                    .skits
                    .as_ref()
                    .ok_or("skit catalogue missing")?;
                catalogue.definitions.get(&key).map_err(|e| e.to_string())?;
                let skippable = args[1].as_scalar()? != 0;
                if host.world.skit_request.is_some() || host.world.skit.is_some() {
                    return Err("nested skit request".into());
                }
                let operation = host.operations.begin()?;
                let operation = host
                    .world
                    .queue_skit(key, skippable, false, Some(operation))?;
                *host.wait = Some(Wait::Complete(operation));
                Ok(NativeResult::Suspend)
            },
        )
        .function_values(
            "game::skits::subtitle",
            &[Type::Message],
            None,
            false,
            |host, args, _| {
                let text = host.message(args)?;
                let scene = host.world.skit.as_mut().ok_or("subtitle outside a skit")?;
                scene.set_subtitle(text, host.world.tick);
                Ok(NativeResult::Continue(None))
            },
        )
}
