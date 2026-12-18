//! Managed instructions extend the ordinary authored instruction stream.
use crate::{
    schema::{Graph, TypeId},
    value::Value,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Len,
    Keys,
    Values,
    Contains,
    Push,
    Insert,
    Remove,
    Lowercase,
    Uppercase,
    Replace,
    Split,
    Join,
    ToString,
}
impl Builtin {
    pub fn resolve(name: &str) -> Option<Self> {
        Some(match name {
            "std::len" => Self::Len,
            "std::map::keys" => Self::Keys,
            "std::map::values" => Self::Values,
            "std::map::contains" | "std::list::contains" | "std::string::contains" => {
                Self::Contains
            }
            "std::list::push" => Self::Push,
            "std::map::insert" | "std::list::insert" => Self::Insert,
            "std::map::remove" | "std::list::remove" => Self::Remove,
            "std::string::lowercase" => Self::Lowercase,
            "std::string::uppercase" => Self::Uppercase,
            "std::string::replace" => Self::Replace,
            "std::string::split" => Self::Split,
            "std::string::join" => Self::Join,
            "std::to_string" => Self::ToString,
            _ => return None,
        })
    }
    pub fn is_import(name: &str) -> bool {
        matches!(
            name,
            "std" | "std::map" | "std::list" | "std::string" | "std::map::new"
        ) || Self::resolve(name).is_some()
    }
    pub fn arguments(self) -> usize {
        match self {
            Self::Insert | Self::Replace => 3,
            Self::Contains | Self::Push | Self::Remove | Self::Split | Self::Join => 2,
            _ => 1,
        }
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
    ReadPath {
        local: u16,
        path: u32,
    },
    WritePath {
        local: u16,
        path: u32,
    },
    Project(TypeId),
    Construct(TypeId),
    Check(TypeId),
    Keys(TypeId),
    OptionTag,
    VariantTag(TypeId),
    Builtin(Builtin),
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
