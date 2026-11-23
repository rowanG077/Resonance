//! Typed field services for authored source, using the ordinary event dispatcher.
use crate::{
    GameWorld, ResourceLibrary,
    dialogue::{ResolvedMessage, TextToken},
    native::{DONE, Reply, answer},
    scheduler::{ChildStart, NativeHost},
    wait::Wait,
};
use symphonia_script::authored::{
    AssetReference, MessagePart, NativeDeclaration, ScreenRequest, TextReferenceKind, Type,
};
use symphonia_script::vm::Memory;
use symphonia_script::vm::{AuthoredBindings, Host, NativeBindings, NativeResult, NativeValue};
use symphonia_script::{
    NativeCall,
    authored::Type::{Bool, I32},
};

const ACTOR: Type = Type::Handle("game::actors::Actor");
const CHARACTER: Type = Type::Asset("game::characters::Character");
const ITEM: Type = Type::Asset("game::items::Item");

// Only expose meaningful engine cases. Packed encodings, sentinels and
// payloads have explicit script tags independent of the engine representation.
macro_rules! field_types {
    (@type $name:expr, record { $($field:ident: $ty:expr),+ $(,)? }) => {
        Type::Record {
            name: $name,
            fields: &[$(symphonia_script::authored::NativeField { name: stringify!($field), ty: $ty }),+],
        }
    };
    (@type $name:expr, enum { $($case:ident $(($($ty:expr),+))? = $tag:expr),+ $(,)? }) => {
        Type::Enum {
            name: $name,
            variants: &[$(symphonia_script::authored::NativeVariant {
                name: stringify!($case), tag: $tag, payload: &[$($($ty),+)?],
            }),+],
        }
    };
    (@type $name:expr, $kind:ident { $($case:ident),+ $(,)? }) => {
        field_types!(@type $name, enum { $($case = symphonia_constants::$kind::$case as i32),+ })
    };
    ($($id:ident: $module:ident :: $name:ident = $kind:ident $body:tt)*) => {
        $(const $id: Type = field_types!(@type
            concat!("game::", stringify!($module), "::", stringify!($name)), $kind $body
        );)*
    };
}

// A direct binding preserves the existing service's arguments and return value.
// Selectors, mixed results and operations with special lifetimes use an adapter.
macro_rules! field_api {
    (@suspends) => { false };
    (@suspends suspends) => { true };
    (@result) => { None::<Type> };
    (@result $result:expr) => { Some($result) };
    (@bind [$($ty:expr),*] $result:expr; $call:ident) => {{
        const CALL: NativeCall = NativeCall::$call;
        const PARAMS: &[Type] = &[$($ty),*];
        const {
            assert!(CALL.procedure().arguments.len() == PARAMS.len());
            assert!(CALL.procedure().returns_value.unwrap() == $result.is_some());
            // forward indexes one VM value per argument. Compound layouts
            // and mixed returns need an explicit adapter.
            $(assert!($ty.slots() == 1);)*
            if let Some(result) = $result {
                assert!(result.slots() == 1);
            }
        }
        |h, a, m| h.forward(CALL, a, m)
    }};
    (@bind $types:tt $result:expr; |$h:tt, $a:tt, $m:tt| $body:expr) => {
        |$h, $a, $m| $body
    };
    // Keep historical positional signatures unnamed, including their scalar ABI.
    (@register $api:ident, [scalar $($suspends:ident)?], $name:expr, ($($ty:expr),*), $result:expr; $body:expr) => {
        $api.function($name, &[$($ty),*], $result, field_api!(@suspends $($suspends)?), $body)
    };
    (@register $api:ident, [values $($suspends:ident)?], $name:expr, ($($ty:expr),*), $result:expr; $body:expr) => {
        $api.function_values($name, &[$($ty),*], $result, field_api!(@suspends $($suspends)?), $body)
    };
    (@register $api:ident, [$($suspends:ident)?], $name:expr, ($($param:ident : $ty:expr),* $(,)?), $result:expr; $($binding:tt)*) => {
        $api.named_function_values(
            $name, &[$(stringify!($param)),*], &[$($ty),*], $result,
            field_api!(@suspends $($suspends)?), field_api!(@bind [$($ty),*] $result; $($binding)*),
        )
    };
    ($($(#[$($attr:ident),+])? $module:ident :: $name:ident $params:tt
       $(-> $result:expr)? => $($call:ident)? $(|$h:tt, $a:tt, $m:tt| $body:expr)?;)*) => {
        pub(super) const fn register(api: AuthoredBindings<NativeHost<'_>>) -> AuthoredBindings<NativeHost<'_>> {
            $(
                let api = field_api!(@register api, [$($($attr)+)?],
                    concat!("game::", stringify!($module), "::", stringify!($name)),
                    $params, field_api!(@result $($result)?); $($call)? $(|$h, $a, $m| $body)?);
            )*
            api
        }
    };
}

mod actors;
mod battle;
mod camera;
mod exploration;
mod inventory;
mod media;
mod memory;
mod motion;
mod portraits;
mod services;
mod world;

pub fn native_declarations() -> Vec<NativeDeclaration> {
    native_signatures().map(|(decl, _)| decl).collect()
}

pub fn native_signatures() -> impl Iterator<Item = (NativeDeclaration, &'static [&'static str])> {
    NativeHost::AUTHORED_NATIVES.signatures()
}

impl<'a> NativeHost<'a> {
    fn script_string(&self, index: i32) -> Result<&'a str, String> {
        self.program
            .authored()
            .and_then(|module| {
                usize::try_from(index)
                    .ok()
                    .and_then(|index| module.strings.get(index))
            })
            .map(String::as_str)
            .ok_or_else(|| "string is missing from the authored module".into())
    }

    fn scenario(&mut self, call: NativeCall, args: &[NativeValue], memory: &mut Memory) -> Reply {
        // Original scenarios can stage a camera for the next field. Typed
        // controls always address the live view and leave that staging intact.
        let entry = match call {
            NativeCall::SetCameraOrbit
            | NativeCall::SetCameraEye
            | NativeCall::SetCameraTargetActor
            | NativeCall::SetCameraTargetOffset
            | NativeCall::SetCameraProperty
            | NativeCall::ResetCameraBounds => {
                self.world.camera = None;
                let rig = self.world.field_camera.get_or_insert_default();
                rig.stop_path();
                rig.entry.take()
            }
            NativeCall::GetCameraProperty | NativeCall::ConfigureCameraFog => {
                self.world.field_camera.get_or_insert_default().entry.take()
            }
            _ => None,
        };
        let result = Self::SCENARIO_NATIVES.invoke_values(call as u8, self, args, memory);
        if entry.is_some() {
            self.world.field_camera.get_or_insert_default().entry = entry;
        }
        result
    }

    fn forward(&mut self, call: NativeCall, args: &[NativeValue], memory: &mut Memory) -> Reply {
        let mut values = std::borrow::Cow::Borrowed(args);
        for &index in call.procedure().actors {
            values.to_mut()[index] = self.actor_id(args[index].as_scalar()?)?.into();
        }
        self.scenario(call, &values, memory)
    }

    pub(super) fn key<T: resonance_content::resources::Resource>(
        &self,
        value: &NativeValue,
    ) -> Result<resonance_content::resources::Key<T>, String> {
        if !matches!(value, NativeValue::Asset(_)) {
            return Err("authored resource argument requires a full key".into());
        }
        self.resources.key(value)
    }
}

impl Host for NativeHost<'_> {
    const NATIVES: NativeBindings<Self> = Self::SCENARIO_NATIVES;

    fn call_screen(
        &mut self,
        screen: &AssetReference,
        request: ScreenRequest,
    ) -> Result<(), String> {
        let key = self
            .key::<resonance_content::menu_screen::Screen>(&NativeValue::Asset(screen.clone()))?;
        self.queue_menu(crate::menu::Target::Script {
            key,
            input: Some(request.into()),
        })?;
        Ok(())
    }

    fn load_state(&self, name: &str) -> Result<Option<NativeValue>, String> {
        Ok(self.world.script_state.get(name).cloned())
    }
    fn store_state(&mut self, name: &str, value: NativeValue) -> Result<(), String> {
        self.world.script_state.insert(name.into(), value);
        Ok(())
    }
    fn resolve_asset(
        &self,
        declaration: &symphonia_script::authored::AssetDeclaration,
    ) -> Result<symphonia_script::authored::AssetReference, String> {
        self.resources
            .namespace()?
            .asset_reference(&declaration.kind, &declaration.path)
            .map_err(|e| e.to_string())
    }
    fn validate_asset(
        &self,
        reference: &symphonia_script::authored::AssetReference,
        kind: &str,
    ) -> Result<(), String> {
        self.resources
            .namespace()?
            .validate_asset_type(kind, reference)
            .map_err(|e| e.to_string())
    }
    fn native_asset_resolver(&self) -> Option<&dyn symphonia_script::vm::NativeAssetResolver> {
        Some(self.resources)
    }
    const AUTHORED_NATIVES: AuthoredBindings<Self> = {
        let bindings = AuthoredBindings::<Self>::new();
        let bindings = exploration::register(bindings);
        let bindings = actors::register(bindings);
        let bindings = memory::register(bindings);
        let bindings = media::register(bindings);
        let bindings = services::register(bindings);
        let bindings = battle::register(bindings);
        let bindings = camera::register(bindings);
        let bindings = world::register(bindings);
        let bindings = motion::register(bindings);
        let bindings = inventory::register(bindings);
        portraits::register(bindings)
    };

    fn spawn_values(&mut self, function: u16, arguments: &[NativeValue]) -> Result<i32, String> {
        let function = self
            .program
            .authored()
            .and_then(|module| module.functions.get(usize::from(function)))
            .filter(|function| function.is_task)
            .ok_or("spawn target is not a task")?;
        let entry = function.entry;
        self.queue_child(
            entry,
            ChildStart::Task {
                program: self.program.clone(),
                arguments: arguments.to_vec(),
            },
        )
    }

    fn join_values(&mut self, handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
        self.join_child(handle)
    }
}

impl NativeHost<'_> {
    fn notice(&mut self, arguments: &[NativeValue], flags: u16) -> Reply {
        let text = self.message(arguments)?;
        let operation = self.world.show_notice(
            ResolvedMessage {
                tokens: vec![TextToken::Text { text }],
            },
            flags,
        )?;
        self.suspend(Wait::Complete(operation))
    }

    fn text_reference(
        &self,
        kind: TextReferenceKind,
        value: &NativeValue,
    ) -> Result<String, String> {
        match kind {
            TextReferenceKind::Character => {
                let key = self.key::<resonance_content::characters::Entry>(value)?;
                self.resources
                    .names(self.world)
                    .characters
                    .get(&key)
                    .cloned()
                    .ok_or_else(|| format!("character name {key} is unavailable"))
            }
            TextReferenceKind::Item => {
                let key = self.key::<resonance_content::items::Entry>(value)?;
                self.resources
                    .text
                    .items
                    .get(&key)
                    .cloned()
                    .ok_or_else(|| format!("item name {key} is unavailable"))
            }
        }
    }

    fn message(&self, arguments: &[NativeValue]) -> Result<String, String> {
        resolve_message(self.program, arguments, usize::MAX, |kind, value| {
            self.text_reference(kind, value)
        })
    }

    fn wait_ticks(&mut self, duration: u32) -> Reply {
        if duration == 0 {
            return DONE;
        }
        let tick = self
            .world
            .tick
            .checked_add(duration)
            .ok_or("field wait clock overflow")?;
        self.suspend(Wait::Tick(tick))
    }
}

fn flag(value: i32) -> Result<u16, String> {
    value.try_into().map_err(|_| "invalid story flag ID".into())
}

/// Resolve a verified authored Message, using the active host for names.
/// Bound each append so repeated substitutions cannot exceed the caller's budget.
pub fn resolve_message(
    program: &symphonia_script::Program,
    arguments: &[NativeValue],
    max_bytes: usize,
    reference: impl Fn(TextReferenceKind, &NativeValue) -> Result<String, String>,
) -> Result<String, String> {
    let module = program.authored().ok_or("expected an authored program")?;
    let (id, substitutions) = arguments.split_first().ok_or("missing message ID")?;
    let id = u32::try_from(id.as_scalar()?).map_err(|_| "invalid message ID")?;
    let literal = module
        .texts
        .get(id as usize)
        .ok_or("message is missing from the authored module")?;
    let limit = "expanded message exceeds text budget";
    let Some(template) = module.templates.get(&id) else {
        return (literal.len() <= max_bytes)
            .then(|| literal.clone())
            .ok_or_else(|| limit.into());
    };
    let values = template
        .parameters
        .iter()
        .zip(substitutions)
        .map(|(parameter, value)| match parameter.ty {
            Type::I32 => Ok(value.as_scalar()?.to_string()),
            Type::TextReference { kind, .. } => reference(kind, value),
            _ => Err("unsupported message substitution type".into()),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut text = String::new();
    for part in &template.parts {
        let span = match part {
            MessagePart::Text(literal) => literal,
            MessagePart::Argument(index) => values
                .get(usize::from(*index))
                .ok_or("message substitution is missing")?,
        };
        if span.len() > max_bytes - text.len() {
            return Err(limit.into());
        }
        text.push_str(span);
    }
    Ok(text)
}
