//! Shared application state (`Ui`) and the run handle. Other modules borrow this; they do not own a second copy.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Button, Entry, FlowBox, Label, Revealer, TreeStore, TreeView};
use sourceview5::{LanguageManager, SearchSettings, StyleSchemeManager};

use crate::assist::{Help, ViewHelp};
use crate::busca_projeto;
use crate::cartesiano;
use crate::console::Console;
use crate::debug_sources;
use crate::docs::Doc;
use crate::editor::HelpFile;
use crate::execution_state::ExecutionState;
use crate::janela_graf;
use crate::operations;
use crate::painel_repl;
use crate::prefs::{FontCss, Prefs, ThemeCss};
use crate::store::Files;

pub(crate) const APP_ID: &str = "dev.expressa.aula";
pub(crate) const DEFAULT_URL: &str = "http://127.0.0.1:50051";

/// A program running or being debugged.
pub(crate) struct Run {
    pub(crate) stopping: bool,
    pub(crate) debug_cmd: std::sync::mpsc::Sender<String>,
    pub(crate) paused: Option<(String, u32, bool)>,
}

/// IDE bar shown while a program is running (Rodar or Depurar).
pub(crate) struct BarraExec {
    pub(crate) caixa: FlowBox,
    pub(crate) estado: Label,
    pub(crate) continuar: Button,
    pub(crate) proximo: Button,
    pub(crate) entrar: Button,
    pub(crate) sair: Button,
    pub(crate) parar: Button,
}

pub(crate) const PRINCIPAL_UI: &str = include_str!("../res/ui/principal.ui");

/// Only needed while wiring the window. Ui retains the live widgets.
pub(crate) struct Principal(gtk::Builder);

impl Principal {
    pub(crate) fn load() -> Self {
        let builder = gtk::Builder::new();
        builder
            .add_from_string(PRINCIPAL_UI)
            .expect("principal.ui: erro ao carregar a janela");
        Self(builder)
    }

    pub(crate) fn get<T: IsA<glib::Object>>(&self, id: &str) -> T {
        self.0
            .object(id)
            .unwrap_or_else(|| panic!("principal.ui: esperado {} com id {id}", T::static_type()))
    }

    pub(crate) fn run_bar(&self) -> BarraExec {
        BarraExec {
            caixa: self.get("barra_execucao"),
            estado: self.get("estado_execucao"),
            continuar: self.get("continuar"),
            proximo: self.get("proximo"),
            entrar: self.get("entrar"),
            sair: self.get("sair"),
            parar: self.get("parar"),
        }
    }
}

/// Debugger panel, run bar, and the paused-source viewer.
pub(crate) struct Depuracao {
    pub(crate) watches: Vec<String>,
    pub(crate) vars_store: TreeStore,
    pub(crate) stack_store: TreeStore,
    pub(crate) watch_store: TreeStore,
    pub(crate) watch_entry: Entry,
    pub(crate) barra_exec: BarraExec,
}

/// Run handle, output, graphics windows, and the source snapshot of this run.
pub(crate) struct Execucao {
    pub(crate) run: Option<Run>,
    pub(crate) execution: ExecutionState,
    pub(crate) operations: Rc<operations::Operations>,
    pub(crate) console: Rc<Console>,
    pub(crate) graficos: Rc<cartesiano::Painel>,
    pub(crate) telas_graf: Rc<janela_graf::Painel>,
    pub(crate) args_entry: Entry,
    pub(crate) execution_sources: Arc<debug_sources::Sources>,
    pub(crate) last_execution_location: Option<(String, u32, bool)>,
    pub(crate) execution_breakpoints: Vec<(String, u32)>,
    pub(crate) execution_editors: HashMap<String, std::rc::Weak<Doc>>,
    pub(crate) source_viewer: Option<Rc<debug_sources::Viewer>>,
}

pub(crate) struct Ui {
    pub(crate) depuracao: Depuracao,
    pub(crate) execucao: Execucao,
    pub(crate) project_epoch: u64,
    pub(crate) file_operations: HashMap<String, u64>,
    pub(crate) next_file_operation: u64,
    pub(crate) navigation_epoch: u64,
    pub(crate) listing_epoch: u64,
    pub(crate) remote_menu: gio::Menu,
    pub(crate) projects_menu: gio::Menu,
    pub(crate) files: Files,
    /// Folder name locally, student name on a remote server.
    pub(crate) project: String,
    /// Full local path or `url — aula-data/aluno`, shown on the status bar.
    pub(crate) project_path: Label,
    pub(crate) tree: TreeView,
    pub(crate) store: TreeStore,
    pub(crate) project_files: Vec<String>,
    pub(crate) notebook: gtk::Notebook,
    pub(crate) docs: Vec<(Rc<Doc>, Rc<ViewHelp>)>,
    pub(crate) untitled_count: u32,
    /// Project files loaded for language help.
    pub(crate) file_cache: RefCell<HashMap<String, HelpFile>>,
    pub(crate) search_settings: SearchSettings,
    pub(crate) search_entry: Entry,
    pub(crate) replace_entry: Entry,
    pub(crate) search_revealer: Revealer,
    pub(crate) status: Label,
    pub(crate) cursor_pos: Label,
    pub(crate) diag_label: Label,
    pub(crate) window: ApplicationWindow,
    /// Kept alive so GtkSourceView does not drop the Expressa language spec.
    pub(crate) languages: LanguageManager,
    pub(crate) schemes: StyleSchemeManager,
    pub(crate) prefs: Prefs,
    pub(crate) font_css: FontCss,
    pub(crate) theme_css: ThemeCss,
    pub(crate) help: Option<Rc<Help>>,
    /// Unsaved changes were handled: the window may close now.
    /// Set only after an in-progress run was confirmed, or when nothing is
    /// running. `unrealize` also sets it because the window is already going.
    pub(crate) closing: std::cell::Cell<bool>,
    /// The close dialog for a busy run was accepted. `closing` alone does
    /// not authorize killing that run.
    pub(crate) interrupcao_aceita: Cell<bool>,
    /// Bumped by every `set_status`. Shared with the idle callback, which
    /// cannot borrow `Ui` while the caller still holds it.
    pub(crate) geracao_status: Rc<Cell<u64>>,
    /// Bumped by each tree listing; an older listing that comes back late
    /// is dropped.
    pub(crate) geracao_arvore: u64,
    /// Tabs the user closed (file, line), last one at the end: Ctrl+Shift+T.
    pub(crate) abas_fechadas: Vec<(String, u32)>,
    /// The open project's session was restored (and its unsaved copies
    /// dealt with): from now on it can be saved over (`sessao.rs`).
    pub(crate) sessao_pronta: bool,
    pub(crate) recuperacao_aberta: bool,
    pub(crate) recovery_timer: RefCell<Option<glib::SourceId>>,
    pub(crate) backup_busy: std::cell::Cell<bool>,
    pub(crate) backup_review: RefCell<Option<Box<dyn FnOnce(&UiRc, bool)>>>,
    pub(crate) sync_window: Option<gtk::Window>,
    /// Below the editor: Saída (program output), Busca, REPL.
    pub(crate) painel_inferior: gtk::Notebook,
    pub(crate) busca: Option<Rc<busca_projeto::PainelBusca>>,
    pub(crate) repl: Rc<painel_repl::PainelRepl>,
    pub(crate) ajuda: Rc<crate::ajuda::PainelAjuda>,
}

pub(crate) type UiRc = Rc<RefCell<Ui>>;
