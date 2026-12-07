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
#[derive(Clone, Debug)]
pub enum PathStep<K> {
    Member(K),
    /// Enter a constructor payload for indexing, and rebuild its wire representation on write.
    Project(TypeId),
}
#[derive(Clone, Debug)]
pub enum Selector {
    Field(Arc<str>),
    Index(u16),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instruction {
    NumericUnary {
        op: crate::authored::UnaryOp,
        ty: TypeId,
    },
    NumericBinary {
        op: crate::authored::BinaryOp,
        ty: TypeId,
    },
    Literal(u32),
    List(u16),
    Record(u32),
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
    pub literals: Vec<Value>,
    pub records: Vec<Vec<String>>,
    pub paths: Vec<Vec<PathStep<Selector>>>,
}

impl crate::Program {
    pub fn managed_module(&self) -> Option<&Module> {
        self.authored()?.managed.as_ref()
    }
}

impl Module {
    pub(crate) fn valid_path(&self, local: u16, path: u32) -> bool {
        let local_slot = |slot: u16| usize::from(slot) < crate::authored::LOCAL_SLOT_LIMIT;
        local_slot(local)
            && self.paths.get(path as usize).is_some_and(|path| {
                path.iter().all(|step| match step {
                    PathStep::Project(ty) => self.graph.contains(*ty),
                    PathStep::Member(Selector::Index(slot)) => local_slot(*slot),
                    PathStep::Member(Selector::Field(_)) => true,
                })
            })
    }

    /// Check every index that will be dereferenced at execution, including
    /// selectors that read dynamic member keys from a local.
    pub(crate) fn accepts(&self, op: Instruction) -> bool {
        use Instruction::*;
        match op {
            Literal(index) => (index as usize) < self.literals.len(),
            Record(index) => (index as usize) < self.records.len(),
            NumericUnary { ty, .. }
            | NumericBinary { ty, .. }
            | Project(ty)
            | Construct(ty)
            | Check(ty)
            | Keys(ty)
            | VariantTag(ty) => self.graph.contains(ty),
            _ => true,
        }
    }
}
