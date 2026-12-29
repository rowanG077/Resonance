//! A typed screen is still one asset handle. Its type arguments select the
//! suspended call contract, never a pair of run-time type IDs in script data.
use super::*;
use authored::{ScreenInterface, ScreenType};

pub(super) use authored::SCREEN_KIND as KIND;
pub(super) const ASSET: Scalar = Scalar::Asset(KIND);

impl Compiler<'_> {
    pub(super) fn screen_interface(
        &self,
        request: &Ty,
        reply: &Ty,
        at: &Location,
    ) -> Result<Arc<ScreenInterface>, Diagnostic> {
        // Keep nominal identity as well as layout. Two quest IDs may have the
        // same integer representation but must not be interchangeable.
        fn name(ty: &Ty) -> String {
            match ty {
                Ty::Enum(name) | Ty::Record(name) => name.clone(),
                Ty::Array(item, len) => format!("[{}; {len}]", name(item)),
                Ty::Option(item) => format!("Option<{}>", name(item)),
                Ty::Scalar(Scalar::Ticks) => "ticks".into(),
                Ty::Scalar(ty) => ty.to_string(),
                other => format!("{other:?}"),
            }
        }
        let value = |ty: &Ty| -> Result<_, Diagnostic> {
            self.width(ty, at)?;
            Ok(ScreenType {
                name: name(ty),
                layout: self.layout(ty),
            })
        };
        let interface = ScreenInterface {
            request: value(request)?,
            result: value(reply)?,
        };
        interface.validate().map_err(|why| at.error(why))?;
        Ok(Arc::new(interface))
    }
}

impl Body<'_, '_> {
    pub(super) fn screen_call(
        &mut self,
        native: NativeDeclaration,
        arguments: &[Expr],
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        let opcode = native.opcode;
        let [target, payload @ ..] = arguments else {
            return Err(at.error(format!("'{}' requires a screen", native.name)));
        };
        let ty = self.expr(target, None)?;
        let Ty::Screen(request, reply) = ty else {
            self.compiler.same(&Ty::Scalar(ASSET), &ty, &target.at)?;
            if !payload.is_empty() {
                return Err(at.error("a plain ui::Screen takes no request"));
            }
            self.emit(Op::ArgumentValues(1), &target.at);
            self.emit(Op::AuthoredNative(opcode), at);
            return Ok(INT);
        };
        let [argument] = payload else {
            return Err(at.error("a typed screen requires exactly one request"));
        };
        let signature = self.compiler.screen_interface(&request, &reply, at)?;
        // CallScreen consumes both operands directly. Nested requests never
        // borrow space from an enclosing call's native argument list.
        self.expr(argument, Some(&request))?;
        let calls = &mut self.compiler.screen_calls;
        let index = calls
            .iter()
            .position(|existing| existing == &signature)
            .unwrap_or_else(|| {
                calls.push(signature);
                calls.len() - 1
            });
        let interface = u16::try_from(index).map_err(|_| at.error("too many screen interfaces"))?;
        self.emit(Op::CallScreen { opcode, interface }, at);
        Ok(*reply)
    }
}
