//! Assemble native calls for event scenarios. Pair with the bytecode module.
use crate::bytecode;
use symphonia_script::NativeCall;

/// VM arguments can come from saved memory or another call. Keep those
/// expressions on the real stack, including references to non-scalar assets.
pub enum Operand<'a> {
    Immediate(i32),
    Cell(u16),
    Query(NativeCall, &'a [i32]),
}

impl From<i32> for Operand<'_> {
    fn from(value: i32) -> Self {
        Self::Immediate(value)
    }
}

impl Operand<'_> {
    pub fn push(self, code: &mut Vec<u16>) {
        match self {
            Self::Immediate(n) => return bytecode::arg(code, n),
            Self::Cell(address) => code.extend([0x1200, address]),
            Self::Query(op, args) => bytecode::native(code, op, args),
        }
        code.extend([0x3000, 0x4000]);
    }
}

// Use the native call names directly, or pass prepared arguments with Call(..args).
// Lower-case operations handle the VM stack between calls.
macro_rules! commands {
    () => { vec![0x20ff] };
    ($($call:ident $args:tt),+ $(,)?) => {{
        let mut code = Vec::new();
        commands!(code; $($call $args),+);
        code.push(0x20ff);
        code
    }};
    // Compose a dynamic loop or prefix without inserting an early return.
    ($code:ident; $($call:ident $args:tt),+ $(,)?) => {{
        $(commands!(@append $code $call $args);)+
    }};
    // A native fault must reach the VM, even if it has no declared call name.
    (@append $code:ident opcode ($op:expr)) => { $code.push(0x2000 | $op) };
    (@append $code:ident assign_u16 ($address:expr, $value:expr)) => {
        $crate::bytecode::store_expr(&mut $code, $address, |stack| stack.extend([0x0200, $value, 0]))
    };
    // Expand case-specific sequences while assembling, before the VM runs.
    (@append $code:ident repeat ($item:pat in $range:expr; $($ops:tt)+)) => {
        for $item in $range { commands!($code; $($ops)+); }
    };
    (@append $code:ident when ($include:expr; $($ops:tt)+)) => {
        if $include { commands!($code; $($ops)+); }
    };
    // An optional selector comparison executes in the VM before the store,
    // exercising its conversion between resource keys and native selectors.
    (@append $code:ident store ($addr:expr, $call:ident($($arg:expr),*) $(== $selector:expr)?)) => {
        $crate::bytecode::store_expr(&mut $code, $addr, |stack| {
            let op = symphonia_script::NativeCall::$call;
            $crate::bytecode::native(stack, op, &[$($arg),*]);
            $(stack.extend([0x0200, $selector, 0, 0x3020]);)?
        })
    };
    (@append $code:ident properties ($actor:expr; $($id:expr => $value:expr),+)) => {{
        $(commands!(@append $code SetActorProperty($actor, $id, $value));)+
    }};
    // A native call can overwrite the result register. Save each answer in the
    // real VM before the next call and keep expected values on the test side.
    (@append $code:ident capture ($cases:ident; $($call:ident($($arg:expr),*) => $expect:expr),+ $(,)?)) => {{
        $(
            let op = symphonia_script::NativeCall::$call;
            let args = vec![$($arg),*];
            $crate::bytecode::native(&mut $code, op, &args);
            $crate::bytecode::save_result(&mut $code, 0x100 + $cases.len() as u16 * 4);
            $cases.push((op, args, symphonia_script::vm::NativeValue::from($expect)));
        )+
    }};
    // The VM pops the top stack value into its expression register on Calculate(0).
    (@append $code:ident evaluate ()) => { $code.push(0x3000) };
    (@append $code:ident save_result ($addr:expr)) => {
        $crate::bytecode::save_result(&mut $code, $addr)
    };
    (@append $code:ident invoke ($call:expr, $args:expr)) => {
        $crate::bytecode::native(&mut $code, $call, &$args)
    };
    (@append $code:ident $call:ident (..$args:expr)) => {
        $crate::bytecode::native(&mut $code, symphonia_script::NativeCall::$call, &$args)
    };
    (@append $code:ident $call:ident ($($arg:expr),* $(,)?)) => {
        $($crate::commands::Operand::from($arg).push(&mut $code);)*
        $code.push(0x2000 | symphonia_script::NativeCall::$call as u16);
    };
}
pub(crate) use commands;
