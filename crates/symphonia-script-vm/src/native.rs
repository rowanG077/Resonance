//! Static native bindings. Signatures and handlers are registered together.
use crate::{ARGUMENT_STACK_LIMIT, Memory};
use symphonia_script::authored::{AssetDeclaration, AssetReference, NativeDeclaration};

/// Original numeric operands and stable resource identities occupy distinct domains.
pub use symphonia_script::authored::ScriptValue as NativeValue;
pub type NativeRegisters = [NativeValue; 6];
pub trait NativeAssetResolver {
    fn matches_native(&self, asset: &AssetReference, number: i32) -> Result<bool, String>;
    fn project_native(&self, asset: &AssetReference) -> Result<i32, String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeSignature {
    pub arguments: usize,
    pub returns_value: bool,
}
#[derive(Debug, Clone)]
pub enum NativeResult {
    Continue(Option<i32>),
    Resource(NativeValue),
    /// An original native branch returns without pushing its declared value.
    NoStackValue,
    /// Immediate fixed-layout authored result, flattened in declaration order.
    Values(Vec<i32>),
    TypedValues(Vec<NativeValue>),
    Suspend,
}
pub type NativeHandler<H> = fn(&mut H, &[i32], &mut Memory) -> Result<NativeResult, String>;

pub type NativeValueHandler<H> =
    fn(&mut H, &[NativeValue], &mut Memory) -> Result<NativeResult, String>;
pub(crate) enum Handler<H> {
    Scalar(NativeHandler<H>),
    Values(NativeValueHandler<H>),
}

pub struct NativeBinding<H> {
    pub signature: NativeSignature,
    pub declaration: Option<NativeDeclaration>,
    pub(crate) handler: Handler<H>,
}
/// One slot per bytecode ID; unregistered calls fail before consuming arguments.
/// Build in a host's associated constant: no allocation or runtime registration.
pub struct NativeBindings<H> {
    entries: [Option<NativeBinding<H>>; 256],
}
impl<H> NativeBindings<H> {
    pub const fn new() -> Self {
        Self {
            entries: [const { None }; 256],
        }
    }
    /// Duplicate IDs are errors, including when this builder is evaluated at compile time.
    pub const fn register(
        self,
        opcode: u8,
        arguments: usize,
        returns_value: bool,
        handler: NativeHandler<H>,
    ) -> Self {
        self.register_handler(opcode, arguments, returns_value, Handler::Scalar(handler))
    }
    pub const fn register_values(
        self,
        opcode: u8,
        arguments: usize,
        returns_value: bool,
        handler: NativeValueHandler<H>,
    ) -> Self {
        self.register_handler(opcode, arguments, returns_value, Handler::Values(handler))
    }
    const fn register_handler(
        mut self,
        opcode: u8,
        arguments: usize,
        returns_value: bool,
        handler: Handler<H>,
    ) -> Self {
        assert!(
            self.entries[opcode as usize].is_none(),
            "duplicate native binding"
        );
        assert!(
            arguments <= ARGUMENT_STACK_LIMIT,
            "native arguments exceed the VM stack"
        );
        self.entries[opcode as usize] = Some(NativeBinding {
            signature: NativeSignature {
                arguments,
                returns_value,
            },
            declaration: None,
            handler,
        });
        self
    }
    /// Use the same declaration when checking source and registering execution.
    pub const fn register_typed(
        self,
        declaration: NativeDeclaration,
        handler: NativeHandler<H>,
    ) -> Self {
        self.register_declaration(declaration, Handler::Scalar(handler))
    }
    pub const fn register_typed_values(
        self,
        declaration: NativeDeclaration,
        handler: NativeValueHandler<H>,
    ) -> Self {
        self.register_declaration(declaration, Handler::Values(handler))
    }
    const fn register_declaration(
        self,
        declaration: NativeDeclaration,
        handler: Handler<H>,
    ) -> Self {
        assert!(
            match declaration.result {
                Some(ty) =>
                    matches!(
                        ty.native_result_slots(),
                        Some(1..=symphonia_script::authored::VALUE_SLOT_LIMIT)
                    ) && !(ty.aggregate() && declaration.suspends),
                None => true,
            },
            "native result must have a bounded layout; aggregate results cannot suspend or contain messages"
        );
        let mut bindings = self.register_handler(
            declaration.opcode,
            declaration.argument_slots(),
            declaration.result.is_some(),
            handler,
        );
        bindings.entries[declaration.opcode as usize]
            .as_mut()
            .unwrap()
            .declaration = Some(declaration);
        bindings
    }
    /// Allocate a host-local opcode; authored source names and handlers stay together.
    pub const fn function(
        self,
        name: &'static str,
        parameters: &'static [symphonia_script::authored::Type],
        result: Option<symphonia_script::authored::Type>,
        suspends: bool,
        handler: NativeHandler<H>,
    ) -> Self {
        self.declare_function(name, parameters, result, suspends, Handler::Scalar(handler))
    }
    pub const fn function_values(
        self,
        name: &'static str,
        parameters: &'static [symphonia_script::authored::Type],
        result: Option<symphonia_script::authored::Type>,
        suspends: bool,
        handler: NativeValueHandler<H>,
    ) -> Self {
        self.declare_function(name, parameters, result, suspends, Handler::Values(handler))
    }
    const fn declare_function(
        self,
        name: &'static str,
        parameters: &'static [symphonia_script::authored::Type],
        result: Option<symphonia_script::authored::Type>,
        suspends: bool,
        handler: Handler<H>,
    ) -> Self {
        let mut opcode = 0;
        while opcode < self.entries.len() && self.entries[opcode].is_some() {
            opcode += 1;
        }
        assert!(opcode < self.entries.len(), "native binding table is full");
        self.register_declaration(
            NativeDeclaration {
                name,
                opcode: opcode as u8,
                parameters,
                result,
                suspends,
            },
            handler,
        )
    }
    pub fn declarations(&self) -> impl Iterator<Item = NativeDeclaration> + '_ {
        self.entries
            .iter()
            .filter_map(|entry| entry.as_ref()?.declaration)
    }
    pub fn invoke_values(
        &self,
        opcode: u8,
        host: &mut H,
        arguments: &[NativeValue],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        let binding = self
            .get(opcode)
            .ok_or_else(|| format!("native {opcode:#x} unavailable"))?;
        if binding.signature.arguments != arguments.len() {
            return Err(format!(
                "native {opcode:#x} expects {} arguments",
                binding.signature.arguments
            ));
        }
        match &binding.handler {
            Handler::Values(handler) => handler(host, arguments, memory),
            Handler::Scalar(handler) => {
                let mut scalar = [0; ARGUMENT_STACK_LIMIT];
                for (to, from) in scalar.iter_mut().zip(arguments) {
                    *to = from.as_scalar()?;
                }
                handler(host, &scalar[..arguments.len()], memory)
            }
        }
    }
    pub fn invoke(
        &self,
        opcode: u8,
        host: &mut H,
        arguments: &[i32],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        let values = arguments
            .iter()
            .copied()
            .map(NativeValue::Scalar)
            .collect::<Vec<_>>();
        self.invoke_values(opcode, host, &values, memory)
    }
    pub fn get(&self, opcode: u8) -> Option<&NativeBinding<H>> {
        self.entries[usize::from(opcode)].as_ref()
    }
}
impl<H> Default for NativeBindings<H> {
    fn default() -> Self {
        Self::new()
    }
}
/// The host owns the ABI and state; the interpreter only invokes registered handlers.
/// An empty table is useful for pure expressions with no native capabilities.
pub trait Host: Sized {
    const NATIVES: NativeBindings<Self> = NativeBindings::new();
    const AUTHORED_NATIVES: NativeBindings<Self> = NativeBindings::new();
    fn native_asset_resolver(&self) -> Option<&dyn NativeAssetResolver> {
        None
    }
    /// Persistent values are keyed by their source module and declaration name.
    fn load_state(&self, _name: &str) -> Result<Option<NativeValue>, String> {
        Err("persistent script state is unavailable".into())
    }
    fn store_state(&mut self, _name: &str, _value: NativeValue) -> Result<(), String> {
        Err("persistent script state is read-only or unavailable".into())
    }
    fn resolve_asset(&self, _declaration: &AssetDeclaration) -> Result<AssetReference, String> {
        Err("authored asset declarations are unavailable".into())
    }
    fn validate_asset(&self, _asset: &AssetReference, _kind: &str) -> Result<(), String> {
        Err("authored assets are unavailable".into())
    }
    /// Admit a child of the currently running task. The host owns scheduling.
    fn spawn(&mut self, _function: u16, _arguments: &[i32]) -> Result<i32, String> {
        Err("this host does not support child tasks".into())
    }
    fn spawn_values(&mut self, function: u16, arguments: &[NativeValue]) -> Result<i32, String> {
        self.spawn(
            function,
            &arguments
                .iter()
                .map(NativeValue::as_scalar)
                .collect::<Result<Vec<_>, _>>()?,
        )
    }
    /// Consume a completed owned child, or report a pending join. Completion
    /// later reaches the same VM through `complete_task`.
    fn join(&mut self, _handle: i32) -> Result<Option<Vec<i32>>, String> {
        Err("this host does not support child task joins".into())
    }
    fn join_values(&mut self, handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
        self.join(handle)
            .map(|values| values.map(|values| values.into_iter().map(NativeValue::from).collect()))
    }
}
