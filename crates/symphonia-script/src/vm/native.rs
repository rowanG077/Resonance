//! Static native bindings. Signatures and handlers are registered together.
use super::{ARGUMENT_STACK_LIMIT, Memory};
use crate::authored::{
    AssetDeclaration, AssetReference, NativeDeclaration, ScreenRequest, State, Type,
    VALUE_SLOT_LIMIT,
};

/// Original numeric operands and stable resource identities occupy distinct domains.
pub use crate::authored::ScriptValue as NativeValue;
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
    Continue(Option<NativeValue>),
    /// An original native branch returns without pushing its declared value.
    NoStackValue,
    /// Immediate fixed-layout authored result, flattened in declaration order.
    Values(Vec<NativeValue>),
    Suspend,
}
impl NativeResult {
    pub fn value(value: impl Into<NativeValue>) -> Self {
        Self::Continue(Some(value.into()))
    }

    pub fn words(words: impl IntoIterator<Item = i32>) -> Self {
        Self::Values(words.into_iter().map(Into::into).collect())
    }
}
type Callback<H, T> = fn(&mut H, &[T], &mut Memory) -> Result<NativeResult, String>;
pub enum NativeHandler<H> {
    Scalar(Callback<H, i32>),
    Values(Callback<H, NativeValue>),
}
pub struct NativeBinding<H, Signature = NativeSignature> {
    pub signature: Signature,
    pub(super) handler: NativeHandler<H>,
}
/// Each host promotes its tables to constants. Scenario slots carry only
/// their word counts. Authored slots retain their complete, typed ABI.
pub struct NativeBindings<H, Signature = NativeSignature, const N: usize = 256> {
    entries: [Option<NativeBinding<H, Signature>>; N],
    next_free: usize,
}
pub type AuthoredBindings<H> = NativeBindings<H, NativeDeclaration, 1024>;

impl<H, S: Copy, const N: usize> NativeBindings<H, S, N> {
    pub const fn new() -> Self {
        Self {
            entries: [const { None }; N],
            next_free: 0,
        }
    }
    const fn insert(
        mut self,
        opcode: usize,
        arguments: usize,
        signature: S,
        handler: NativeHandler<H>,
    ) -> Self {
        assert!(opcode < N, "native binding exceeds table capacity");
        assert!(self.entries[opcode].is_none(), "duplicate native binding");
        assert!(
            arguments <= ARGUMENT_STACK_LIMIT,
            "native arguments exceed the VM stack"
        );
        self.entries[opcode] = Some(NativeBinding { signature, handler });
        // Explicit and automatic IDs can be mixed. Visit each occupied slot once.
        while self.next_free < N && self.entries[self.next_free].is_some() {
            self.next_free += 1;
        }
        self
    }
}
impl<H> NativeBindings<H> {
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
        binding.handler.invoke(host, arguments, memory)
    }
    pub const fn register(
        self,
        opcode: u8,
        arguments: usize,
        returns_value: bool,
        handler: Callback<H, i32>,
    ) -> Self {
        self.insert(
            opcode as usize,
            arguments,
            NativeSignature {
                arguments,
                returns_value,
            },
            NativeHandler::Scalar(handler),
        )
    }
    pub const fn register_values(
        self,
        opcode: u8,
        arguments: usize,
        returns_value: bool,
        handler: Callback<H, NativeValue>,
    ) -> Self {
        self.insert(
            opcode as usize,
            arguments,
            NativeSignature {
                arguments,
                returns_value,
            },
            NativeHandler::Values(handler),
        )
    }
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

    pub fn get(&self, opcode: u16) -> Option<&NativeBinding<H, NativeDeclaration>> {
        self.entries.get(usize::from(opcode))?.as_ref()
    }
    pub const fn register_typed(
        self,
        declaration: NativeDeclaration,
        handler: Callback<H, i32>,
    ) -> Self {
        self.register_declaration(declaration, NativeHandler::Scalar(handler))
    }
    pub const fn register_typed_values(
        self,
        declaration: NativeDeclaration,
        handler: Callback<H, NativeValue>,
    ) -> Self {
        self.register_declaration(declaration, NativeHandler::Values(handler))
    }
    /// Assign a free opcode while linking the script declaration and its handler.
    pub const fn function(
        self,
        name: &'static str,
        names: Option<&'static [&'static str]>,
        parameters: &'static [Type],
        result: Option<Type>,
        suspends: bool,
        handler: NativeHandler<H>,
    ) -> Self {
        if let Some(names) = names {
            assert!(
                names.len() == parameters.len(),
                "expected one name per native parameter"
            );
        }
        let declaration = NativeDeclaration {
            name,
            opcode: self.next_free as u16,
            parameters,
            parameter_names: match names {
                Some(names) => names,
                None => &[],
            },
            result,
            suspends,
        };
        self.register_declaration(declaration, handler)
    }

    const fn register_declaration(
        self,
        declaration: NativeDeclaration,
        handler: NativeHandler<H>,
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
        self.insert(
            declaration.opcode as usize,
            declaration.argument_slots(),
            declaration,
            handler,
        )
    }
    pub fn declarations(&self) -> impl Iterator<Item = NativeDeclaration> + '_ {
        self.entries
            .iter()
            .flatten()
            .map(|binding| binding.signature)
    }
}
impl<H> NativeHandler<H> {
    pub(crate) fn invoke(
        &self,
        host: &mut H,
        arguments: &[NativeValue],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        match self {
            NativeHandler::Values(handler) => handler(host, arguments, memory),
            NativeHandler::Scalar(handler) => {
                let mut scalar = [0; ARGUMENT_STACK_LIMIT];
                for (to, from) in scalar.iter_mut().zip(arguments) {
                    *to = from.as_scalar()?;
                }
                handler(host, &scalar[..arguments.len()], memory)
            }
        }
    }
}
impl<H, S: Copy, const N: usize> Default for NativeBindings<H, S, N> {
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
    fn text_store(&mut self) -> Option<&mut super::TextStore> {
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
    fn spawn_values(&mut self, _function: u16, _arguments: &[NativeValue]) -> Result<i32, String> {
        Err("this host does not support child tasks".into())
    }
    /// Consume a completed owned child, or report a pending join. Completion
    /// later reaches the same VM through `complete_task_values`.
    fn join_values(&mut self, _handle: i32) -> Result<Option<Vec<NativeValue>>, String> {
        Err("this host does not support child task joins".into())
    }
}
