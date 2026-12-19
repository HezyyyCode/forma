use fluent_syntax::ast::{
    Entry, Expression, InlineExpression as Inline, Pattern as Ast, PatternElement, Resource,
    VariantKey,
};
use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Any,
    Text,
    Number,
    Date,
    Time,
}
type Args = BTreeMap<String, Kind>;
enum Op {
    Literal(String),
    Var(String, TokenStream),
    Select(String, TokenStream, Vec<(String, bool, Vec<Op>)>),
}
pub struct Pattern(Vec<Op>, Vec<String>);
impl Pattern {
    pub fn literal(&self) -> bool {
        matches!(self.0.as_slice(), [Op::Literal(_)])
    }
    pub fn slots(&mut self, names: impl Iterator<Item = String>) {
        self.1 = names.collect()
    }
    fn tokens(&self, ops: &[Op]) -> TokenStream {
        let parts = ops.iter().map(|op| match op {
            Op::Literal(s) => quote!(__c::Op::Literal(#s)),
            Op::Var(n, f) => {
                let i = self.1.partition_point(|p| p < n);
                quote!(__c::Op::Variable(#i,__c::Format::#f))
            }
            Op::Select(n, f, branches) => {
                let i = self.1.partition_point(|p| p < n);
                let values = branches.iter().map(|(k, d, p)| {
                    let sub = self.tokens(p);
                    quote!(__c::Branch{key:#k,default:#d,ops:#sub})
                });
                quote!(__c::Op::Select(#i,__c::Format::#f,&[#(#values),*]))
            }
        });
        quote!(&[#(#parts),*])
    }
}
impl ToTokens for Pattern {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(self.tokens(&self.0))
    }
}

pub struct Compiler<'a> {
    all: BTreeMap<String, &'a Ast<&'a str>>,
    stack: BTreeSet<String>,
    args: Args,
    remaining: usize,
}
impl<'a> Compiler<'a> {
    pub fn new(ast: &'a Resource<&'a str>) -> Result<Self, String> {
        let mut all = BTreeMap::new();
        let mut ids = BTreeSet::new();
        for entry in &ast.body {
            let (id, value, attrs) = match entry {
                Entry::Message(m) => (m.id.name.to_owned(), m.value.as_ref(), &m.attributes),
                Entry::Term(t) => (format!("-{}", t.id.name), Some(&t.value), &t.attributes),
                _ => continue,
            };
            if !ids.insert(id.clone()) {
                return Err(format!("duplicate {id}"));
            }
            if let Some(v) = value {
                all.insert(id.clone(), v);
            }
            for attr in attrs {
                let key = format!("{id}.{}", attr.id.name);
                if all.insert(key.clone(), &attr.value).is_some() {
                    return Err(format!("duplicate {key}"));
                }
            }
        }
        Ok(Self {
            all,
            stack: BTreeSet::new(),
            args: Args::new(),
            remaining: 0,
        })
    }
    pub fn keys(&self) -> Vec<String> {
        self.all
            .keys()
            .filter(|k| !k.starts_with('-'))
            .cloned()
            .collect()
    }
    pub fn compile(&mut self, key: &str) -> Result<(Pattern, Args), String> {
        self.remaining = 4096;
        let mut ops = vec![];
        self.reference(key, &mut ops)?;
        Ok((
            Pattern(ops, self.args.keys().cloned().collect()),
            std::mem::take(&mut self.args),
        ))
    }
    fn reference(&mut self, key: &str, ops: &mut Vec<Op>) -> Result<(), String> {
        if !self.stack.insert(key.to_owned()) {
            return Err(format!("cyclic reference to {key}"));
        }
        let pattern = *self
            .all
            .get(key)
            .ok_or_else(|| format!("unknown reference {key}"))?;
        self.walk(pattern, ops)?;
        self.stack.remove(key);
        Ok(())
    }
    fn variable(
        &mut self,
        input: &Inline<&str>,
        inferred: Kind,
    ) -> Result<(String, TokenStream), String> {
        let (name, kind, format) = match input {
            Inline::VariableReference { id } => (id.name, inferred, quote!(Default)),
            Inline::FunctionReference { id, arguments } => {
                let [Inline::VariableReference { id: arg }] = arguments.positional.as_slice()
                else {
                    return Err(format!("{} needs one variable", id.name));
                };
                if !arguments.named.is_empty() {
                    return Err(format!("unsupported options on {}", id.name));
                }
                match id.name {
                    "NUMBER" => (arg.name, Kind::Number, quote!(Default)),
                    "PERCENT" => (arg.name, Kind::Number, quote!(Percent)),
                    "ORDINAL" => (arg.name, Kind::Number, quote!(Ordinal)),
                    "DATE" => (arg.name, Kind::Date, quote!(Default)),
                    "TIME" => (arg.name, Kind::Time, quote!(Default)),
                    _ => return Err(format!("unsupported function {}", id.name)),
                }
            }
            _ => return Err("expected a variable or formatter".into()),
        };
        let prev = self.args.entry(name.to_owned()).or_insert(kind);
        if *prev == Kind::Any {
            *prev = kind
        }
        if *prev != kind && kind != Kind::Any {
            return Err(format!("conflicting types for {name}"));
        }
        Ok((name.to_owned(), format))
    }
    fn walk(&mut self, pattern: &Ast<&str>, ops: &mut Vec<Op>) -> Result<(), String> {
        for element in &pattern.elements {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or("message expansion too large")?;
            match element {
                PatternElement::TextElement { value } => literal(ops, value),
                PatternElement::Placeable { expression } => match expression {
                    Expression::Inline(Inline::StringLiteral { value }) => literal(
                        ops,
                        &fluent_syntax::unicode::unescape_unicode_to_string(value),
                    ),
                    Expression::Inline(Inline::MessageReference { id, attribute })
                    | Expression::Inline(Inline::TermReference {
                        id,
                        attribute,
                        arguments: None,
                    }) => {
                        let prefix = if matches!(
                            expression,
                            Expression::Inline(Inline::TermReference { .. })
                        ) {
                            "-"
                        } else {
                            ""
                        };
                        let mut key = format!("{prefix}{}", id.name);
                        if let Some(a) = attribute {
                            key.push('.');
                            key.push_str(a.name)
                        }
                        self.reference(&key, ops)?;
                    }
                    Expression::Inline(input) => {
                        let (name, fmt) = self.variable(input, Kind::Any)?;
                        ops.push(Op::Var(name, fmt));
                    }
                    Expression::Select { selector, variants } => {
                        let numeric = variants.iter().any(|v| {
                            matches!(
                                v.key,
                                VariantKey::NumberLiteral { .. }
                                    | VariantKey::Identifier {
                                        name: "one" | "two" | "zero" | "few" | "many"
                                    }
                            )
                        });
                        let (name, fmt) = self
                            .variable(selector, if numeric { Kind::Number } else { Kind::Text })?;
                        if matches!(self.args[&name], Kind::Date | Kind::Time) {
                            return Err("invalid selector".into());
                        }
                        let mut branches = vec![];
                        let mut seen = BTreeSet::new();
                        for v in variants {
                            let key = match v.key {
                                VariantKey::Identifier { name }
                                | VariantKey::NumberLiteral { value: name } => name,
                            };
                            if !seen.insert(key) {
                                return Err(format!("duplicate selector {key}"));
                            }
                            let mut sub = vec![];
                            self.walk(&v.value, &mut sub)?;
                            branches.push((key.to_owned(), v.default, sub));
                        }
                        ops.push(Op::Select(name, fmt, branches));
                    }
                },
            }
        }
        Ok(())
    }
}
fn literal(ops: &mut Vec<Op>, value: &str) {
    if let Some(Op::Literal(s)) = ops.last_mut() {
        s.push_str(value)
    } else {
        ops.push(Op::Literal(value.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::Compiler;

    #[test]
    fn invalid_messages_fail_before_codegen() -> Result<(), String> {
        for (ftl, expected) in [
            ("a = First\na = Second", "duplicate a"),
            ("a = { b }\nb = { a }", "cyclic reference"),
            ("a = { missing }", "unknown reference"),
            ("a = { NUMBER($n) } { DATE($n) }", "conflicting types"),
            ("a = { UNKNOWN($n) }", "unsupported function"),
            ("a = { NUMBER($n, digits: 2) }", "unsupported options"),
        ] {
            let resource = fluent_syntax::parser::parse(ftl).map_err(|(_, e)| format!("{e:?}"))?;
            let error = Compiler::new(&resource)
                .and_then(|mut c| c.compile("a"))
                .err();
            assert!(
                error.as_deref().is_some_and(|e| e.contains(expected)),
                "{ftl}: {error:?}"
            );
        }
        Ok(())
    }
}
