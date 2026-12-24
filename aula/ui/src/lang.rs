//! Text analysis for editor help: imports, definitions, what to complete at
//! the cursor, the call around it. Handles incomplete editor text and uses
//! the language parser for valid imported modules. Offsets are byte offsets.
//!
//! Native functions come from the interpreter (`NATIVAS`, `lookup_alvo`),
//! so the help always matches what `expressa` accepts.

use std::sync::OnceLock;

use expressa::parser::{self, AssignTarget, Expr, Item, Stmt};
use expressa::runtime::{NATIVAS, builtin_docs, lookup_alvo};

/// Reserved words (`src/lexer/tokens.rs`, checked by a test).
pub const KEYWORDS: &[&str] = &[
    "se",
    "senao",
    "senão",
    "ou",
    "e",
    "nao",
    "não",
    "inicio",
    "início",
    "fim",
    "funcao",
    "função",
    "para",
    "em",
    "repita",
    "enquanto",
    "vezes",
    "importe",
    "contem",
    "contém",
    "verdadeiro",
    "falso",
    "nada",
    "se_falhar",
    "retorne",
    "pare",
    "continue",
];

pub struct Native {
    pub name: &'static str,
    pub aliases: Vec<&'static str>,
    /// `None` = always in scope; else needs `importe "module"`.
    pub module: Option<&'static str>,
    pub signatures: Vec<String>,
    pub summary: String,
    pub example: String,
    /// A value (`argumentos`), not a function.
    pub is_value: bool,
}

pub fn natives() -> &'static [Native] {
    static ALL: OnceLock<Vec<Native>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out: Vec<Native> = NATIVAS
            .iter()
            .map(|n| {
                let alvo = match n.module {
                    Some(m) => format!("{m}::{}", n.names[0]),
                    None => n.names[0].to_string(),
                };
                let doc = lookup_alvo(&alvo);
                Native {
                    name: n.names[0],
                    aliases: n.names[1..].to_vec(),
                    module: n.module,
                    signatures: doc
                        .map(|d| {
                            if d.signatures.is_empty() {
                                d.sig
                                    .split("  ou  ")
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect()
                            } else {
                                d.signatures.clone()
                            }
                        })
                        .unwrap_or_else(|| vec![format!("{}(...)", n.names[0])]),
                    summary: doc.map(|d| d.summary.clone()).unwrap_or_default(),
                    example: doc.map(|d| d.example.clone()).unwrap_or_default(),
                    is_value: false,
                }
            })
            .collect();
        for d in builtin_docs() {
            if !d.is_value || out.iter().any(|n| n.name == d.name) {
                continue;
            }
            out.push(Native {
                name: d.name.as_str(),
                aliases: Vec::new(),
                module: d.module.as_deref(),
                signatures: Vec::new(),
                summary: d.summary.clone(),
                example: d.example.clone(),
                is_value: true,
            });
        }
        out
    })
}

pub fn native(name: &str) -> Option<&'static Native> {
    natives()
        .iter()
        .find(|n| n.name == name || n.aliases.contains(&name))
}

pub fn modules() -> Vec<&'static str> {
    let mut m: Vec<&str> = NATIVAS.iter().filter_map(|n| n.module).collect();
    m.sort_unstable();
    m.dedup();
    m
}

pub fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

pub fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_ident(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(is_ident_start) && cs.all(is_ident_char)
}

/// Comments and string contents replaced by spaces of the same byte length
/// (quotes kept, line breaks kept), so offsets still match `text`.
pub fn blank_comments_and_strings(text: &str) -> String {
    mask_code(text).0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Code,
    Text(usize),
    Comment,
}

fn mask_code(text: &str) -> (String, State) {
    let mut out = String::with_capacity(text.len());
    let blank = |out: &mut String, s: &str| {
        for c in s.chars() {
            if c == '\n' {
                out.push('\n');
            } else {
                out.extend(std::iter::repeat_n(' ', c.len_utf8()));
            }
        }
    };
    let b = text.as_bytes();
    let mut i = 0;
    if text.starts_with("#!") {
        let end = text.find('\n').unwrap_or(text.len());
        blank(&mut out, &text[..end]);
        if end == text.len() {
            return (out, State::Comment);
        }
        i = end;
    }
    while i < text.len() {
        if text[i..].starts_with("//") {
            let end = text[i..].find('\n').map_or(text.len(), |j| i + j);
            blank(&mut out, &text[i..end]);
            if end == text.len() {
                return (out, State::Comment);
            }
            i = end;
        } else if text[i..].starts_with("/*") {
            let Some(close) = text[i + 2..].find("*/") else {
                blank(&mut out, &text[i..]);
                return (out, State::Comment);
            };
            let end = i + 2 + close + 2;
            blank(&mut out, &text[i..end]);
            i = end;
        } else if b[i] == b'"' {
            out.push('"');
            let mut j = i + 1;
            while j < text.len() && b[j] != b'"' {
                if b[j] == b'\\' && j + 1 < text.len() {
                    j += 1;
                }
                j += text[j..].chars().next().unwrap().len_utf8();
            }
            blank(&mut out, &text[i + 1..j]);
            if j == text.len() {
                return (out, State::Text(i));
            }
            out.push('"');
            i = j + 1;
        } else {
            let c = text[i..].chars().next().unwrap();
            out.push(c);
            i += c.len_utf8();
        }
    }
    (out, State::Code)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub alias: Option<String>,
    pub spec: String,
    /// 0-based line.
    pub line: usize,
}

/// Identifier ending exactly at byte `end` of `s`, as (start, name).
fn ident_before(s: &str, end: usize) -> Option<(usize, &str)> {
    let head = &s[..end];
    let start = head
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i)?;
    let name = &head[start..];
    is_ident(name).then_some((start, name))
}

/// `importe "x"` and `alias = importe "x"`, in order.
pub fn parse_imports(text: &str) -> Vec<Import> {
    let code = blank_comments_and_strings(text);
    let mut out = Vec::new();
    for (line_no, (code_line, line)) in code.split('\n').zip(text.split('\n')).enumerate() {
        let mut rest = code_line.trim_start();
        let mut alias = None;
        if let Some(eq) = rest.find('=') {
            let lhs = rest[..eq].trim();
            let after = rest[eq + 1..].trim_start();
            if is_ident(lhs) && !after.starts_with('=') && after.starts_with("importe") {
                alias = Some(lhs.to_string());
                rest = after;
            }
        }
        let Some(after) = rest.strip_prefix("importe") else {
            continue;
        };
        if after.starts_with(is_ident_char) {
            continue; // importe_x
        }
        let after = after.trim_start();
        if !after.starts_with('"') {
            continue;
        }
        // The blanked copy has spaces inside quotes: read the original.
        let open = code_line.len() - after.len() + 1;
        let Some(close) = line[open..].find('"') else {
            continue;
        };
        out.push(Import {
            alias,
            spec: line[open..open + close].to_string(),
            line: line_no,
        });
    }
    out
}

/// Native module for `spec`, or `None` when it names a `.lep` file. Same
/// rule as the interpreter: no `/`, `./` or `.lep` means native first.
pub fn native_module(spec: &str) -> Option<&'static str> {
    if spec.contains('/') || spec.ends_with(".lep") {
        return None;
    }
    modules().into_iter().find(|m| *m == spec)
}

/// Project-relative path of a file `importe` from the file `from` (also
/// project-relative). `None` if it leaves the project.
pub fn resolve_import(spec: &str, from: &str) -> Option<String> {
    let mut spec = spec.to_string();
    if std::path::Path::new(&spec).extension().is_none() {
        spec.push_str(".lep");
    }
    let mut parts: Vec<&str> = if spec.starts_with('/') {
        Vec::new()
    } else {
        from.split('/').collect()
    };
    parts.pop(); // file name of `from`
    for p in spec.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefKind {
    Function(Vec<String>),
    Value,
    Module,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Def {
    pub name: String,
    pub kind: DefKind,
    /// 0-based line.
    pub line: usize,
    /// Defined at column 0 (visible to files that import this one).
    pub top_level: bool,
    /// `///` lines immediately above the definition.
    pub doc: String,
}

impl Def {
    pub fn signature(&self) -> String {
        match &self.kind {
            DefKind::Function(p) => format!("{}({})", self.name, p.join(", ")),
            _ => self.name.clone(),
        }
    }
}

/// Functions (`f = funcao(a, b)`), variables, modules and loop variables.
/// The first definition of a name wins.
pub fn parse_definitions(text: &str) -> Vec<Def> {
    let code = blank_comments_and_strings(text);
    let orig: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<Def> = Vec::new();
    let mut pending_doc: Vec<String> = Vec::new();
    let mut add = |def: Def| {
        if !KEYWORDS.contains(&def.name.as_str()) && !out.iter().any(|d| d.name == def.name) {
            out.push(def);
        }
    };
    for (line_no, line) in code.split('\n').enumerate() {
        let raw = orig.get(line_no).copied().unwrap_or("");
        let raw_trim = raw.trim_start();
        if raw_trim.starts_with("///") && !raw_trim.starts_with("////") {
            let body = raw_trim.trim_start_matches('/').trim_start();
            pending_doc.push(body.to_string());
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let body = line.trim_start();
        // name = …  (but not ==)
        let name_end = body.find(|c: char| !is_ident_char(c)).unwrap_or(body.len());
        let name = &body[..name_end];
        let after = body[name_end..].trim_start();
        if is_ident(name) && after.starts_with('=') && !after.starts_with("==") {
            let rhs = after[1..].trim_start();
            let kind = if let Some(rest) = rhs
                .strip_prefix("funcao")
                .or_else(|| rhs.strip_prefix("função"))
                .filter(|r| r.trim_start().starts_with('('))
            {
                let rest = rest.trim_start();
                let close = rest.find(')').unwrap_or(rest.len());
                DefKind::Function(
                    rest[1..close]
                        .split(',')
                        .map(|p| p.trim().to_string())
                        .filter(|p| !p.is_empty())
                        .collect(),
                )
            } else if rhs.starts_with("importe") {
                DefKind::Module
            } else {
                DefKind::Value
            };
            add(Def {
                name: name.to_string(),
                kind,
                line: line_no,
                top_level: indent == 0,
                doc: pending_doc.join("\n"),
            });
            pending_doc.clear();
        } else if !raw_trim.is_empty() && !raw_trim.starts_with("//") && !raw_trim.starts_with("/*")
        {
            pending_doc.clear();
        }
        // para x em
        let mut rest = line;
        while let Some(i) = rest.find("para") {
            let before_ok = rest[..i].chars().last().is_none_or(|c| !is_ident_char(c));
            let tail = &rest[i + 4..];
            rest = tail;
            if !before_ok || !tail.starts_with(char::is_whitespace) {
                continue;
            }
            let tail = tail.trim_start();
            let end = tail.find(|c: char| !is_ident_char(c)).unwrap_or(tail.len());
            let var = &tail[..end];
            let next = tail[end..].trim_start();
            let kw = next.split(|c: char| !is_ident_char(c)).next().unwrap_or("");
            if is_ident(var) && kw == "em" {
                add(Def {
                    name: var.to_string(),
                    kind: DefKind::Value,
                    line: line_no,
                    top_level: false,
                    doc: String::new(),
                });
            }
        }
    }
    out
}

/// Prefer the real program structure for imports. Open modules can have
/// incomplete edits, so retain the editor's best-effort definitions then.
pub fn module_definitions(text: &str) -> Vec<Def> {
    let Ok(program) = parser::parse(text) else {
        return parse_definitions(text)
            .into_iter()
            .filter(|d| d.top_level)
            .collect();
    };
    let mut defs: Vec<Def> = Vec::new();
    for item in program.items {
        let (name, kind, span, doc) = match item {
            Item::Import(parser::Import {
                alias: Some(name),
                span,
                doc,
                ..
            }) => (name, DefKind::Module, span, doc),
            Item::Stmt(Stmt::Assign {
                target: AssignTarget::Name { name, span },
                value,
                doc,
                ..
            }) => {
                let kind = match value {
                    Expr::Function { params, .. } => {
                        DefKind::Function(params.into_iter().map(|p| p.name).collect())
                    }
                    _ => DefKind::Value,
                };
                (name, kind, span, doc)
            }
            _ => continue,
        };
        if !defs.iter().any(|d| d.name == name) {
            defs.push(Def {
                name,
                kind,
                line: span.line.saturating_sub(1) as usize,
                top_level: true,
                doc: doc.unwrap_or_default(),
            });
        }
    }
    defs
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Completion {
    /// In a comment or string: nothing.
    Nothing,
    /// Inside `importe "…`.
    Import {
        prefix: String,
    },
    /// After `alias::`.
    Module {
        alias: String,
        prefix: String,
    },
    /// After `x.` (UFCS call).
    Method {
        prefix: String,
    },
    Name {
        prefix: String,
    },
}

/// What to complete at the cursor; `before` is the text up to it.
pub fn completion_context(before: &str) -> Completion {
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let (masked, state) = mask_code(before);
    match state {
        State::Text(open) if open >= line_start => {
            let head = masked[line_start..open].trim_end();
            return if ident_before(head, head.len()).is_some_and(|(_, word)| word == "importe") {
                Completion::Import {
                    prefix: before[open + 1..].to_string(),
                }
            } else {
                Completion::Nothing
            };
        }
        State::Code => {}
        _ => return Completion::Nothing,
    }
    let code = &masked[line_start..];
    // Typing a number (`3`, `1_000`): nothing to complete.
    let run = code.len() - code.trim_end_matches(is_ident_char).len();
    if code[code.len() - run..].starts_with(|c: char| c.is_ascii_digit()) {
        return Completion::Nothing;
    }
    let (pstart, prefix) = ident_before(code, code.len()).unwrap_or((code.len(), ""));
    let head = &code[..pstart];
    if let Some(h) = head.strip_suffix("::") {
        if let Some((_, alias)) = ident_before(h, h.len()) {
            return Completion::Module {
                alias: alias.to_string(),
                prefix: prefix.to_string(),
            };
        }
        return Completion::Nothing;
    }
    // `pessoa:nome`, `:verde`: a key, not a name.
    if head.ends_with(':') {
        return Completion::Nothing;
    }
    if let Some(h) = head.strip_suffix('.') {
        let receiver_ok = h
            .chars()
            .last()
            .is_some_and(|c| is_ident_char(c) || matches!(c, ')' | ']' | '"'));
        // `3.` is a number being typed.
        let number = ident_before(h, h.len())
            .is_some_and(|(_, w)| w.chars().all(|c| c.is_ascii_digit() || c == '_'))
            || (h.chars().last().is_some_and(|c| c.is_ascii_digit())
                && ident_before(h, h.len()).is_none());
        if receiver_ok && !number {
            return Completion::Method {
                prefix: prefix.to_string(),
            };
        }
    }
    Completion::Name {
        prefix: prefix.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub name: String,
    pub alias: Option<String>,
    /// `x.f(…)`: `x` is the first argument.
    pub method: bool,
    /// Index of the argument being typed (commas so far).
    pub active: usize,
}

/// The call whose parentheses contain the cursor.
pub fn call_context(before: &str) -> Option<Call> {
    let code = blank_comments_and_strings(before);
    let b = code.as_bytes();
    let mut depth = 0usize;
    let mut commas = 0usize;
    let mut i = b.len();
    while i > 0 {
        i -= 1;
        match b[i] {
            b')' | b']' | b'}' => depth += 1,
            b'[' | b'{' => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            }
            b'(' => {
                if depth > 0 {
                    depth -= 1;
                    continue;
                }
                let head = code[..i].trim_end_matches([' ', '\t']);
                let (start, name) = ident_before(head, head.len())?;
                if KEYWORDS.contains(&name) {
                    return None;
                }
                let lead = &head[..start];
                let (alias, lead) = match lead.strip_suffix("::") {
                    Some(l) => match ident_before(l, l.len()) {
                        Some((s, a)) => (Some(a.to_string()), &l[..s]),
                        None => (None, lead),
                    },
                    None => (None, lead),
                };
                return Some(Call {
                    name: name.to_string(),
                    alias,
                    method: lead.trim_end().ends_with('.'),
                    active: commas,
                });
            }
            b',' if depth == 0 => commas += 1,
            b'\n' if i > 0 && b[i - 1] == b'\n' => return None, // blank line
            _ => {}
        }
    }
    None
}

/// Parameter names of a signature: `pinte(texto, frente) -> texto`.
pub fn signature_params(sig: &str) -> Vec<String> {
    let (Some(a), Some(z)) = (sig.find('('), sig.find(')')) else {
        return Vec::new();
    };
    let inside = sig[a + 1..z].trim();
    if inside.is_empty() {
        return Vec::new();
    }
    inside.split(',').map(|p| p.trim().to_string()).collect()
}

/// Line where a new `importe` goes: after the last one, else after `#!`.
pub fn import_insert_line(text: &str) -> usize {
    match parse_imports(text).last() {
        Some(i) => i.line + 1,
        None => usize::from(text.starts_with("#!")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub alias: Option<String>,
    pub name: String,
    /// Byte range of `name` in the line.
    pub start: usize,
    pub end: usize,
}

/// Identifier (with an optional `alias::`) at byte `col` of `line`.
pub fn word_at(line: &str, col: usize) -> Option<Word> {
    let col = col.min(line.len());
    let col = (0..=col).rev().find(|&c| line.is_char_boundary(c))?;
    let start = line[..col]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map_or(col, |(i, _)| i);
    let end = line[col..]
        .char_indices()
        .find(|(_, c)| !is_ident_char(*c))
        .map_or(line.len(), |(i, _)| col + i);
    let name = &line[start..end];
    if !is_ident(name) {
        return None;
    }
    let alias = line[..start]
        .strip_suffix("::")
        .and_then(|h| ident_before(h, h.len()))
        .map(|(_, a)| a.to_string());
    Some(Word {
        alias,
        name: name.to_string(),
        start,
        end,
    })
}

/// Expressa program whose stdout is the general catalog (natives, imported
/// native modules, and top-level `funcao` from `text`).
#[cfg(test)]
pub fn descoberta_fonte(text: &str) -> String {
    let mut src = String::new();
    for imp in parse_imports(text) {
        if native_module(&imp.spec).is_none() {
            continue;
        }
        match &imp.alias {
            Some(a) => src.push_str(&format!("{a} = importe \"{}\"\n", imp.spec)),
            None => src.push_str(&format!("importe \"{}\"\n", imp.spec)),
        }
    }
    for def in parse_definitions(text) {
        if !def.top_level {
            continue;
        }
        let DefKind::Function(params) = &def.kind else {
            continue;
        };
        if native(&def.name).is_some() {
            continue;
        }
        src.push_str(&format!(
            "{} = funcao({}) {{ 0 }}\n",
            def.name,
            params.join(", ")
        ));
    }
    src.push_str(
        r#"
modulos()
funcoes()
"#,
    );
    src
}

/// Run [`descoberta_fonte`] in the interpreter; the editor shows this text.
#[cfg(test)]
pub fn descoberta_texto(text: &str) -> String {
    expressa::runtime::run_to_string(&descoberta_fonte(text), "<descoberta.lep>")
        .unwrap_or_else(|e| format!("ajuda: {}", e.message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_match_the_lexer() {
        for k in KEYWORDS {
            assert!(
                expressa::lexer::tokens::keyword(k).is_some(),
                "{k} is not a keyword"
            );
        }
        // And nothing common is missing.
        for k in ["se", "senão", "em", "função", "se_falhar", "contém"] {
            assert!(KEYWORDS.contains(&k));
        }
    }

    #[test]
    fn language_spec_lists_every_keyword() {
        let spec = crate::recursos::texto("language-specs/expressa.lang");
        for k in KEYWORDS {
            let tag = format!("<keyword>{k}</keyword>");
            assert!(
                spec.contains(&tag),
                "{k} missing from language-specs/expressa.lang"
            );
        }
    }

    #[test]
    fn module_separator_and_map_keys_have_distinct_highlighting() {
        use sourceview5::prelude::*;

        crate::gtk_test::run(|| {
            let languages = crate::language_manager();
            let language = languages.language("expressa").unwrap();
            let buffer = sourceview5::Buffer::with_language(&language);
            let scheme = sourceview5::StyleSchemeManager::default()
                .scheme("classic")
                .unwrap();
            buffer.set_style_scheme(Some(&scheme));
            buffer.set_text("cel.tela::cor\ncel:altura\n:chave\ncor");
            buffer.ensure_highlight(&buffer.start_iter(), &buffer.end_iter());

            let tags = |line, column| buffer.iter_at_line_offset(line, column).unwrap().tags();
            assert_eq!(tags(0, 8), tags(0, 9));
            assert_ne!(tags(0, 9), tags(1, 3));
            assert_eq!(tags(1, 3), tags(2, 0));
            assert_eq!(tags(0, 10), tags(3, 0));
            assert_ne!(tags(0, 10), tags(0, 9));
        });
    }

    #[test]
    fn natives_from_the_interpreter() {
        let pinte = native("pinte").unwrap();
        assert_eq!(pinte.module, Some("tela"));
        assert_eq!(pinte.signatures.len(), 2);
        assert_eq!(native("é_terminal").unwrap().name, "eh_terminal");
        assert!(native("argumentos").unwrap().is_value);
        assert!(native("pi").unwrap().is_value);
        assert_eq!(native("pi").unwrap().module, Some("mat"));
        assert!(native("nova_linha").unwrap().is_value);
        assert_eq!(native("nova_linha").unwrap().module, Some("tela"));
        assert_eq!(native("sen").unwrap().name, "seno");
        assert!(native("escreva").unwrap().module.is_none());
        assert_eq!(
            modules(),
            [
                "arquivo",
                "cartesiano",
                "crono",
                "imagem",
                "mat",
                "matriz",
                "processo",
                "sistema",
                "tela",
                "tela_grafica",
            ]
        );
        for n in natives() {
            assert!(!n.summary.is_empty(), "{} has no summary", n.name);
        }
    }

    #[test]
    fn descoberta_texto_comes_from_expressa() {
        let geral = descoberta_texto("");
        assert!(geral.contains("escreva"), "{geral}");
        assert!(geral.contains("Imprime"), "{geral}");
        assert!(geral.contains("matriz"), "{geral}");
        let com_fn = descoberta_texto("soma = funcao(a, b) { a + b }\n");
        assert!(com_fn.contains("soma(a, b)"), "{com_fn}");
        let com_imp = descoberta_texto("importe \"tela\"\n");
        assert!(com_imp.contains("pinte"), "{com_imp}");
    }

    #[test]
    fn blanking_keeps_offsets() {
        let src = "x = \"olá // não\" // comentário ç\ny /* a\nb */ z";
        let b = blank_comments_and_strings(src);
        assert_eq!(b.len(), src.len());
        assert_eq!(b.matches('\n').count(), 2);
        assert!(b.contains("x = \""));
        assert!(!b.contains("olá"));
        assert!(b.ends_with(" z"));
    }

    #[test]
    fn state() {
        assert_eq!(mask_code("x = \"ab").1, State::Text(4));
        assert_eq!(mask_code("x = \"a\\\"b").1, State::Text(4));
        assert_eq!(mask_code("x = \"a\" + y").1, State::Code);
        assert_eq!(mask_code("x // nota").1, State::Comment);
        assert_eq!(mask_code("/* a\n b").1, State::Comment);
        assert_eq!(mask_code("a /* b */ c").1, State::Code);
        assert_eq!(mask_code("#!/usr/bin/env expressa\nx").1, State::Code);
    }

    #[test]
    fn imports() {
        let src = "// importe \"nao\"\nimporte \"tela\"\nm = importe \"lib/ajuda\"\nx = \"importe \\\"y\\\"\"\n";
        assert_eq!(
            parse_imports(src),
            vec![
                Import {
                    alias: None,
                    spec: "tela".into(),
                    line: 1
                },
                Import {
                    alias: Some("m".into()),
                    spec: "lib/ajuda".into(),
                    line: 2
                },
            ]
        );
        assert_eq!(import_insert_line(src), 3);
        assert_eq!(import_insert_line("#!/usr/bin/env expressa\nescreva(1)"), 1);
        assert_eq!(import_insert_line("escreva(1)"), 0);
        assert_eq!(native_module("matriz"), Some("matriz"));
        assert_eq!(native_module("./matriz"), None);
        assert_eq!(native_module("matematica"), None);
        assert_eq!(
            resolve_import("lib/ajuda", "main.lep").as_deref(),
            Some("lib/ajuda.lep")
        );
        assert_eq!(
            resolve_import("./b", "lib/a.lep").as_deref(),
            Some("lib/b.lep")
        );
        assert_eq!(
            resolve_import("../c.lep", "lib/a.lep").as_deref(),
            Some("c.lep")
        );
        assert_eq!(resolve_import("../../x", "a.lep"), None);
    }

    #[test]
    fn definitions() {
        let src = "soma = funcao(a, b) {\n    total = a + b\n}\nx = 1\nx == 2\npara i em 1..=3 {}\nm = importe \"mat\"\n// comentado = 2\nvelocidade_média = função() { 3 }\ns = \"y = 1\"\npara item em lista {}\n";
        let defs = parse_definitions(src);
        let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "soma",
                "total",
                "x",
                "i",
                "m",
                "velocidade_média",
                "s",
                "item"
            ]
        );
        assert_eq!(
            defs[0].kind,
            DefKind::Function(vec!["a".into(), "b".into()])
        );
        assert!(defs[0].top_level && !defs[1].top_level);
        assert_eq!(defs[4].kind, DefKind::Module);
        let documented = parse_definitions("/// dobra\ndobro = funcao(x) { x * 2 }\n");
        assert_eq!(documented[0].name, "dobro");
        assert_eq!(documented[0].doc, "dobra");
        assert_eq!(defs[5].kind, DefKind::Function(vec![]));
        assert_eq!(defs[0].signature(), "soma(a, b)");
    }

    #[test]
    fn completion() {
        let c = completion_context;
        let name = |p: &str| Completion::Name { prefix: p.into() };
        assert_eq!(
            c("importe \"ma"),
            Completion::Import {
                prefix: "ma".into()
            }
        );
        assert_eq!(
            c("importe \"lib/"),
            Completion::Import {
                prefix: "lib/".into()
            }
        );
        assert_eq!(c("x = \"texto"), Completion::Nothing);
        assert_eq!(
            c("x = m::ra"),
            Completion::Module {
                alias: "m".into(),
                prefix: "ra".into()
            }
        );
        assert_eq!(
            c("m::"),
            Completion::Module {
                alias: "m".into(),
                prefix: "".into()
            }
        );
        assert_eq!(
            c("lista.ta"),
            Completion::Method {
                prefix: "ta".into()
            }
        );
        assert_eq!(c("\"oi\"."), Completion::Method { prefix: "".into() });
        assert_eq!(c("f(x)."), Completion::Method { prefix: "".into() });
        assert_eq!(c("y = 3."), name(""));
        assert_eq!(c("y = 3"), Completion::Nothing);
        assert_eq!(c("p:"), Completion::Nothing);
        assert_eq!(c("pinte(:ve"), Completion::Nothing);
        assert_eq!(c("x // esc"), Completion::Nothing);
        assert_eq!(c("/* esc"), Completion::Nothing);
        assert_eq!(c("esc"), name("esc"));
        assert_eq!(c("a = espa"), name("espa"));
        assert_eq!(c("linha 1\n  ação"), name("ação"));
        assert_eq!(
            c("mensagem = \"linha 1\n/* texto literal\n\"\nesc"),
            name("esc")
        );
        assert_eq!(
            c("mensagem = \"linha 1\nimporte \\\"lib/"),
            Completion::Nothing
        );
        assert_eq!(
            c("\"linha 1\nlinha 2\".ta"),
            Completion::Method {
                prefix: "ta".into()
            }
        );
    }

    #[test]
    fn calls() {
        let call = |name: &str, alias: Option<&str>, method: bool, active: usize| Call {
            name: name.into(),
            alias: alias.map(Into::into),
            method,
            active,
        };
        assert_eq!(
            call_context("escreva(1, pinte(\"a\", "),
            Some(call("pinte", None, false, 1))
        );
        assert_eq!(
            call_context("x.pinte(:verde, "),
            Some(call("pinte", None, true, 1))
        );
        assert_eq!(
            call_context("m::raiz("),
            Some(call("raiz", Some("m"), false, 0))
        );
        assert_eq!(call_context("f([1, 2], "), Some(call("f", None, false, 1)));
        assert_eq!(
            call_context("escreva(\"a,b\", "),
            Some(call("escreva", None, false, 1))
        );
        assert_eq!(call_context("escreva(1)\n"), None);
        assert_eq!(
            call_context("soma(1,\n    2"),
            Some(call("soma", None, false, 1))
        );
        assert_eq!(call_context("se (a"), None);
    }

    #[test]
    fn words_and_signatures() {
        assert_eq!(
            signature_params("pinte(texto, frente, fundo) -> texto"),
            ["texto", "frente", "fundo"]
        );
        assert!(signature_params("cls()").is_empty());
        assert_eq!(
            word_at("x = m::raiz(4)", 9),
            Some(Word {
                alias: Some("m".into()),
                name: "raiz".into(),
                start: 7,
                end: 11
            })
        );
        let w = word_at("espaço = 1", 3).unwrap();
        assert_eq!((w.name.as_str(), w.start, w.end), ("espaço", 0, 7));
        assert_eq!(word_at("a + b", 2), None);
        assert_eq!(word_at("abc", 3).unwrap().name, "abc");
    }
}
