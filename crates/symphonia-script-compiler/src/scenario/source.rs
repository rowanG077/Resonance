//! Expand scenario parts before the message and label passes. Keep each token's
//! original location, and leave all filesystem access to the caller.
use crate::{
    Diagnostic, Location, SourceResolver,
    syntax::{self, Cursor, Kind, Token},
};
use std::collections::BTreeSet;

/// One scenario in declaration order, ready for assembly or linking.
pub struct Source(pub(crate) Vec<Token>);

impl Source {
    pub(super) fn single(file: &str, source: &str) -> Result<Self, Diagnostic> {
        Ok(Self(syntax::lex(file, source)?))
    }

    /// Read only the parts included by this scenario. The reader receives
    /// paths in the same namespace as the entry file.
    pub fn load<B: AsRef<[u8]>, E: std::fmt::Display>(
        file: &str,
        source: &str,
        mut read: impl FnMut(&str) -> Result<B, E>,
    ) -> Result<Self, Diagnostic> {
        let tokens = syntax::lex(file, source)?;
        super::encode::scenario_body(&tokens)?;
        Self::expand(file, tokens, |path, at| {
            let bytes = read(path).map_err(|e| at.error(format!("read {path}: {e:#}")))?;
            let source = std::str::from_utf8(bytes.as_ref())
                .map_err(|e| at.error(format!("{path} is not UTF-8: {e}")))?;
            syntax::lex(path, source)
        })
    }

    pub(crate) fn from_modules(
        module: &str,
        tokens: Vec<Token>,
        sources: &impl SourceResolver,
        mut on_part: impl FnMut(String),
    ) -> Result<Self, Diagnostic> {
        let file = format!("{}.sym", module.replace("::", "/"));
        Self::expand(&file, tokens, |path, at| {
            let id = path.strip_suffix(".sym").unwrap().replace('/', "::");
            let source = sources
                .source(&id)
                .ok_or_else(|| at.error(format!("missing scenario part {path}")))?;
            on_part(id);
            syntax::lex(path, source)
        })
    }

    fn expand(
        file: &str,
        tokens: Vec<Token>,
        mut lex: impl FnMut(&str, &Location) -> Result<Vec<Token>, Diagnostic>,
    ) -> Result<Self, Diagnostic> {
        if !tokens.iter().any(|t| t.is("include")) {
            return Ok(Self(tokens));
        }
        let mut expanded = Vec::with_capacity(tokens.len());
        let mut seen = BTreeSet::from([file.to_owned()]);
        let significant = |tokens: Vec<Token>| {
            tokens
                .into_iter()
                .filter(|t| !matches!(t.kind, Kind::Comment(_)))
                .peekable()
        };
        let mut stack = vec![(file.to_owned(), significant(tokens))];
        // Includes start and finish at depth zero, so a part cannot split a task.
        let mut depth = 0usize;
        while let Some((path, input)) = stack.last_mut() {
            let token = input.next().expect("lexer emits an end token");
            if matches!(token.kind, Kind::End) {
                if depth != 0 {
                    return Err(token.at.error("expected '}' before end of file"));
                }
                stack.pop();
                if stack.is_empty() {
                    expanded.push(token);
                }
                continue;
            }
            if depth == 0
                && token.is("include")
                && let Some(Token {
                    kind: Kind::Text(relative),
                    at,
                }) = input.peek()
            {
                if !relative.ends_with(".sym")
                    || relative.contains(['\\', ':'])
                    || relative.split('/').any(|p| matches!(p, "" | "." | ".."))
                {
                    return Err(at.error(format!("invalid scenario include '{relative}'")));
                }
                let parent = path.rfind(['/', '\\']).map_or("", |i| &path[..=i]);
                let child = format!("{parent}{relative}");
                input.next();
                let end = input.next().unwrap();
                if !end.is(";") {
                    return Err(end.at.error("expected ';' after scenario include"));
                }
                if !seen.insert(child.clone()) {
                    return Err(token.at.error(format!("scenario already includes {child}")));
                }
                let part = lex(&child, &token.at)?;
                let first = Cursor::new(&part);
                if first.token().is("script") && first.ahead_is(1, "scenario") {
                    return Err(first
                        .at()
                        .error("only the entry file declares 'script scenario;'"));
                }
                stack.push((child, significant(part)));
            } else {
                if token.is("{") {
                    depth += 1;
                } else if token.is("}") {
                    depth = depth
                        .checked_sub(1)
                        .ok_or_else(|| token.at.error("unmatched '}'"))?;
                }
                expanded.push(token);
            }
        }
        Ok(Self(expanded))
    }
}
