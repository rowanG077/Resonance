//! Managed metadata values share the VM's ordinary locals and call frames.
use crate::{managed::PathStep, schema::Graph};
use serde_json::{Number, Value as Json};
use std::{borrow::Cow, collections::BTreeMap, sync::Arc};

const LIST_LIMIT: usize = 1_000_000;
const TEXT_LIMIT: usize = 64 * 1024 * 1024;

/// Cloning a container retains its children. A write copies only its edited path.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum Value {
    Null,
    Bool(bool),
    Number(Number),
    String(Arc<str>),
    List(Arc<Vec<Self>>),
    Map(Arc<BTreeMap<String, Self>>),
}

impl From<Json> for Value {
    fn from(value: Json) -> Self {
        match value {
            Json::Null => Self::Null,
            Json::Bool(value) => Self::Bool(value),
            Json::Number(value) => Self::Number(value),
            Json::String(value) => Self::String(value.into()),
            Json::Array(values) => {
                Self::List(Arc::new(values.into_iter().map(Self::from).collect()))
            }
            Json::Object(values) => Self::Map(Arc::new(
                values
                    .into_iter()
                    .map(|(key, value)| (key, Self::from(value)))
                    .collect(),
            )),
        }
    }
}
impl From<Value> for Json {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(value) => Self::Bool(value),
            Value::Number(value) => Self::Number(value),
            Value::String(value) => Self::String(value.to_string()),
            Value::List(values) => Self::Array(
                Arc::unwrap_or_clone(values)
                    .into_iter()
                    .map(Self::from)
                    .collect(),
            ),
            Value::Map(values) => Self::Object(
                Arc::unwrap_or_clone(values)
                    .into_iter()
                    .map(|(key, value)| (key, Self::from(value)))
                    .collect(),
            ),
        }
    }
}
impl Value {
    fn list(values: Vec<Self>) -> Result<Self, String> {
        if values.len() > LIST_LIMIT {
            return Err("list exceeds one million elements".into());
        }
        Ok(Self::List(Arc::new(values)))
    }
    fn string(value: String) -> Result<Self, String> {
        if value.len() > TEXT_LIMIT {
            return Err("string exceeds 64 MiB".into());
        }
        Ok(Self::String(value.into()))
    }
    fn float(value: f64) -> Result<Self, String> {
        Number::from_f64(value)
            .map(Self::Number)
            .ok_or_else(|| "floating-point result must be finite".into())
    }
    fn exact_float(&self) -> Result<f64, String> {
        if self
            .integer()
            .is_some_and(|value| value.abs() > (1_i128 << 53))
        {
            return Err("integer exceeds exact mixed floating-point range".into());
        }
        self.number().ok_or_else(|| "expected number".into())
    }

    pub fn unary(operation: crate::authored::UnaryOp, value: Self) -> Result<Self, String> {
        use crate::authored::UnaryOp::*;
        match (operation, value) {
            (Not, Self::Bool(value)) => Ok(Self::Bool(!value)),
            (NegI32, value) => Self::from_integer(-value.integer().ok_or("expected integer")?),
            (NegF32, value) => Self::float(-value.exact_float()?),
            (BitNot, value) => value.bit_not(true, 64),
            _ => Err("invalid unary operand".into()),
        }
    }

    pub fn bit_not(self, signed: bool, bits: u8) -> Result<Self, String> {
        let value = self.integer().ok_or("expected integer")?;
        if !(1..=64).contains(&bits) {
            return Err("integer width must be between 1 and 64 bits".into());
        }
        let max = (1_i128 << (bits - u8::from(signed))) - 1;
        let min = if signed { -max - 1 } else { 0 };
        if !(min..=max).contains(&value) {
            return Err("integer exceeds its declared domain".into());
        }
        Self::from_integer(if signed { !value } else { !value & max })
    }

    pub fn binary(
        operation: crate::authored::BinaryOp,
        left: Self,
        right: Self,
    ) -> Result<Self, String> {
        use crate::authored::BinaryOp::*;
        let compare = |order: std::cmp::Ordering| {
            Self::Bool(match operation {
                Eq | EqF32 => order.is_eq(),
                Ne | NeF32 => !order.is_eq(),
                LtI32 | LtF32 => order.is_lt(),
                LeI32 | LeF32 => !order.is_gt(),
                GtI32 | GtF32 => order.is_gt(),
                GeI32 | GeF32 => !order.is_lt(),
                _ => unreachable!(),
            })
        };
        let comparison = matches!(
            operation,
            Eq | Ne | LtI32 | LeI32 | GtI32 | GeI32 | EqF32 | NeF32 | LtF32 | LeF32 | GtF32 | GeF32
        );
        if let (Self::String(a), Self::String(b)) = (&left, &right) {
            if comparison {
                return Ok(compare(a.cmp(b)));
            }
            if operation == AddI32 {
                if a.len()
                    .checked_add(b.len())
                    .is_none_or(|len| len > TEXT_LIMIT)
                {
                    return Err("string exceeds 64 MiB".into());
                }
                return Self::string(format!("{a}{b}"));
            }
        }
        let floating = matches!(
            operation,
            AddF32
                | SubF32
                | MulF32
                | DivF32
                | RemF32
                | EqF32
                | NeF32
                | LtF32
                | LeF32
                | GtF32
                | GeF32
        );
        if !floating && let (Some(a), Some(b)) = (left.integer(), right.integer()) {
            if comparison {
                return Ok(compare(a.cmp(&b)));
            }
            let value = match operation {
                AddI32 | AddF32 => a.checked_add(b),
                SubI32 | SubF32 => a.checked_sub(b),
                MulI32 | MulF32 => a.checked_mul(b),
                DivI32 | DivF32 => a.checked_div(b),
                RemI32 | RemF32 => a.checked_rem(b),
                Shl | Shr => {
                    let shift = u32::try_from(b)
                        .ok()
                        .filter(|value| *value < 64)
                        .ok_or("shift count must be between 0 and 63")?;
                    Some(if operation == Shl {
                        a << shift
                    } else {
                        a >> shift
                    })
                }
                BitAnd => Some(a & b),
                BitOr => Some(a | b),
                BitXor => Some(a ^ b),
                _ => return Err("invalid integer operation".into()),
            }
            .ok_or("integer overflow or division by zero")?;
            return Self::from_integer(value);
        }
        if matches!((&left, &right), (Self::Number(_), Self::Number(_))) {
            let (a, b) = (left.exact_float()?, right.exact_float()?);
            if comparison {
                return Ok(compare(a.partial_cmp(&b).ok_or("nonfinite comparison")?));
            }
            let value = match operation {
                AddI32 | AddF32 => a + b,
                SubI32 | SubF32 => a - b,
                MulI32 | MulF32 => a * b,
                DivI32 | DivF32 | RemI32 | RemF32 if b == 0.0 => {
                    return Err("division by zero".into());
                }
                DivI32 | DivF32 => a / b,
                RemI32 | RemF32 => a % b,
                _ => return Err("invalid floating-point operation".into()),
            };
            return Self::float(value);
        }
        match operation {
            Eq => Ok(Self::Bool(left == right)),
            Ne => Ok(Self::Bool(left != right)),
            _ => Err("invalid binary operands".into()),
        }
    }

    pub fn builtin(
        operation: crate::managed::Builtin,
        mut args: Vec<Self>,
    ) -> Result<Self, String> {
        use crate::managed::Builtin::*;
        if args.len() != operation.arguments() {
            return Err("incorrect builtin argument count".into());
        }
        let value = args.remove(0);
        match operation {
            Len => Self::from_integer(match value {
                Self::List(values) => values.len(),
                Self::Map(values) => values.len(),
                Self::String(value) => value.chars().count(),
                _ => return Err("len requires list, map or string".into()),
            } as i128),
            Keys => match value {
                Self::Map(values) if values.len() <= LIST_LIMIT => Self::list(
                    values
                        .keys()
                        .map(|key| Self::String(key.as_str().into()))
                        .collect(),
                ),
                _ => Err("keys requires a map below one million entries".into()),
            },
            Values => match value {
                Self::Map(values) if values.len() <= LIST_LIMIT => {
                    Self::list(values.values().cloned().collect())
                }
                _ => Err("values requires a map below one million entries".into()),
            },
            Contains => Ok(Self::Bool(match value {
                Self::List(values) => values.contains(&args[0]),
                Self::Map(values) => values.contains_key(args[0].key()?.as_ref()),
                Self::String(value) => value.contains(args[0].text()?),
                _ => return Err("contains requires list, map or string".into()),
            })),
            Push => match value {
                Self::List(mut values) if values.len() < LIST_LIMIT => {
                    Arc::make_mut(&mut values).push(args.remove(0));
                    Ok(Self::List(values))
                }
                _ => Err("push requires a list below one million elements".into()),
            },
            Insert | Remove => match value {
                Self::List(mut values) => {
                    let index = args[0].index()?;
                    if operation == Insert {
                        if index > values.len() || values.len() >= LIST_LIMIT {
                            return Err("invalid list insertion".into());
                        }
                        Arc::make_mut(&mut values).insert(index, args.remove(1));
                    } else {
                        if index >= values.len() {
                            return Err("list index out of bounds".into());
                        }
                        Arc::make_mut(&mut values).remove(index);
                    }
                    Ok(Self::List(values))
                }
                Self::Map(mut values) => {
                    let key = args[0].key()?.into_owned();
                    if operation == Insert {
                        Arc::make_mut(&mut values).insert(key, args.remove(1));
                    } else if Arc::make_mut(&mut values).remove(&key).is_none() {
                        return Err(format!("missing key {key:?}"));
                    }
                    Ok(Self::Map(values))
                }
                _ => Err("insert/remove requires a list or map".into()),
            },
            Lowercase => Self::string(value.text()?.to_lowercase()),
            Uppercase => Self::string(value.text()?.to_uppercase()),
            Replace => {
                let (text, pattern, replacement) =
                    (value.text()?, args[0].text()?, args[1].text()?);
                let count = text.matches(pattern).count();
                let len = count
                    .checked_mul(replacement.len())
                    .and_then(|added| (text.len() - count * pattern.len()).checked_add(added));
                if len.is_none_or(|len| len > TEXT_LIMIT) {
                    return Err("replacement exceeds 64 MiB".into());
                }
                Self::string(text.replace(pattern, replacement))
            }
            Split => Self::list(
                value
                    .text()?
                    .split(args[0].text()?)
                    .take(LIST_LIMIT + 1)
                    .map(|part| Self::String(part.into()))
                    .collect(),
            ),
            Join => {
                let Self::List(values) = value else {
                    return Err("join requires a list".into());
                };
                let separator = args[0].text()?;
                let parts = values
                    .iter()
                    .map(Self::text)
                    .collect::<Result<Vec<_>, _>>()?;
                let len = parts
                    .iter()
                    .try_fold(0usize, |len, part| len.checked_add(part.len()))
                    .and_then(|len| {
                        separator
                            .len()
                            .checked_mul(parts.len().saturating_sub(1))
                            .and_then(|extra| len.checked_add(extra))
                    });
                if len.is_none_or(|len| len > TEXT_LIMIT) {
                    return Err("joined string exceeds 64 MiB".into());
                }
                Self::string(parts.join(separator))
            }
            ToString => match value {
                Self::String(_) => Ok(value),
                Self::Null => Self::string("null".into()),
                Self::Bool(value) => Self::string(value.to_string()),
                Self::Number(value) => Self::string(value.to_string()),
                _ => Err("to_string requires a scalar".into()),
            },
        }
    }

    pub fn integer(&self) -> Option<i128> {
        let Self::Number(value) = self else {
            return None;
        };
        value
            .as_i64()
            .map(i128::from)
            .or_else(|| value.as_u64().map(i128::from))
    }
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(value) => value.as_f64(),
            _ => None,
        }
    }
    pub fn from_integer(value: i128) -> Result<Self, String> {
        i64::try_from(value)
            .map(Number::from)
            .or_else(|_| u64::try_from(value).map(Number::from))
            .map(Self::Number)
            .map_err(|_| "integer exceeds its 64-bit domain".into())
    }
    pub fn text(&self) -> Result<&str, String> {
        match self {
            Self::String(value) => Ok(value),
            _ => Err("expected string".into()),
        }
    }
    pub fn key(&self) -> Result<Cow<'_, str>, String> {
        Ok(match self {
            Self::String(value) => Cow::Borrowed(value),
            Self::Bool(value) => Cow::Borrowed(if *value { "true" } else { "false" }),
            value if value.integer().is_some() => value.integer().unwrap().to_string().into(),
            _ => return Err("map key requires a string, integer or bool".into()),
        })
    }
    pub fn index(&self) -> Result<usize, String> {
        self.integer()
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| "index requires a nonnegative integer".into())
    }
    pub fn get(&self, key: &Self) -> Result<&Self, String> {
        match self {
            Self::List(values) => values
                .get(key.index()?)
                .ok_or_else(|| "list index out of bounds".into()),
            Self::Map(values) => values
                .get(key.key()?.as_ref())
                .ok_or_else(|| format!("missing key {:?}", key.key().unwrap())),
            _ => Err("indexing requires a list or map".into()),
        }
    }
    pub fn get_path(&self, path: &[PathStep<Self>], graph: &Graph) -> Result<Self, String> {
        path.iter()
            .try_fold(self.clone(), |value, step| match step {
                PathStep::Project(ty) => Ok(Self::from(graph.project(*ty, &value.into())?)),
                PathStep::Member(key) => value.get(key).cloned(),
            })
    }
    pub fn set_path(
        &mut self,
        path: &[PathStep<Self>],
        value: Self,
        graph: &Graph,
    ) -> Result<(), String> {
        let Some((step, tail)) = path.split_first() else {
            *self = value;
            return Ok(());
        };
        let key = match step {
            PathStep::Project(ty) => {
                let mut payload = Self::from(graph.project(*ty, &self.clone().into())?);
                payload.set_path(tail, value, graph)?;
                *self = Self::from(graph.construct(*ty, payload.into())?);
                return Ok(());
            }
            PathStep::Member(key) => key,
        };
        match self {
            Self::List(values) => Arc::make_mut(values)
                .get_mut(key.index()?)
                .ok_or_else(|| "list index out of bounds".to_owned())?
                .set_path(tail, value, graph),
            Self::Map(values) => {
                let key = key.key()?.into_owned();
                let values = Arc::make_mut(values);
                if tail.is_empty() {
                    values.insert(key, value);
                    Ok(())
                } else {
                    values
                        .get_mut(&key)
                        .ok_or_else(|| format!("missing key {key:?}"))?
                        .set_path(tail, value, graph)
                }
            }
            _ => Err("assignment requires a list or map".into()),
        }
    }
}
