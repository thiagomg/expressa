//! Language help on demand: Ctrl+Space completion, F1 documentation,
//! and go to definition. The analysis is in `lang.rs`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gtk::glib;
use gtk::glib::subclass::prelude::*;
use gtk::prelude::*;
use gtk::{gio, pango};
use sourceview5::prelude::*;
use sourceview5::subclass::prelude::*;
use sourceview5::{Buffer as SourceBuffer, CompletionColumn, View as SourceView};

use crate::lang::{self, Completion, Def, DefKind, Native};

/// What the editor knows about the project, for help that crosses files.
pub struct Help {
    /// Text of a project file (open tab first, else the server).
    pub file_text: Box<dyn Fn(&str) -> Option<String>>,
    /// Every `.lep` file of the project (relative paths).
    pub project_files: Box<dyn Fn() -> Vec<String>>,
    /// Path of the file a buffer shows (untitled name if not saved).
    pub path_of: Box<dyn Fn(&SourceBuffer) -> Option<String>>,
}

// ── Scope ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum Module {
    Native(&'static str),
    File(String),
}

struct Scope {
    spread: HashSet<&'static str>,
    aliases: HashMap<String, Module>,
    files: Vec<String>,
    defs: Vec<Def>,
}

fn scope(path: &str, text: &str) -> Scope {
    let mut s = Scope {
        spread: HashSet::new(),
        aliases: HashMap::new(),
        files: Vec::new(),
        defs: lang::parse_definitions(text),
    };
    for imp in lang::parse_imports(text) {
        let target = match lang::native_module(&imp.spec) {
            Some(m) => Module::Native(m),
            None => match lang::resolve_import(&imp.spec, path) {
                Some(p) => Module::File(p),
                None => continue,
            },
        };
        match (imp.alias, target) {
            (Some(a), t) => {
                s.aliases.insert(a, t);
            }
            (None, Module::Native(m)) => {
                s.spread.insert(m);
            }
            (None, Module::File(p)) => s.files.push(p),
        }
    }
    s
}

fn file_defs(help: &Help, path: &str) -> Vec<Def> {
    (help.file_text)(path)
        .map(|t| lang::module_definitions(&t))
        .unwrap_or_default()
}

/// Where a name comes from.
pub enum Found {
    Native(&'static Native),
    /// `file: None` = this document.
    Def {
        def: Def,
        file: Option<String>,
    },
}

fn lookup(help: &Help, path: &str, text: &str, alias: Option<&str>, name: &str) -> Option<Found> {
    let sc = scope(path, text);
    if let Some(alias) = alias {
        let target = sc
            .aliases
            .get(alias)
            .cloned()
            .or_else(|| lang::native_module(alias).map(Module::Native))?;
        return match target {
            Module::Native(m) => lang::native(name)
                .filter(|n| n.module == Some(m))
                .map(Found::Native),
            Module::File(f) => file_defs(help, &f)
                .into_iter()
                .find(|d| d.name == name)
                .map(|def| Found::Def { def, file: Some(f) }),
        };
    }
    if let Some(def) = sc.defs.iter().find(|d| d.name == name) {
        return Some(Found::Def {
            def: def.clone(),
            file: None,
        });
    }
    for f in &sc.files {
        if let Some(def) = file_defs(help, f).into_iter().find(|d| d.name == name) {
            return Some(Found::Def {
                def,
                file: Some(f.clone()),
            });
        }
    }
    lang::native(name).map(Found::Native)
}

// ── Completion items ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Function,
    Value,
    Module,
    Keyword,
    File,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub label: String,
    pub kind: Kind,
    /// Right after the name: the parameters, `(texto, frente)`.
    pub params: String,
    /// Where it comes from (module, file), shown dimmed on the right.
    pub detail: String,
    pub doc: String,
    pub insert: String,
    /// Where the cursor goes, in chars from the start of `insert`.
    pub cursor: usize,
    /// `importe "…"` to add if missing.
    pub import: Option<&'static str>,
}

fn call_insert(name: &str, params: usize) -> (String, usize) {
    let n = name.chars().count();
    (format!("{name}()"), if params == 0 { n + 2 } else { n + 1 })
}

fn native_item(n: &'static Native, name: &str, method: bool, import: Option<&'static str>) -> Item {
    let sig = n.signatures.first().cloned().unwrap_or_default();
    let mut params = lang::signature_params(&sig).len();
    if method {
        params = params.saturating_sub(1);
    }
    let (insert, cursor) = if n.is_value {
        (name.to_string(), name.chars().count())
    } else {
        call_insert(name, params)
    };
    let detail = match (n.module, import) {
        (Some(m), Some(_)) => format!("importe \"{m}\" (adiciona)"),
        (Some(m), None) => format!("importe \"{m}\""),
        (None, _) => "nativa".to_string(),
    };
    let params_text = sig
        .find('(')
        .and_then(|a| sig.find(')').map(|z| sig[a..=z].to_string()))
        .unwrap_or_default();
    Item {
        label: name.to_string(),
        kind: if n.is_value {
            Kind::Value
        } else {
            Kind::Function
        },
        params: params_text,
        detail,
        doc: native_doc(n),
        insert,
        cursor,
        import,
    }
}

fn def_item(d: &Def, where_: &str, method: bool) -> Item {
    let (insert, cursor, kind) = match &d.kind {
        DefKind::Function(p) => {
            let n = if method {
                p.len().saturating_sub(1)
            } else {
                p.len()
            };
            let (i, c) = call_insert(&d.name, n);
            (i, c, Kind::Function)
        }
        DefKind::Module => (
            format!("{}::", d.name),
            d.name.chars().count() + 2,
            Kind::Module,
        ),
        DefKind::Value => (d.name.clone(), d.name.chars().count(), Kind::Value),
    };
    Item {
        label: d.name.clone(),
        kind,
        params: match &d.kind {
            DefKind::Function(p) => format!("({})", p.join(", ")),
            _ => String::new(),
        },
        detail: where_.to_string(),
        doc: d.signature(),
        insert,
        cursor,
        import: None,
    }
}

/// Items for the cursor and the imported files consulted for them.
fn items(help: &Help, path: &str, text: &str, ctx: &Completion) -> (Vec<Item>, HashSet<String>) {
    let mut out: Vec<Item> = Vec::new();
    let mut imports = HashSet::new();
    let mut seen = HashSet::new();
    let mut push = |out: &mut Vec<Item>, it: Item| {
        if seen.insert(it.label.clone()) {
            out.push(it);
        }
    };
    match ctx {
        Completion::Nothing => {}
        Completion::Import { prefix } => {
            for m in lang::modules() {
                let funcs: Vec<&str> = lang::natives()
                    .iter()
                    .filter(|n| n.module == Some(m))
                    .map(|n| n.name)
                    .collect();
                push(
                    &mut out,
                    Item {
                        label: m.to_string(),
                        kind: Kind::Module,
                        params: String::new(),
                        detail: "módulo nativo".into(),
                        doc: funcs.join(", "),
                        insert: m.to_string(),
                        cursor: m.chars().count(),
                        import: None,
                    },
                );
            }
            let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
            for f in (help.project_files)() {
                if f == path || !f.ends_with(".lep") {
                    continue;
                }
                let mut spec = relative_to(dir, &f);
                let stem = spec.strip_suffix(".lep").unwrap();
                // Preserve the extension when the interpreter would read a
                // dotted stem as a complete filename.
                if std::path::Path::new(stem).extension().is_none() {
                    spec.truncate(stem.len());
                }
                if lang::native_module(&spec).is_some() || prefix.starts_with("./") {
                    spec = format!("./{spec}");
                }
                push(
                    &mut out,
                    Item {
                        label: spec.clone(),
                        kind: Kind::File,
                        params: String::new(),
                        detail: "arquivo".into(),
                        doc: f.clone(),
                        cursor: spec.chars().count(),
                        insert: spec,
                        import: None,
                    },
                );
            }
        }
        Completion::Module { alias, .. } => {
            let sc = scope(path, text);
            let target = sc
                .aliases
                .get(alias)
                .cloned()
                .or_else(|| lang::native_module(alias).map(Module::Native));
            match target {
                Some(Module::Native(m)) => {
                    for n in lang::natives().iter().filter(|n| n.module == Some(m)) {
                        for name in std::iter::once(n.name).chain(n.aliases.iter().copied()) {
                            push(&mut out, native_item(n, name, false, None));
                        }
                    }
                }
                Some(Module::File(f)) => {
                    imports.insert(f.clone());
                    for d in file_defs(help, &f) {
                        push(&mut out, def_item(&d, &f, false));
                    }
                }
                None => {}
            }
        }
        Completion::Method { .. } | Completion::Name { .. } => {
            let method = matches!(ctx, Completion::Method { .. });
            let sc = scope(path, text);
            for d in &sc.defs {
                if !method || matches!(d.kind, DefKind::Function(_)) {
                    push(&mut out, def_item(d, "neste arquivo", method));
                }
            }
            for f in &sc.files {
                imports.insert(f.clone());
                for d in file_defs(help, f) {
                    if !method || matches!(d.kind, DefKind::Function(_)) {
                        push(&mut out, def_item(&d, f, method));
                    }
                }
            }
            let aliased: HashSet<&str> = sc
                .aliases
                .values()
                .filter_map(|m| match m {
                    Module::Native(m) => Some(*m),
                    Module::File(_) => None,
                })
                .collect();
            for n in lang::natives() {
                let params = n
                    .signatures
                    .first()
                    .map_or(0, |s| lang::signature_params(s).len());
                if method && (n.is_value || params == 0) {
                    continue;
                }
                let import = match n.module {
                    Some(m) if !sc.spread.contains(m) => {
                        // Only imported with an alias: use `alias::name`.
                        if aliased.contains(m) {
                            continue;
                        }
                        Some(m)
                    }
                    _ => None,
                };
                for name in std::iter::once(n.name).chain(n.aliases.iter().copied()) {
                    push(&mut out, native_item(n, name, method, import));
                }
            }
            if !method {
                for alias in sc.aliases.keys() {
                    push(
                        &mut out,
                        Item {
                            label: alias.clone(),
                            kind: Kind::Module,
                            params: String::new(),
                            detail: "módulo".into(),
                            doc: String::new(),
                            insert: format!("{alias}::"),
                            cursor: alias.chars().count() + 2,
                            import: None,
                        },
                    );
                }
                for k in lang::KEYWORDS {
                    push(
                        &mut out,
                        Item {
                            label: k.to_string(),
                            kind: Kind::Keyword,
                            params: String::new(),
                            detail: "palavra-chave".into(),
                            doc: String::new(),
                            insert: k.to_string(),
                            cursor: k.chars().count(),
                            import: None,
                        },
                    );
                }
            }
        }
    }
    (out, imports)
}

/// Both paths are already relative to the project root.
fn relative_to(dir: &str, file: &str) -> String {
    let dir = dir.split('/').filter(|part| !part.is_empty());
    let file = file.split('/');
    let shared = dir
        .clone()
        .zip(file.clone())
        .take_while(|(a, b)| a == b)
        .count();
    let mut path = "../".repeat(dir.count() - shared);
    path.push_str(&file.skip(shared).collect::<Vec<_>>().join("/"));
    path
}

fn matches_prefix(label: &str, prefix: &str) -> bool {
    let fold = |s: &str| -> String {
        s.chars()
            .flat_map(char::to_lowercase)
            .map(fold_accent)
            .collect()
    };
    fold(label).starts_with(&fold(prefix))
}

fn fold_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' => 'a',
        'é' | 'ê' => 'e',
        'í' => 'i',
        'ó' | 'ô' | 'õ' => 'o',
        'ú' | 'ü' => 'u',
        'ç' => 'c',
        c => c,
    }
}

fn prefix_of(ctx: &Completion) -> &str {
    match ctx {
        Completion::Import { prefix }
        | Completion::Module { prefix, .. }
        | Completion::Method { prefix }
        | Completion::Name { prefix } => prefix,
        Completion::Nothing => "",
    }
}

struct CompletionPosition {
    context: Completion,
    start: i32,
}

impl CompletionPosition {
    fn at_cursor(buffer: &SourceBuffer) -> Self {
        let cursor = buffer.iter_at_mark(&buffer.get_insert());
        let before = buffer.text(&buffer.start_iter(), &cursor, true);
        let context = lang::completion_context(&before);
        let start = cursor.offset() - prefix_of(&context).chars().count() as i32;
        Self { context, start }
    }

    fn same_target(&self, other: &Self) -> bool {
        self.start == other.start
            && match (&self.context, &other.context) {
                (Completion::Module { alias: a, .. }, Completion::Module { alias: b, .. }) => {
                    a == b
                }
                (Completion::Import { .. }, Completion::Import { .. })
                | (Completion::Method { .. }, Completion::Method { .. })
                | (Completion::Name { .. }, Completion::Name { .. }) => true,
                _ => false,
            }
    }
}

// ── Help text ──────────────────────────────────────────────────────────────

fn esc(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}

pub fn native_doc(n: &Native) -> String {
    let mut s = n.summary.to_string();
    if let Some(m) = n.module {
        s.push_str(&format!("\nMódulo {m}: importe \"{m}\""));
    }
    if !n.aliases.is_empty() {
        s.push_str(&format!("\nTambém: {}", n.aliases.join(", ")));
    }
    if !n.example.is_empty() {
        s.push_str(&format!("\nExemplo: {}", n.example));
    }
    s
}

/// Pango markup for the name at byte `col` of `line` (hover, F1).
pub fn help_markup(help: &Help, path: &str, text: &str, line: &str, col: usize) -> Option<String> {
    let w = lang::word_at(line, col)?;
    if lang::KEYWORDS.contains(&w.name.as_str()) {
        return None;
    }
    Some(
        match lookup(help, path, text, w.alias.as_deref(), &w.name)? {
            Found::Native(n) => {
                let sigs = if n.signatures.is_empty() {
                    n.name.to_string()
                } else {
                    n.signatures.join("\n")
                };
                format!("<tt><b>{}</b></tt>\n{}", esc(&sigs), esc(&native_doc(n)))
            }
            Found::Def { def, file } => {
                let where_ = match file {
                    Some(f) => format!("{f}, linha {}", def.line + 1),
                    None => format!("linha {}", def.line + 1),
                };
                let shown = match &def.kind {
                    DefKind::Function(p) => format!("{} = funcao({})", def.name, p.join(", ")),
                    _ => def.name.clone(),
                };
                let extra = if def.doc.is_empty() {
                    String::new()
                } else {
                    format!("\n{}", esc(&def.doc))
                };
                format!("<tt><b>{}</b></tt>\n{}{}", esc(&shown), esc(&where_), extra)
            }
        },
    )
}

/// Pango markup for the call around the cursor, the current parameter in
/// bold (signature popup).
pub fn signature_markup(help: &Help, path: &str, text: &str, before: &str) -> Option<String> {
    let call = lang::call_context(before)?;
    let active = call.active + usize::from(call.method);
    let (sigs, summary): (Vec<String>, String) =
        match lookup(help, path, text, call.alias.as_deref(), &call.name)? {
            Found::Native(n) if !n.is_value => (n.signatures.clone(), n.summary.to_string()),
            Found::Def {
                def:
                    Def {
                        name,
                        kind: DefKind::Function(p),
                        ..
                    },
                ..
            } => (vec![format!("{name}({})", p.join(", "))], String::new()),
            _ => return None,
        };
    let sig = sigs
        .iter()
        .find(|s| lang::signature_params(s).len() > active || s.contains("..."))
        .or(sigs.first())?;
    let (a, z) = (sig.find('(')?, sig.find(')')?);
    let params = lang::signature_params(sig);
    let shown: Vec<String> = params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i == active || (p.contains("...") && active >= i) {
                format!("<b><u>{}</u></b>", esc(p))
            } else {
                esc(p)
            }
        })
        .collect();
    let mut m = format!(
        "<tt>{}({}){}</tt>",
        esc(&sig[..a]),
        shown.join(", "),
        esc(&sig[z + 1..])
    );
    if !summary.is_empty() {
        m.push_str(&format!("\n<small>{}</small>", esc(&summary)));
    }
    Some(m)
}

/// Go to definition target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// 1-based line in `file` (`None` = this document).
    Line { file: Option<String>, line: u32 },
    /// The file of an `importe` line.
    File(String),
    /// A native function: show its help.
    Native(&'static str),
}

pub fn definition(help: &Help, path: &str, text: &str, line: &str, col: usize) -> Option<Target> {
    // On `importe "…"`: the file.
    if let Some(imp) = lang::parse_imports(line).first() {
        let start = line.find(&format!("\"{}\"", imp.spec))?;
        if col >= start && col <= start + imp.spec.len() + 2 {
            if lang::native_module(&imp.spec).is_some() {
                return None;
            }
            return lang::resolve_import(&imp.spec, path).map(Target::File);
        }
    }
    let w = lang::word_at(line, col)?;
    match lookup(help, path, text, w.alias.as_deref(), &w.name)? {
        Found::Native(n) => Some(Target::Native(n.name)),
        Found::Def { def, file } => Some(Target::Line {
            file,
            line: def.line as u32 + 1,
        }),
    }
}

// ── GtkSourceView glue ─────────────────────────────────────────────────────

struct CompletionRequest {
    context: glib::WeakRef<sourceview5::CompletionContext>,
    store: glib::WeakRef<gio::ListStore>,
    path: String,
    position: CompletionPosition,
    imports: HashSet<String>,
    all: Vec<Proposal>,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Proposal {
        pub item: RefCell<Option<Item>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Proposal {
        const NAME: &'static str = "ExpressaProposal";
        type Type = super::Proposal;
        type Interfaces = (sourceview5::CompletionProposal,);
    }
    impl ObjectImpl for Proposal {}
    impl CompletionProposalImpl for Proposal {}

    #[derive(Default)]
    pub struct Provider {
        pub help: RefCell<Option<Rc<Help>>>,
        pub(super) active: Cell<bool>,
        pub(super) request: RefCell<Option<CompletionRequest>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Provider {
        const NAME: &'static str = "ExpressaProvider";
        type Type = super::Provider;
        type Interfaces = (sourceview5::CompletionProvider,);
    }
    impl ObjectImpl for Provider {}

    impl CompletionProviderImpl for Provider {
        fn title(&self) -> Option<glib::GString> {
            Some("Expressa".into())
        }

        // The binding's defaults call a parent implementation that does not
        // exist for interfaces and panic: answer these ourselves.
        fn priority(&self, _context: &sourceview5::CompletionContext) -> i32 {
            0
        }

        fn list_alternates(
            &self,
            _context: &sourceview5::CompletionContext,
            _proposal: &sourceview5::CompletionProposal,
        ) -> Vec<sourceview5::CompletionProposal> {
            Vec::new()
        }

        fn key_activates(
            &self,
            _context: &sourceview5::CompletionContext,
            _proposal: &sourceview5::CompletionProposal,
            _keyval: gtk::gdk::Key,
            _state: gtk::gdk::ModifierType,
        ) -> bool {
            false
        }

        fn is_trigger(&self, _iter: &gtk::TextIter, _c: char) -> bool {
            // Only explicit Ctrl+Space requests should start completion.
            false
        }

        fn populate_future(
            &self,
            context: &sourceview5::CompletionContext,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<gio::ListModel, glib::Error>>>>
        {
            let store = gio::ListStore::new::<super::Proposal>();
            // GtkSourceView also starts completion for words independently of
            // is_trigger(). Return before reading or analyzing the document.
            if self.active.get()
                && context.activation() == sourceview5::CompletionActivation::UserRequested
            {
                self.obj().populate_request(context, &store, false);
            }
            Box::pin(std::future::ready(Ok(store.upcast())))
        }

        fn refilter(&self, context: &sourceview5::CompletionContext, model: &gio::ListModel) {
            if context.activation() != sourceview5::CompletionActivation::UserRequested {
                return;
            }
            let (Some(store), Some(buffer)) =
                (model.downcast_ref::<gio::ListStore>(), context.buffer())
            else {
                return;
            };
            let position = CompletionPosition::at_cursor(&buffer);
            let all = {
                let request = self.request.borrow();
                let Some(request) = request
                    .as_ref()
                    .filter(|request| request.context.upgrade().as_ref() == Some(context))
                else {
                    return;
                };
                request
                    .position
                    .same_target(&position)
                    .then(|| request.all.clone())
            };
            if let Some(all) = all {
                super::fill_store(store, &all, super::prefix_of(&position.context));
            } else {
                store.remove_all();
            }
        }

        fn display(
            &self,
            _context: &sourceview5::CompletionContext,
            proposal: &sourceview5::CompletionProposal,
            cell: &sourceview5::CompletionCell,
        ) {
            let Some(item) = proposal
                .downcast_ref::<super::Proposal>()
                .and_then(|p| p.item())
            else {
                return;
            };
            match cell.column() {
                CompletionColumn::Icon => cell.set_text(Some(match item.kind {
                    Kind::Function => "ƒ",
                    Kind::Value => "x",
                    Kind::Module => "▣",
                    Kind::Keyword => "≡",
                    Kind::File => "▤",
                })),
                CompletionColumn::TypedText => cell.set_text(Some(&item.label)),
                CompletionColumn::After => cell.set_text(Some(&item.params)),
                CompletionColumn::Comment => cell.set_text(Some(&item.detail)),
                CompletionColumn::Details => cell.set_text(Some(&item.doc)),
                _ => cell.set_text(None),
            }
        }

        fn activate(
            &self,
            context: &sourceview5::CompletionContext,
            proposal: &sourceview5::CompletionProposal,
        ) {
            let (Some(buffer), Some(item)) = (
                context.buffer(),
                proposal
                    .downcast_ref::<super::Proposal>()
                    .and_then(|p| p.item()),
            ) else {
                return;
            };
            let cursor = buffer.iter_at_mark(&buffer.get_insert());
            let (mut begin, mut end) = context.bounds().unwrap_or((cursor, cursor));
            if item.kind == Kind::File
                || item.kind == Kind::Module && {
                    let mut s = cursor;
                    s.set_line_offset(0);
                    s.text(&cursor).contains("importe")
                }
            {
                // Replace the whole spec typed after the quote (`lib/a`).
                let mut s = cursor;
                s.set_line_offset(0);
                let line = s.text(&cursor).to_string();
                if let Some(q) = line.rfind('"') {
                    begin = buffer
                        .iter_at_line_offset(cursor.line(), line[..q + 1].chars().count() as i32)
                        .unwrap_or(begin);
                    end = cursor;
                }
            }
            buffer.begin_user_action();
            buffer.delete(&mut begin, &mut end);
            let start_off = begin.offset();
            buffer.insert(&mut begin, &item.insert);
            buffer.place_cursor(&buffer.iter_at_offset(start_off + item.cursor as i32));
            if let Some(m) = item.import {
                let (s, e) = buffer.bounds();
                let text = buffer.text(&s, &e, true).to_string();
                let already = lang::parse_imports(&text)
                    .iter()
                    .any(|i| i.alias.is_none() && i.spec == m);
                if !already {
                    let line = lang::import_insert_line(&text) as i32;
                    let mut at = buffer
                        .iter_at_line(line)
                        .unwrap_or_else(|| buffer.end_iter());
                    let nl = if at.is_end() && !text.is_empty() && !text.ends_with('\n') {
                        "\n"
                    } else {
                        ""
                    };
                    buffer.insert(&mut at, &format!("{nl}importe \"{m}\"\n"));
                }
            }
            buffer.end_user_action();
        }
    }
}

glib::wrapper! {
    pub struct Proposal(ObjectSubclass<imp::Proposal>) @implements sourceview5::CompletionProposal;
}

impl Proposal {
    fn new(item: Item) -> Self {
        let p: Self = glib::Object::new();
        *p.imp().item.borrow_mut() = Some(item);
        p
    }

    fn item(&self) -> Option<Item> {
        self.imp().item.borrow().clone()
    }
}

glib::wrapper! {
    pub struct Provider(ObjectSubclass<imp::Provider>) @implements sourceview5::CompletionProvider;
}

impl Provider {
    fn cancel_request(&self) {
        self.imp().active.set(false);
        self.imp().request.borrow_mut().take();
    }

    fn populate_request(
        &self,
        context: &sourceview5::CompletionContext,
        store: &gio::ListStore,
        refresh: bool,
    ) {
        let (Some(help), Some(buffer), Some(view)) = (
            self.imp().help.borrow().clone(),
            context.buffer(),
            context.view(),
        ) else {
            return;
        };
        if !self.imp().active.get()
            || !view.is_mapped()
            || !view.has_focus()
            || buffer.has_selection()
        {
            return;
        }
        let path = (help.path_of)(&buffer).unwrap_or_default();
        let position = CompletionPosition::at_cursor(&buffer);
        if refresh
            && !self.imp().request.borrow().as_ref().is_some_and(|request| {
                request.path == path && request.position.same_target(&position)
            })
        {
            return;
        }
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
        let (items, imports) = items(&help, &path, &text, &position.context);
        let all: Vec<_> = items.into_iter().map(Proposal::new).collect();
        let prefix = prefix_of(&position.context).to_string();
        *self.imp().request.borrow_mut() = Some(CompletionRequest {
            context: context.downgrade(),
            store: store.downgrade(),
            path,
            position,
            imports,
            all: all.clone(),
        });
        fill_store(store, &all, &prefix);
    }
}

fn help_label(markup: &str) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_markup(markup);
    l.set_wrap(true);
    l.set_wrap_mode(pango::WrapMode::WordChar);
    l.set_max_width_chars(70);
    l.set_xalign(0.0);
    l.set_selectable(false);
    l
}

/// Per-view help widgets; `detach` before the view goes away.
pub struct ViewHelp {
    info: gtk::Popover,
    info_label: gtk::Label,
    diag: Box<dyn Fn(&SourceBuffer, i32) -> Option<String>>,
    provider: Provider,
    allow_show: Cell<bool>,
}

impl ViewHelp {
    fn completion_open(&self) -> bool {
        self.provider.imp().active.get()
    }

    pub fn detach(&self) {
        self.provider.cancel_request();
        self.info.unparent();
    }

    /// Close manual help and cancel the current completion context.
    pub fn dismiss(&self, view: &SourceView) -> bool {
        let had = self.completion_open() || self.info.is_visible();
        self.provider.cancel_request();
        self.info.popdown();
        let completion = view.completion();
        // Cancel the pending query as well as hiding the popup.
        completion.block_interactive();
        completion.unblock_interactive();
        completion.hide();
        had
    }

    pub fn show_completion(&self, view: &SourceView) {
        self.dismiss(view);
        self.allow_show.set(true);
        view.completion().show();
        self.allow_show.set(false);
    }

    pub(crate) fn import_loaded(&self, path: &str) {
        let model = self
            .provider
            .imp()
            .request
            .borrow()
            .as_ref()
            .and_then(|request| {
                if !request.imports.contains(path) {
                    return None;
                }
                Some((request.context.upgrade()?, request.store.upgrade()?))
            });
        if let Some((context, store)) = model {
            self.provider.populate_request(&context, &store, true);
        }
    }

    #[cfg(test)]
    pub(crate) fn has_suggestion(&self, label: &str) -> bool {
        self.provider
            .imp()
            .request
            .borrow()
            .as_ref()
            .and_then(|request| request.store.upgrade())
            .is_some_and(|store| {
                store.iter::<Proposal>().any(|proposal| {
                    proposal
                        .ok()
                        .and_then(|p| p.item())
                        .is_some_and(|item| item.label == label)
                })
            })
    }
}

fn fill_store(store: &gio::ListStore, all: &[Proposal], prefix: &str) {
    let matches: Vec<_> = all
        .iter()
        .filter(|p| {
            p.imp()
                .item
                .borrow()
                .as_ref()
                .is_some_and(|i| matches_prefix(&i.label, prefix))
        })
        .cloned()
        .collect();
    store.splice(0, store.n_items(), &matches);
}

#[cfg(test)]
pub(crate) fn popup_is_mapped(view: &SourceView) -> bool {
    std::iter::successors(view.first_child(), |child| child.next_sibling())
        .filter_map(|child| child.downcast::<gtk::Popover>().ok())
        .any(|popup| {
            popup
                .surface()
                .is_some_and(|surface| surface.is_mapped() && surface.width() > 0)
        })
}

fn cursor_rect(view: &SourceView, dest: &impl IsA<gtk::Widget>) -> gtk::gdk::Rectangle {
    let buffer = view.buffer();
    let it = buffer.iter_at_mark(&buffer.get_insert());
    let r = view.iter_location(&it);
    let (x, y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, r.x(), r.y());
    let (x, y) = view
        .translate_coordinates(dest, x as f64, y as f64)
        .unwrap_or((x as f64, y as f64));
    gtk::gdk::Rectangle::new(x.round() as i32, y.round() as i32, 1, r.height().max(1))
}

/// Manual completion and F1 help for one editor view.
pub fn attach(
    view: &SourceView,
    help: &Rc<Help>,
    diag: impl Fn(&SourceBuffer, i32) -> Option<String> + 'static,
) -> Rc<ViewHelp> {
    let completion = view.completion();
    let provider: Provider = glib::Object::new();
    *provider.imp().help.borrow_mut() = Some(Rc::clone(help));
    completion.add_provider(&provider);
    completion.set_show_icons(true);
    completion.set_remember_info_visibility(true);
    // First item preselected: Enter takes it (like VS Code).
    completion.set_select_on_show(true);
    // Default page-size is 5; show more names before the list scrolls.
    completion.set_page_size(12);

    // No hover providers: documentation is requested explicitly with F1.
    let host = view.parent().unwrap_or_else(|| view.clone().upcast());
    let info_label = help_label("");
    let info_scroll = gtk::ScrolledWindow::new();
    info_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    info_scroll.set_min_content_width(280);
    info_scroll.set_max_content_width(560);
    info_scroll.set_min_content_height(80);
    info_scroll.set_max_content_height(420);
    info_scroll.set_child(Some(&info_label));
    let info_pop = gtk::Popover::new();
    info_pop.set_child(Some(&info_scroll));
    info_pop.set_can_focus(false);
    info_pop.set_cascade_popdown(false);
    info_pop.set_position(gtk::PositionType::Bottom);
    info_pop.set_parent(&host);

    let vh = Rc::new(ViewHelp {
        info: info_pop,
        info_label,
        diag: Box::new(diag),
        provider,
        allow_show: Cell::new(false),
    });
    {
        let weak_vh = Rc::downgrade(&vh);
        completion.connect_show(move |completion| {
            if let Some(vh) = weak_vh.upgrade().filter(|vh| vh.allow_show.get()) {
                vh.info.popdown();
                vh.provider.imp().active.set(true);
            } else {
                // GTK can emit this internally as the bounds change.
                completion.stop_signal_emission_by_name("show");
            }
        });
    }
    {
        let weak_vh = Rc::downgrade(&vh);
        completion.connect_hide(move |_| {
            if let Some(vh) = weak_vh.upgrade() {
                vh.provider.cancel_request();
            }
        });
    }
    {
        let weak_vh = Rc::downgrade(&vh);
        view.connect_has_focus_notify(move |view| {
            if let Some(vh) = weak_vh.upgrade()
                && !view.has_focus()
                && vh.completion_open()
            {
                vh.dismiss(view);
            }
        });
    }

    vh
}

/// F1 on a name: ficha popup. Returns false when the cursor is not on a
/// name so the caller can open the Ajuda window.
pub fn show_info(view: &SourceView, vh: &ViewHelp, help: &Help) -> bool {
    let buffer = view.buffer();
    let Some(sb) = buffer.downcast_ref::<SourceBuffer>() else {
        return false;
    };
    let path = (help.path_of)(sb).unwrap_or_default();
    let (s, e) = buffer.bounds();
    let text = buffer.text(&s, &e, true).to_string();
    let cursor = buffer.iter_at_mark(&buffer.get_insert());
    let mut ls = cursor;
    ls.set_line_offset(0);
    let mut le = cursor;
    if !le.ends_line() {
        le.forward_to_line_end();
    }
    let line = ls.text(&le).to_string();
    let col = ls.text(&cursor).len();
    let before = buffer.text(&s, &cursor, true).to_string();
    let mut markup = help_markup(help, &path, &text, &line, col)
        .or_else(|| signature_markup(help, &path, &text, &before));
    if let Some(msg) = (vh.diag)(sb, cursor.offset()) {
        let error = format!("<b>erro:</b> {}", esc(&msg));
        markup = Some(match markup {
            Some(m) => format!("{error}\n\n{m}"),
            None => error,
        });
    }
    let Some(m) = markup else {
        return false;
    };
    vh.dismiss(view);
    vh.info_label.set_wrap(true);
    vh.info_label.remove_css_class("aula-catalogo");
    vh.info_label.set_markup(&m);
    let dest = vh.info.parent().unwrap_or_else(|| view.clone().upcast());
    let r = cursor_rect(view, &dest);
    let (_, width, _, _) = vh.info.measure(gtk::Orientation::Horizontal, -1);
    vh.info.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
        r.x(),
        r.y(),
        width.max(1),
        r.height(),
    )));
    vh.info.popup();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn help_with(files: &'static [(&'static str, &'static str)]) -> Help {
        Help {
            file_text: Box::new(move |p| {
                files
                    .iter()
                    .find(|(n, _)| *n == p)
                    .map(|(_, t)| t.to_string())
            }),
            project_files: Box::new(move || files.iter().map(|(n, _)| n.to_string()).collect()),
            path_of: Box::new(|_| None),
        }
    }

    const FILES: &[(&str, &str)] = &[
        (
            "lib/ajuda.lep",
            "dobro = funcao(x) {\n    x * 2\n}\ninterno = 1\n",
        ),
        ("main.lep", ""),
        ("matriz.lep", "x = 1\n"),
    ];

    fn labels(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.label.as_str()).collect()
    }

    #[test]
    fn help_only_analyzes_on_explicit_request() {
        crate::gtk_test::run(|| {
            let analyses = Rc::new(Cell::new(0));
            let count = analyses.clone();
            let help = Rc::new(Help {
                file_text: Box::new(|_| None),
                project_files: Box::new(Vec::new),
                path_of: Box::new(move |_| {
                    count.set(count.get() + 1);
                    None
                }),
            });
            let doc = crate::docs::Doc::new(
                None,
                "teste.lep".into(),
                "",
                &sourceview5::LanguageManager::new(),
                &sourceview5::SearchSettings::new(),
            );
            let buffer = doc.buffer.clone();
            let view = doc.view.clone();
            let window = gtk::Window::builder().child(&doc.page).build();
            window.set_default_size(640, 400);
            let vh = attach(&view, &help, |_, _| None);
            let completed_pastes = Rc::new(Cell::new(0));
            let count = completed_pastes.clone();
            view.connect_local("paste-clipboard", true, move |_| {
                count.set(count.get() + 1);
                None
            });
            window.present();
            view.grab_focus();
            let spin = |duration| {
                let end = std::time::Instant::now() + duration;
                while std::time::Instant::now() < end {
                    while glib::MainContext::default().pending() {
                        glib::MainContext::default().iteration(false);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            };
            for c in "escreva(".chars() {
                buffer.insert_at_cursor(&c.to_string());
                spin(std::time::Duration::from_millis(20));
            }
            spin(std::time::Duration::from_millis(300));
            assert_eq!(analyses.get(), 0, "typing must not analyze help");
            assert!(!vh.completion_open());
            assert!(!vh.info.is_visible());

            buffer.set_text("esc");
            buffer.place_cursor(&buffer.end_iter());
            vh.show_completion(&view);
            spin(std::time::Duration::from_millis(300));
            assert!(
                analyses.get() > 0,
                "manual completion must load suggestions"
            );
            assert!(vh.completion_open());
            assert!(popup_is_mapped(&view));
            assert!(vh.dismiss(&view));

            let mut expected = String::from("esc");
            for (i, pasted) in ["\nmensagem = \"oi\n/* texto\"\nesc", "\nvalor = 2\nesc"]
                .into_iter()
                .enumerate()
            {
                let previous = analyses.get();
                view.clipboard().set_text(pasted);
                expected.push_str(pasted);
                view.emit_by_name::<()>("paste-clipboard", &[]);
                spin(std::time::Duration::from_millis(150));
                assert_eq!(completed_pastes.get(), i + 1, "paste must finish emitting");
                assert_eq!(doc.text(), expected);
                assert_eq!(analyses.get(), previous, "paste must not analyze help");
                vh.show_completion(&view);
                spin(std::time::Duration::from_millis(150));
                assert!(
                    analyses.get() > previous,
                    "completion must still work after paste"
                );
                assert!(
                    popup_is_mapped(&view),
                    "suggestions must be shown after paste"
                );
                assert!(vh.dismiss(&view));
            }

            assert!(!show_info(&view, &vh, &help));
            buffer.set_text("escreva");
            buffer.place_cursor(&buffer.start_iter());
            assert!(show_info(&view, &vh, &help));
            assert!(vh.info.is_visible());
            assert!(!vh.completion_open());
            assert!(vh.dismiss(&view));
            spin(std::time::Duration::from_millis(300));
            assert!(!vh.info.is_visible());
            assert!(!vh.completion_open());
            vh.detach();
            window.close();
        });
    }

    fn complete(h: &Help, path: &str, text: &str, before: &str) -> (Vec<Item>, HashSet<String>) {
        items(h, path, text, &lang::completion_context(before))
    }

    #[test]
    fn completion_items() {
        let h = help_with(FILES);
        let text = "importe \"lib/ajuda\"\nm = importe \"mat\"\nsoma = funcao(a, b) { a + b }\n";
        let (it, _) = complete(&h, "main.lep", text, "pi");
        let pinte = it.iter().find(|i| i.label == "pinte").unwrap();
        assert_eq!(
            pinte.import,
            Some("tela"),
            "module function adds its importe"
        );
        assert_eq!((pinte.insert.as_str(), pinte.cursor), ("pinte()", 6));
        let l = labels(&it);
        assert!(l.contains(&"soma") && l.contains(&"dobro") && l.contains(&"interno"));
        assert!(
            !l.contains(&"raiz"),
            "mat is only imported with an alias: m::raiz"
        );
        assert!(l.contains(&"se_falhar") && l.contains(&"m"));
        let limpe = it.iter().find(|i| i.label == "limpe_tela").unwrap();
        assert_eq!(limpe.cursor, 12, "no parameters: cursor after ()");

        let (it, _) = complete(&h, "main.lep", text, "x = m::");
        let l = labels(&it);
        assert!(
            l.contains(&"raiz")
                && l.contains(&"semente")
                && l.contains(&"seno")
                && l.contains(&"pi"),
            "{l:?}"
        );
        let (it, _) = complete(&h, "main.lep", text, "lista.");
        let l = labels(&it);
        assert!(
            l.contains(&"tamanho")
                && l.contains(&"soma")
                && !l.contains(&"limpe_tela")
                && !l.contains(&"se")
        );
        let t = it.iter().find(|i| i.label == "tamanho").unwrap();
        assert_eq!(
            t.cursor,
            "tamanho()".len(),
            "the receiver is the only parameter"
        );

        let (it, _) = complete(&h, "main.lep", text, "importe \"");
        let l = labels(&it);
        assert!(l.contains(&"tela") && l.contains(&"lib/ajuda") && l.contains(&"./matriz"));
        assert!(!l.contains(&"main"), "not the file itself");
        let (it, _) = complete(&h, "lib/x.lep", "", "importe \"");
        assert!(
            labels(&it).contains(&"ajuda"),
            "relative to the file's folder"
        );
        assert!(complete(&h, "main.lep", text, "x = \"te").0.is_empty());

        let (it, _) = complete(&h, "main.lep", text, r#"importe "lib/a"#);
        assert!(labels(&it).contains(&"lib/ajuda"));
    }

    #[test]
    fn imported_names_follow_program_structure_and_paths_cross_folders() {
        let h = help_with(&[
            (
                "lib/ajuda.lep",
                "  dobro = funcao(x) {\n  local = x\n  local * 2\n}\n",
            ),
            ("outra/ajuda.v2.lep", ""),
            ("turma/main.lep", ""),
        ]);
        let source = "lib = importe \"../lib/ajuda\"\nlib::";
        let (exports, imports) = complete(&h, "turma/main.lep", source, source);
        assert_eq!(labels(&exports), ["dobro"]);
        assert_eq!(exports[0].params, "(x)");
        assert!(imports.contains("lib/ajuda.lep"));

        let (paths, _) = complete(&h, "turma/main.lep", "", "importe \"../");
        let paths = labels(&paths);
        assert!(paths.contains(&"../lib/ajuda"));
        assert!(paths.contains(&"../outra/ajuda.v2.lep"));
        assert!(!paths.contains(&"main"));
    }

    #[test]
    fn prefix_ignores_case_and_accents() {
        assert!(matches_prefix("aleatório", "aleato"));
        assert!(matches_prefix("função", "func"));
        assert!(matches_prefix("Escreva", "esc"));
        assert!(!matches_prefix("escreva", "x"));
        // GtkSourceView's word after `/` is just `a`; we keep the spec prefix.
        assert!(matches_prefix("lib/ajuda", "lib/a"));
        assert!(!matches_prefix("lib/ajuda", "a"));
        let ctx = lang::completion_context(r#"importe "lib/a"#);
        assert_eq!(prefix_of(&ctx), "lib/a");
        assert!(matches_prefix("lib/ajuda", prefix_of(&ctx)));
    }

    #[test]
    fn signature_and_help() {
        let h = help_with(FILES);
        let text = "importe \"tela\"\nsoma = funcao(a, b) { a + b }\n";
        let m = signature_markup(&h, "main.lep", text, "pinte(\"a\", ").unwrap();
        assert!(m.contains("<b><u>frente</u></b>"), "{m}");
        let m = signature_markup(&h, "main.lep", text, "\"a\".pinte(:verde, ").unwrap();
        assert!(
            m.contains("<b><u>fundo</u></b>"),
            "method call shifts by one: {m}"
        );
        let m = signature_markup(&h, "main.lep", text, "soma(1, ").unwrap();
        assert!(m.contains("<b><u>b</u></b>"), "{m}");
        let m = signature_markup(&h, "main.lep", text, "escreva(1, 2, ").unwrap();
        assert!(m.contains("<u>...</u>"), "variadic: {m}");
        assert_eq!(signature_markup(&h, "main.lep", text, "x = 1"), None);

        let m = help_markup(&h, "main.lep", text, "escreva(soma(1, 2))", 2).unwrap();
        assert!(m.contains("escreva(valor, ...)"), "{m}");
        let m = help_markup(&h, "main.lep", text, "escreva(soma(1, 2))", 10).unwrap();
        assert!(
            m.contains("soma = funcao(a, b)") && m.contains("linha 2"),
            "{m}"
        );
        assert_eq!(help_markup(&h, "main.lep", text, "se x {", 1), None);
        assert_eq!(help_markup(&h, "main.lep", text, "    ", 2), None);
        assert_eq!(help_markup(&h, "main.lep", text, "", 0), None);
    }

    #[test]
    fn go_to_definition() {
        let h = help_with(FILES);
        let text =
            "importe \"lib/ajuda\"\nsoma = funcao(a, b) { a + b }\nescreva(soma(dobro(1), 2))\n";
        assert_eq!(
            definition(&h, "main.lep", text, "escreva(soma(dobro(1), 2))", 9),
            Some(Target::Line {
                file: None,
                line: 2
            })
        );
        assert_eq!(
            definition(&h, "main.lep", text, "escreva(soma(dobro(1), 2))", 14),
            Some(Target::Line {
                file: Some("lib/ajuda.lep".into()),
                line: 1
            })
        );
        assert_eq!(
            definition(&h, "main.lep", text, "importe \"lib/ajuda\"", 12),
            Some(Target::File("lib/ajuda.lep".into()))
        );
        assert_eq!(
            definition(&h, "main.lep", text, "escreva(1)", 2),
            Some(Target::Native("escreva"))
        );
        assert_eq!(
            definition(&h, "main.lep", text, "importe \"tela\"", 10),
            None
        );
    }
}
