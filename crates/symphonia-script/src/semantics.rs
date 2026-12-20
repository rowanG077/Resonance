//! Recovered calculator semantics and data-driven native-call naming.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatorForm {
    Drop,
    Postfix,
    Prefix,
    Noop,
    Index,
    Assignment,
    Binary,
    CompoundAssignment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalculatorSpec {
    pub opcode: u8,
    pub symbol: &'static str,
    pub form: OperatorForm,
    pub inputs: u8,
    pub stack_delta: i8,
    pub writes_reference: bool,
}

impl CalculatorSpec {
    /// Fold only read-only scalar expressions. Never infer a constant from
    /// a reference write, a memory read, or an unknown operand.
    pub fn fold(self, left: Option<i32>, right: Option<i32>) -> Option<i32> {
        match self.form {
            OperatorForm::Prefix | OperatorForm::Noop if !self.writes_reference => {
                calculator_unary_value(self.opcode, left?)
            }
            OperatorForm::Binary => calculator_binary_value(self.opcode, left?, right?),
            _ => None,
        }
    }

    pub fn infix(symbol: &str) -> Option<(u8, Self)> {
        let (prec, op) = calculator_infix(symbol)?;
        Some((prec, calculator(op)?))
    }

    const fn new(opcode: u8, symbol: &'static str, form: OperatorForm) -> Self {
        use OperatorForm::*;
        let inputs = match form {
            Drop | Postfix | Prefix | Noop => 1,
            Index | Assignment | Binary | CompoundAssignment => 2,
        };
        let stack_delta = if inputs == 2 || matches!(form, Drop) {
            -1
        } else {
            0
        };
        let writes_reference =
            matches!(form, Postfix | Assignment | CompoundAssignment) || matches!(opcode, 3 | 4);
        Self {
            opcode,
            symbol,
            form,
            inputs,
            stack_delta,
            writes_reference,
        }
    }
}

// One source/wire definition: stack effects, mnemonic, spelling, precedence
// and scalar arithmetic. Each compound assignment aliases its binary opcode.
macro_rules! calculator_ops {
    (unary($x:ident) {
        $($u:literal $unary:ident $symbol:literal $form:ident $(($prefix:literal))? => $change:expr;)*
     }
     binary($a:ident, $b:ident) {
        $($op:literal $name:ident $sign:literal $prec:literal
            $(, $set:literal $assignment:ident)? => $value:expr;)*
     }) => {
        /// Scalar result before any reference write or postfix restoration.
        #[must_use]
        pub fn calculator_unary_value(op: u8, $x: i32) -> Option<i32> {
            match op { $($u => Some($change),)* _ => None }
        }
        /// Value computation shared by the original VM and constant source encodings.
        /// Reference writes for assignment operations are performed by the VM caller.
        #[must_use]
        pub fn calculator_binary_value(op: u8, $a: i32, $b: i32) -> Option<i32> {
            match op { 0x10 => Some($b), $($op $(| $set)? => Some($value),)* _ => None }
        }
        impl CalculatorSpec {
            /// Both positions use the same source token for increment/decrement.
            pub fn spelling(self) -> &'static str {
                match self.opcode { $($u => $symbol,)* _ => self.symbol }
            }

            pub fn unary(symbol: &str, postfix: bool) -> Option<Self> {
                match symbol {
                    $($symbol if (OperatorForm::$form == OperatorForm::Postfix) == postfix =>
                        calculator($u),)*
                    _ => None,
                }
            }
        }

        /// Precedence and native opcode for one infix source operator.
        #[must_use]
        pub fn calculator_infix(symbol: &str) -> Option<(u8, u8)> {
            match symbol {
                "=" => Some((1, 0x10)),
                $($sign => Some(($prec, $op)),
                  $(concat!($sign, "=") => Some((1, $set)),)?
                )*
                _ => None,
            }
        }

        // The sparse index keeps runtime VM lookups constant-time.
        const CALCULATORS: [Option<(&str, CalculatorSpec)>; 0x3b] = {
            use OperatorForm::*;
            let mut table = [None; 0x3b];
            table[0] = Some(("expression_end", CalculatorSpec::new(0, "drop", Drop)));
            table[15] = Some(("indexed_reference", CalculatorSpec::new(15, "[]", Index)));
            table[16] = Some(("assign", CalculatorSpec::new(16, "=", Assignment)));
            $(
                let spelling = concat!($($prefix,)? $symbol);
                table[$u] = Some((stringify!($unary), CalculatorSpec::new($u, spelling, $form)));
            )*
            $(
                table[$op] = Some((stringify!($name), CalculatorSpec::new($op, $sign, Binary)));
                $(table[$set] = Some((stringify!($assignment),
                    CalculatorSpec::new($set, concat!($sign, "="), CompoundAssignment)));)?
            )*
            table
        };
    }
}

fn divide(a: i32, b: i32) -> i32 {
    a.checked_div(b).unwrap_or(if a < 0 { -1 } else { 0 })
}

calculator_ops! {
    unary(x) {
        0x01 post_increment "++" Postfix("post") => x.wrapping_add(1);
        0x02 post_decrement "--" Postfix("post") => x.wrapping_sub(1);
        0x03 pre_increment "++" Prefix("pre") => x.wrapping_add(1);
        0x04 pre_decrement "--" Prefix("pre") => x.wrapping_sub(1);
        0x05 negate "-" Prefix => x.wrapping_neg();
        0x06 positive "+" Noop => x;
        0x07 bitwise_not "~" Prefix => !x;
        0x08 logical_not "!" Prefix => i32::from(x == 0);
    }
    binary(a,b) {
        0x20 equal "==" 7 => i32::from(a == b);
        0x21 not_equal "!=" 7 => i32::from(a != b);
        0x22 less_equal "<=" 8 => i32::from(a <= b);
        0x23 greater_equal ">=" 8 => i32::from(a >= b);
        0x24 greater ">" 8 => i32::from(a > b);
        0x25 less "<" 8 => i32::from(a < b);
        0x26 logical_and "&&" 3 => i32::from(a != 0 && b != 0);
        0x27 logical_or "||" 2 => i32::from(a != 0 || b != 0);
        0x31 add "+" 10, 0x11 add_assign => a.wrapping_add(b);
        0x32 subtract "-" 10, 0x12 subtract_assign => a.wrapping_sub(b);
        0x33 multiply "*" 11, 0x13 multiply_assign => a.wrapping_mul(b);
        0x34 divide "/" 11, 0x14 divide_assign => divide(a, b);
        0x35 remainder "%" 11, 0x15 remainder_assign => a.wrapping_sub(divide(a,b).wrapping_mul(b));
        0x36 bitwise_and "&" 6, 0x16 and_assign => a & b;
        0x37 bitwise_or "|" 4, 0x17 or_assign => a | b;
        0x38 bitwise_xor "^" 5, 0x18 xor_assign => a ^ b;
        // PowerPC variable shifts use six count bits. Counts >=32 shift out
        // the full word; Rust's wrapping shifts would mask these to five bits.
        0x39 shift_left "<<" 9, 0x19 shift_left_assign => a.checked_shl((b as u32) & 63).unwrap_or(0);
        0x3a shift_right ">>" 9, 0x1a shift_right_assign =>
            a.checked_shr((b as u32) & 63).unwrap_or(if a < 0 { -1 } else { 0 });
    }
}

/// Decode the stack effects and argument layout of a calculator opcode.
#[must_use]
pub const fn calculator(opcode: u8) -> Option<CalculatorSpec> {
    if opcode as usize >= CALCULATORS.len() {
        return None;
    }
    match CALCULATORS[opcode as usize] {
        Some((_, spec)) => Some(spec),
        None => None,
    }
}

/// Resolve the stable source mnemonic for a recovered calculator operation.
#[must_use]
pub fn calculator_by_name(name: &str) -> Option<CalculatorSpec> {
    CALCULATORS
        .iter()
        .flatten()
        .find(|row| row.0 == name)
        .map(|row| row.1)
}

/// Inverse of [`calculator_by_name`], from the same source/wire definition.
#[must_use]
pub fn calculator_name(opcode: u8) -> Option<&'static str> {
    Some(CALCULATORS.get(opcode as usize)?.as_ref()?.0)
}

/// One original VM word. An unknown type is distinct from an audited i32.
#[derive(Debug, Clone, Copy)]
pub struct NativeOperand {
    pub name: &'static str,
    pub ty: Option<&'static str>,
    pub actor: bool,
    /// The content schema disambiguates inline paths on multi-family slots.
    pub families: &'static [&'static str],
}

/// The same static declaration describes decoding, authoring and host dispatch.
#[derive(Debug, Clone, Copy)]
pub struct NativeProcedure {
    pub opcode: u8,
    pub name: &'static str,
    pub arguments: &'static [NativeOperand],
    pub result_type: Option<&'static str>,
    pub authoring_available: bool,
    pub returns_value: Option<bool>,
    pub yields: bool,
    pub control_flow: bool,
    /// Excludes the VM's return word. None denotes unknown effects, Some(&[]) proves no writes.
    pub memory_writes: Option<&'static [u16]>,
}

impl crate::NativeCall {
    pub const fn procedure(self) -> &'static NativeProcedure {
        NativeProcedure::get(self as u8).unwrap()
    }
}

impl NativeProcedure {
    pub const fn get(opcode: u8) -> Option<&'static Self> {
        crate::native::PROCEDURES[opcode as usize].as_ref()
    }

    pub fn iter() -> impl Iterator<Item = &'static Self> {
        crate::native::PROCEDURES.iter().flatten()
    }

    pub fn get_by_name(name: &str) -> Option<&'static Self> {
        Self::iter().find(|call| call.name == name).or_else(|| {
            // Numeric names also identify opcodes with unresolved semantic names.
            Self::get(u8::from_str_radix(name.strip_prefix("native_")?, 16).ok()?)
        })
    }

    pub fn memory_effect(&self, arguments: &[Option<i32>]) -> Option<&[u16]> {
        // Resource readiness is checked synchronously by NativeHost::yield_values.
        if self.opcode == crate::NativeCall::YieldCommand as u8
            && arguments.first() == Some(&Some(1))
        {
            return Some(&[]);
        }
        self.memory_writes
    }
}
