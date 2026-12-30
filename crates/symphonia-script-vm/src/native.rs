//! Static native bindings. Signatures and handlers are registered together.
use crate::{ARGUMENT_STACK_LIMIT, Memory};
use symphonia_script::authored::{
    AssetDeclaration, AssetReference, NativeDeclaration, ScreenRequest, State, Type,
    VALUE_SLOT_LIMIT,
};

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
    // Authoring metadata stays out of the ABI matched by Vm::validate_bindings.
    parameter_names: &'static [&'static str],
    pub(crate) handler: Handler<H>,
}
/// The scenario ABI has one slot per byte. Authored programs have a separate,
/// wider namespace. Both tables are built in the host's associated constants.
pub struct NativeBindings<H, const N: usize = 256> {
    entries: [Option<NativeBinding<H>>; N],
    next_free: usize,
}
pub type AuthoredBindings<H> = NativeBindings<H, 1024>;

impl<H, const N: usize> NativeBindings<H, N> {
    pub const fn new() -> Self {
        Self {
            entries: [const { None }; N],
            next_free: 0,
        }
    }
    const fn register_handler(
        mut self,
        opcode: usize,
        arguments: usize,
        returns_value: bool,
        declaration: Option<NativeDeclaration>,
        parameter_names: &'static [&'static str],
        handler: Handler<H>,
    ) -> Self {
        assert!(opcode < N, "native binding exceeds table capacity");
        assert!(self.entries[opcode].is_none(), "duplicate native binding");
        assert!(
            arguments <= ARGUMENT_STACK_LIMIT,
            "native arguments exceed the VM stack"
        );
        self.entries[opcode] = Some(NativeBinding {
            signature: NativeSignature {
                arguments,
                returns_value,
            },
            declaration,
            parameter_names,
            handler,
        });
        // Explicit and automatic IDs can be mixed. Visit each occupied slot once.
        while self.next_free < N && self.entries[self.next_free].is_some() {
            self.next_free += 1;
        }
        self
    }
}
impl<H> NativeBindings<H> {
    /// Duplicate IDs are errors, including when this builder is evaluated at compile time.
    pub const fn register(
        self,
        opcode: u8,
        arguments: usize,
        returns_value: bool,
        handler: NativeHandler<H>,
    ) -> Self {
        self.register_handler(
            opcode as usize,
            arguments,
            returns_value,
            None,
            &[],
            Handler::Scalar(handler),
        )
    }
    pub const fn register_values(
        self,
        opcode: u8,
        arguments: usize,
        returns_value: bool,
        handler: NativeValueHandler<H>,
    ) -> Self {
        self.register_handler(
            opcode as usize,
            arguments,
            returns_value,
            None,
            &[],
            Handler::Values(handler),
        )
    }
    pub fn get(&self, opcode: u8) -> Option<&NativeBinding<H>> {
        self.entries[usize::from(opcode)].as_ref()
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
        binding.invoke(host, arguments, memory)
    }
}
// Keep the scalar and resource-aware builders identical. The handler type
// must be concrete so a closure can coerce to a function pointer in a const.
macro_rules! authored_functions {
    ($variant:ident, $handler:ident, $typed:ident, $function:ident, $named:ident) => {
        pub const fn $typed(self, declaration: NativeDeclaration, handler: $handler<H>) -> Self {
            self.register_declaration(declaration, &[], Handler::$variant(handler))
        }

        pub const fn $function(
            self,
            name: &'static str,
            parameters: &'static [Type],
            result: Option<Type>,
            suspends: bool,
            handler: $handler<H>,
        ) -> Self {
            let declaration = self.declare(name, parameters, result, suspends);
            self.$typed(declaration, handler)
        }

        pub const fn $named(
            self,
            name: &'static str,
            names: &'static [&'static str],
            parameters: &'static [Type],
            result: Option<Type>,
            suspends: bool,
            handler: $handler<H>,
        ) -> Self {
            assert!(
                names.len() == parameters.len(),
                "expected one name per native parameter"
            );
            let declaration = self.declare(name, parameters, result, suspends);
            self.register_declaration(declaration, names, Handler::$variant(handler))
        }
    };
}

impl<H> AuthoredBindings<H> {
    /// Borrow the promoted constant even for hosts with non-static lifetimes.
    /// No table is materialized on the VM stack for validation or dispatch.
    pub fn for_host<'a>() -> &'a Self
    where
        H: Host,
    {
        &H::AUTHORED_NATIVES
    }

    pub fn get(&self, opcode: u16) -> Option<&NativeBinding<H>> {
        self.entries.get(usize::from(opcode))?.as_ref()
    }
    authored_functions!(
        Scalar,
        NativeHandler,
        register_typed,
        function,
        named_function
    );
    authored_functions!(
        Values,
        NativeValueHandler,
        register_typed_values,
        function_values,
        named_function_values
    );

    /// Explicit opcodes may already occupy slots in the table.
    const fn declare(
        &self,
        name: &'static str,
        parameters: &'static [Type],
        result: Option<Type>,
        suspends: bool,
    ) -> NativeDeclaration {
        assert!(
            self.next_free < self.entries.len(),
            "native binding table is full"
        );
        NativeDeclaration {
            name,
            opcode: self.next_free as u16,
            parameters,
            result,
            suspends,
        }
    }

    const fn register_declaration(
        self,
        declaration: NativeDeclaration,
        names: &'static [&'static str],
        handler: Handler<H>,
    ) -> Self {
        assert!(
            match declaration.result {
                Some(ty) =>
                    matches!(ty.native_result_slots(), Some(1..=VALUE_SLOT_LIMIT))
                        && (!declaration.suspends || ty.slots() == 1),
                None => true,
            },
            "native result must have a bounded layout; multi-slot results cannot suspend, and results cannot contain messages"
        );
        self.register_handler(
            declaration.opcode as usize,
            declaration.argument_slots(),
            declaration.result.is_some(),
            Some(declaration),
            names,
            handler,
        )
    }
    pub fn declarations(&self) -> impl Iterator<Item = NativeDeclaration> + '_ {
        self.signatures().map(|(declaration, _)| declaration)
    }
    /// Parameter names, when present, are in source order before values are flattened.
    pub fn signatures(
        &self,
    ) -> impl Iterator<Item = (NativeDeclaration, &'static [&'static str])> + '_ {
        self.entries
            .iter()
            .flatten()
            .filter_map(|binding| Some((binding.declaration?, binding.parameter_names)))
    }
}
impl<H> NativeBinding<H> {
    pub(crate) fn invoke(
        &self,
        host: &mut H,
        arguments: &[NativeValue],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        match &self.handler {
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
}
impl<H, const N: usize> Default for NativeBindings<H, N> {
    fn default() -> Self {
        Self::new()
    }
}
/// The host owns the ABI and state; the interpreter only invokes registered handlers.
/// An empty table is useful for pure expressions with no native capabilities.
pub trait Host: Sized {
    const NATIVES: NativeBindings<Self> = NativeBindings::new();
    const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::new();
    /// Optional scratch space for hosts that consume or produce std::text::Text.
    /// During Vm::run this contains the VM's handles. Use the same field on
    /// each call and copy any text the host needs after the run.
    fn text_store(&mut self) -> Option<&mut crate::TextStore> {
        None
    }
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
    /// Menu slots are addressed by their compiled declaration. A fresh
    /// instance or visit reads the declared default until the first write.
    fn load_menu_state(&self, _slot: &State) -> Result<Option<i32>, String> {
        Err("menu state is unavailable".into())
    }
    fn store_menu_state(&mut self, _slot: &State, _value: i32) -> Result<(), String> {
        Err("menu state is read-only or unavailable".into())
    }
    fn resolve_asset(&self, _declaration: &AssetDeclaration) -> Result<AssetReference, String> {
        Err("authored asset declarations are unavailable".into())
    }
    fn validate_asset(&self, _asset: &AssetReference, _kind: &str) -> Result<(), String> {
        Err("authored assets are unavailable".into())
    }
    /// Start a typed screen. Its reply must be delivered through `Vm::complete_screen`.
    fn call_screen(
        &mut self,
        _screen: &AssetReference,
        _request: ScreenRequest,
    ) -> Result<(), String> {
        Err("typed screen calls are unavailable".into())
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
