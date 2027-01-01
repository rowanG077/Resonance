//! Managed instructions extend the ordinary authored instruction stream.
use crate::{
    schema::{Graph, TypeId},
    value::Value,
};
use std::sync::Arc;

// A builtin's aliases must share the same stack effect at compile and run time.
macro_rules! builtins {
    ($($name:ident($count:literal) => $($path:literal)|+;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Builtin { $($name,)* }
        impl Builtin {
            pub fn resolve(name: &str) -> Option<Self> {
                match name {
                    $($($path)|+ => Some(Self::$name),)*
                    _ => None,
                }
            }
            pub fn arguments(self) -> usize {
                match self { $(Self::$name => $count,)* }
            }
        }
    };
}

builtins! {
    Len(1) => "std::len";
    Keys(1) => "std::map::keys";
    Values(1) => "std::map::values";
    Contains(2) => "std::map::contains" | "std::list::contains" | "std::string::contains";
    Push(2) => "std::list::push";
    Insert(3) => "std::map::insert" | "std::list::insert";
    Remove(2) => "std::map::remove" | "std::list::remove";
    Lowercase(1) => "std::string::lowercase";
    Uppercase(1) => "std::string::uppercase";
    Replace(3) => "std::string::replace";
    Split(2) => "std::string::split";
    Join(2) => "std::string::join";
    ToString(1) => "std::to_string";
}

impl Builtin {
    pub fn is_import(name: &str) -> bool {
        matches!(
            name,
            "std" | "std::map" | "std::list" | "std::string" | "std::map::new"
        ) || Self::resolve(name).is_some()
    }
}
/// Keep the field key or the already evaluated index beside the access.
/// Projection enters a constructor payload and rebuilds it on write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathStep {
    Field(Value),
    Index(u16),
    Project(TypeId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Instruction {
    NumericUnary {
        op: crate::authored::UnaryOp,
        ty: TypeId,
    },
    NumericBinary {
        op: crate::authored::BinaryOp,
        ty: TypeId,
    },
    Literal(Value),
    List(u16),
    Record(Arc<[String]>),
    Index,
    Project(TypeId),
    Construct(TypeId),
    Check(TypeId),
    Keys(TypeId),
    OptionTag,
    VariantTag(TypeId),
    Builtin(Builtin),
}
impl From<Instruction> for crate::Op {
    fn from(op: Instruction) -> Self {
        Self::Managed(op)
    }
}

#[derive(Clone, Debug)]
pub struct Module {
    pub graph: Arc<Graph>,
    pub result: TypeId,
}

impl crate::Program {
    pub fn managed_module(&self) -> Option<&Module> {
        self.authored()?.managed.as_ref()
    }
}
