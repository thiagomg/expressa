#![cfg_attr(windows, windows_subsystem = "windows")]
// TreeView, TreeStore and MessageDialog are deprecated since GTK 4.10.
#![allow(deprecated)]

mod abas;
mod ajuda;
mod analysis;
mod app;
mod assist;
mod atalhos;
mod atualizacoes;
mod background;
mod busca_projeto;
mod cartesiano;
mod conflitos;
mod confirmacao;
mod console;
mod debug_sources;
#[cfg(test)]
mod debug_ui_tests;
#[cfg(test)]
mod dialogos_tests;
mod depuracao;
mod docs;
mod documentos;
mod editing;
mod editor;
mod escolher;
mod exec;
mod execucao;
mod execution_state;
mod exemplos;
#[cfg(test)]
pub(crate) mod gtk_test;
mod identidade;
mod indent;
mod janela_graf;
mod lang;
#[cfg(test)]
mod menu_contract_tests;
mod navegar;
mod operations;
mod painel_repl;
mod pares;
mod pendencias;
mod pendencias_ui;
mod prefs;
#[path = "../../tema.rs"]
mod tema;
mod preferencias;
#[cfg(test)]
mod principal_tests;
mod projeto;
mod recuperacao;
mod recursos;
#[cfg(test)]
mod responsiveness_tests;
mod rpc;
mod sessao;
mod shell;
mod sincronizacao;
mod store;
mod tutoriais;

// Domain modules own the handlers; this file wires the window. Re-exports keep
// existing `crate::open_path` / `crate::UiRc` paths used by sessao, abas, etc.
pub(crate) use app::*;
pub(crate) use depuracao::*;
pub(crate) use editor::*;
pub(crate) use execucao::*;
pub(crate) use projeto::*;
pub(crate) use shell::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gtk::gdk::Key;
use gtk::gio::{self, prelude::*};
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Button, CellRendererText, Entry, Label, Paned,
    ScrolledWindow, TreeStore, TreeView, TreeViewColumn,
};
use sourceview5::prelude::*;
use sourceview5::SearchSettings;

use console::Console;
use docs::Doc;
#[cfg(test)]
use exec::Workspace;
use execution_state::{Event as ExecutionEvent, ExecutionState};
use prefs::{Prefs, ThemeCss, expand_tilde, path_for_display};
use store::Files;

const APP_TITLE: &str = concat!("Expressa Aula ", env!("CARGO_PKG_VERSION"));

fn main() {
    if matches!(
        std::env::args_os()
            .nth(1)
            .as_deref()
            .and_then(std::ffi::OsStr::to_str),
        Some("--version" | "-V")
    ) {
        println!("expressa-aula {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    prepare_runtime_prefix();
    prefer_software_renderer_on_old_cpus();
    rpc::install_signal_handlers();
    let app = adw::Application::builder().application_id(APP_ID).build();
    if atalhos::MACOS {
        // The native application menu and Dock forward Quit to app.quit.
        let quit = gtk::gio::SimpleAction::new("quit", None);
        let app_weak = app.downgrade();
        quit.connect_activate(move |_, _| {
            if let Some(app) = app_weak.upgrade()
                && let Some(win) = app
                    .windows()
                    .into_iter()
                    .find_map(|win| win.downcast::<ApplicationWindow>().ok())
            {
                win.close();
            }
        });
        app.add_action(&quit);
    }
    let prefs = Prefs::load();
    app.connect_activate(move |app| {
        build_ui_with_prefs(app.upcast_ref(), true, prefs.clone());
    });
    app.run();
    if !background::persistence().flush(std::time::Duration::from_secs(3)) {
        eprintln!("não deu tempo de gravar a sessão e as preferências");
    }
}

/// Save the session and stop runs. Call this only after a busy run was
/// confirmed (`interrupcao_aceita`) or when nothing is running.
fn encerrar_janela(ui: &UiRc) {
    sessao::salvar(ui);
    sessao::limpar_copias(ui);
    fechar_janelas_filhas(ui);
    ui.borrow().closing.set(true);
    ui.borrow().execucao.operations.cancel_all();
    sessao::stop_copies(ui);
    for doc in all_docs(ui) {
        doc.cancel_pending();
    }
    ui.borrow().repl.encerrar();
    ui.borrow_mut().files.shutdown();
}

fn execucao_ocupada(ui: &UiRc) -> bool {
    ui.borrow()
        .execucao
        .execution
        .availability()
        .is_err()
}

/// Ask before interrupting a run. `depois` runs if the student accepts, or
/// immediately when the run is already idle.
fn perguntar_se_interrompe(
    ui: &UiRc,
    janela: &ApplicationWindow,
    depois: impl FnOnce() + 'static,
) {
    if !execucao_ocupada(ui) {
        depois();
        return;
    }
    let dialog = gtk::AlertDialog::builder()
        .modal(true)
        .message("Há uma execução em andamento")
        .detail(
            "Fechar agora interrompe o programa ou o envio dos arquivos. \
             A saída pode ficar para revisar depois.",
        )
        .buttons(["Cancelar", "Fechar"])
        .cancel_button(0)
        .default_button(0)
        .build();
    dialog.choose(Some(janela), None::<&gtk::gio::Cancellable>, move |r| {
        if r == Ok(1) {
            depois();
        }
    });
}

#[cfg(test)]
fn build_ui_state(app: &Application, startup: bool) -> UiRc {
    build_ui_with_prefs(app, startup, Prefs::default())
}

/// Preferences are read before entering GTK's event loop; tests inject defaults.
fn build_ui_with_prefs(app: &Application, startup: bool, prefs: Prefs) -> UiRc {
    // The simple context works around stuck dead keys with ibus, but on
    // macOS it consumes Command shortcuts before GTK dispatches them.
    if !atalhos::MACOS
        && let Some(settings) = gtk::Settings::default()
    {
        settings.set_gtk_im_module(Some("gtk-im-context-simple"));
    }

    let theme_css = ThemeCss::install();
    theme_css.apply_font(&prefs);

    let layout = Principal::load();
    let win: ApplicationWindow = layout.get("janela");
    win.set_application(Some(app));
    let project_path: Label = layout.get("caminho");
    if !prefs.pasta.is_empty() {
        let path = expand_tilde(&prefs.pasta);
        project_path.set_text(&path_for_display(&path));
        project_path.set_tooltip_text(Some(&path.display().to_string()));
    }

    #[allow(deprecated)]
    let store = TreeStore::new(&[glib::Type::STRING, glib::Type::STRING, glib::Type::BOOL]);
    let tree = TreeView::with_model(&store);
    tree.set_headers_visible(false);
    tree.set_enable_search(true);
    tree.set_search_column(0);
    let column = TreeViewColumn::new();
    let cell = CellRendererText::new();
    column.pack_start(&cell, true);
    column.add_attribute(&cell, "text", 0);
    // The row, not just the letters, is the click and highlight target.
    column.set_expand(true);
    tree.append_column(&column);

    let languages = language_manager();
    let lang_ok = languages.language("expressa").is_some();
    let schemes = style_scheme_manager();
    let search_settings = SearchSettings::new();
    search_settings.set_wrap_around(true);

    #[allow(deprecated)]
    let vars_store = TreeStore::new(&[glib::Type::STRING, glib::Type::STRING, glib::Type::STRING]);
    #[allow(deprecated)]
    let stack_store = TreeStore::new(&[glib::Type::STRING, glib::Type::STRING]);
    #[allow(deprecated)]
    let watch_store = TreeStore::new(&[glib::Type::STRING, glib::Type::STRING]);

    let console = Rc::new(Console::new());
    let graficos = cartesiano::Painel::new();
    graficos.set_application(app);
    let telas_graf = janela_graf::Painel::new();

    let menubar = load_menubar();
    let ui: UiRc = Rc::new(RefCell::new(Ui {
        depuracao: Depuracao {
            watches: Vec::new(),
            vars_store,
            stack_store,
            watch_store,
            barra_exec: layout.run_bar(),
        },
        execucao: Execucao {
            run: None,
            execution: ExecutionState::default(),
            operations: operations::Operations::new(layout.get("operacoes")),
            console,
            graficos,
            telas_graf,
            args_entry: layout.get("argumentos"),
            execution_sources: Arc::new(debug_sources::Sources::new()),
            last_execution_location: None,
            execution_breakpoints: Vec::new(),
            execution_editors: HashMap::new(),
            source_viewer: None,
        },
        project_epoch: 0,
        file_operations: HashMap::new(),
        next_file_operation: 0,
        navigation_epoch: 0,
        files: Files::None,
        project: String::new(),
        project_path,
        tree,
        store,
        project_files: Vec::new(),
        notebook: layout.get("abas"),
        docs: Vec::new(),
        untitled_count: 0,
        file_cache: RefCell::new(HashMap::new()),
        search_settings,
        search_entry: layout.get("buscar"),
        replace_entry: layout.get("substituir"),
        search_revealer: layout.get("busca"),
        status: layout.get("status"),
        avisos_editor: layout.get("avisos_editor"),
        aviso_editor: adw::Toast::builder().use_markup(false).timeout(2).build(),
        cursor_pos: layout.get("cursor"),
        diag_label: layout.get("diagnostico"),
        window: win.clone(),
        window_title: layout.get("titulo_janela"),
        languages,
        schemes,
        prefs,
        theme_css,
        help: None,
        closing: std::cell::Cell::new(false),
        interrupcao_aceita: std::cell::Cell::new(false),
        geracao_status: Rc::new(std::cell::Cell::new(0)),
        geracao_arvore: 0,
        abas_fechadas: Vec::new(),
        sessao_pronta: false,
        recuperacao_aberta: false,
        recovery_timer: RefCell::new(None),
        backup_busy: std::cell::Cell::new(false),
        backup_review: RefCell::new(None),
        sync_window: None,
        painel_inferior: layout.get("painel_inferior"),
        busca: None,
        repl: painel_repl::PainelRepl::new(),
        ajuda: ajuda::PainelAjuda::new(),
    }));
    registrar_status(&ui);
    let help = make_help(&ui);
    ui.borrow_mut().help = Some(help);
    let busca = busca_projeto::PainelBusca::new(&ui);
    ui.borrow_mut().busca = Some(busca);

    let args_row: GtkBox = layout.get("barra_argumentos");

    let file_scroll: ScrolledWindow = layout.get("arquivos");
    let output_scroll: ScrolledWindow = layout.get("saida");
    let bottom: GtkBox = layout.get("inferior");
    let body: Paned = layout.get("divisor_arquivos");
    let split: Paned = layout.get("divisor_depurador");
    let workspace: Paned = layout.get("divisor_ajuda");
    let editor_split: Paned = layout.get("divisor_editor");
    let debug_panel = PainelDepuracao::new(&ui);
    split.set_end_child(Some(&debug_panel));

    {
        let u = ui.borrow();
        file_scroll.set_child(Some(&u.tree));
        output_scroll.set_child(Some(&u.execucao.console.view));
        workspace.set_end_child(Some(&u.ajuda));
        bottom.prepend(&u.execucao.graficos.dock);
        let painel = &u.painel_inferior;
        if let Some(b) = &u.busca {
            painel.append_page(b, Some(&Label::new(Some("Busca"))));
        }
        painel.append_page(&u.repl, Some(&Label::new(Some("REPL"))));
        let repl = u.repl.clone();
        painel.connect_switch_page(move |_, widget, _| {
            if widget == repl.upcast_ref::<gtk::Widget>() {
                repl.garantir();
                let repl = repl.downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(repl) = repl.upgrade()
                        && repl.is_mapped()
                    {
                        repl.focar();
                    }
                });
            }
        });
    }

    let bar: gtk::PopoverMenuBar = layout.get("barra_menu");
    if atalhos::MACOS {
        app.set_menubar(Some(&menubar));
        bar.set_visible(false);
    } else {
        bar.set_menu_model(Some(&menubar));
    }
    install_menubar(
        &win,
        &ui,
        &layout.get("painel_arquivos"),
        debug_panel.upcast_ref(),
        &args_row,
        &bottom,
    );

    atualizacoes::instalar(&layout, startup);
    let args = ui.borrow().execucao.args_entry.clone();
    let indicator: Button = layout.get("argumentos_ativos");
    args.connect_changed(glib::clone!(
        #[weak]
        args_row,
        #[weak]
        indicator,
        move |args| {
            indicator.set_visible(!args_row.get_visible() && !parse_run_args(&args.text()).is_empty());
        }
    ));
    args_row.connect_visible_notify(glib::clone!(
        #[weak]
        ui,
        move |row| {
            if row.get_visible() {
                indicator.set_visible(false);
                args.grab_focus();
            } else {
                indicator.set_visible(!parse_run_args(&args.text()).is_empty());
                if let Some(doc) = current_doc(&ui) {
                    doc.view.grab_focus();
                }
            }
        }
    ));
    {
        let ui_o = Rc::clone(&ui);
        ui.borrow()
            .tree
            .connect_row_activated(move |_, path, _col| abrir_no(&ui_o, path));
    }
    {
        let ui_t = Rc::clone(&ui);
        ui.borrow().notebook.connect_switch_page(move |_, _, _| {
            let ui_t = Rc::clone(&ui_t);
            // After the switch completes (current_page is still the old one).
            glib::idle_add_local_once(move || {
                refresh_title(&ui_t);
                refresh_diag_label(&ui_t);
                if let Some(d) = current_doc(&ui_t) {
                    refresh_cursor(&ui_t, &d.buffer);
                    remember_arquivo(&ui_t, &d);
                }
            });
        });
    }
    {
        // Click on `erro: … em arquivo:linha`; clicks while reading keep the
        // cursor in the answer.
        let ui_o = Rc::clone(&ui);
        let click = gtk::GestureClick::new();
        click.set_button(1);
        click.connect_released(move |_, _, x, y| {
            let console = Rc::clone(&ui_o.borrow().execucao.console);
            if console.is_reading() {
                console.keep_cursor_in_input();
                return;
            }
            if let Some((file, line)) = console
                .line_at(x, y)
                .and_then(|l| console::parse_error_location(&l))
            {
                navigate_execution_error(&ui_o, &file, line, false);
            }
        });
        ui.borrow().execucao.console.view.add_controller(click);
    }
    {
        // Enter in the output pane answers `leia`.
        let console = Rc::clone(&ui.borrow().execucao.console);
        let keys = gtk::ShortcutController::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        for accel in ["Return", "KP_Enter"] {
            let c = Rc::clone(&console);
            add_shortcut_if(&keys, accel, move || c.commit_input());
        }
        console.view.add_controller(keys);
    }

    {
        // Do not use EventControllerKey on the window (defaults to Capture
        // and eats dead keys). Function keys go in their own Capture
        // controller: GtkPaned binds F6/F8 (cycle focus) and would swallow
        // them in Bubble. A ShortcutController only matches its own keys, so
        // dead keys still reach the editor.
        let shortcuts = gtk::ShortcutController::new();
        shortcuts.set_propagation_phase(gtk::PropagationPhase::Bubble);
        let fkeys = gtk::ShortcutController::new();
        fkeys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let k = |c: &gtk::ShortcutController, accel: &str, f: fn(&UiRc)| {
            let ui = Rc::clone(&ui);
            add_shortcut(c, accel, move || f(&ui));
        };
        k(&fkeys, "F5", |ui| executar(ui, false));
        k(&fkeys, "F6", |ui| executar(ui, true));
        k(&fkeys, "F9", toggle_breakpoint_here);
        k(&fkeys, "F10", |ui| send_debug_cmd(ui, "proximo"));
        k(&fkeys, "F11", |ui| send_debug_cmd(ui, "entrar"));
        k(&fkeys, "<Shift>F11", |ui| send_debug_cmd(ui, "sair"));
        add_shortcut(&fkeys, "F7", {
            let win = win.clone();
            move || trigger_win_action(&win, "mostrar-arquivos")
        });
        add_shortcut(&fkeys, "F8", {
            let win = win.clone();
            move || trigger_win_action(&win, "mostrar-painel")
        });
        add_shortcut(&fkeys, "<Shift>F8", {
            let win = win.clone();
            move || trigger_win_action(&win, "mostrar-argumentos")
        });
        add_shortcut(&fkeys, "<Primary>j", {
            let win = win.clone();
            move || trigger_win_action(&win, "mostrar-inferior")
        });
        add_shortcut(&fkeys, "<Primary><Shift>F12", {
            let win = win.clone();
            move || trigger_win_action(&win, "alternar-paineis")
        });
        k(&shortcuts, "<Primary>q", encerrar);
        k(&shortcuts, "<Primary>s", |ui| {
            if let Some(d) = current_doc(ui) {
                save_doc(ui, &d);
            }
        });
        k(&shortcuts, "<Primary>n", new_untitled_tab);
        k(&shortcuts, "<Primary>w", |ui| {
            close_current_tab(ui);
        });
        k(&shortcuts, "<Primary>f", show_search);
        k(&shortcuts, atalhos::TROCAR, show_search);
        k(&shortcuts, "<Primary>g", ir_para_linha);
        for accel in ["<Primary>equal", "<Primary>plus", "<Primary>KP_Add"] {
            k(&fkeys, accel, |ui| zoom(ui, 1));
        }
        for accel in ["<Primary>minus", "<Primary>KP_Subtract"] {
            k(&fkeys, accel, |ui| zoom(ui, -1));
        }
        k(&fkeys, "<Primary>0", |ui| zoom(ui, 0));
        // Capture: the editor would take Ctrl+Tab to move focus out.
        k(&fkeys, "<Control>Tab", |ui| abas::vizinha(ui, 1));
        k(&fkeys, atalhos::PROXIMA_ABA, |ui| abas::vizinha(ui, 1));
        // Shift+Tab arrives as ISO_Left_Tab.
        for accel in ["<Control><Shift>Tab", "<Control><Shift>ISO_Left_Tab"] {
            k(&fkeys, accel, |ui| abas::vizinha(ui, -1));
        }
        k(&fkeys, atalhos::ABA_ANTERIOR, |ui| abas::vizinha(ui, -1));
        for n in 1..=9u32 {
            let ui = Rc::clone(&ui);
            add_shortcut(
                &fkeys,
                &format!("{}{n}", atalhos::ABA_NUMERO_MOD),
                move || abas::numero(&ui, n),
            );
        }
        k(&shortcuts, "<Primary><Shift>t", abas::reabrir);
        k(&shortcuts, "<Primary>p", navegar::abrir_rapido);
        k(&shortcuts, "<Primary><Shift>f", buscar_no_projeto);
        k(&shortcuts, "<Primary><Shift>o", navegar::funcoes_do_arquivo);
        k(&shortcuts, "<Primary>comma", preferencias::mostrar);
        k(&shortcuts, "<Primary>question", |ui| {
            atalhos::mostrar(&ui.borrow().window)
        });
        win.add_controller(fkeys);
        win.add_controller(shortcuts);
    }
    connect(
        &layout.get::<Button>("proxima_ocorrencia"),
        &ui,
        search_next,
    );
    connect(
        &layout.get::<Button>("ocorrencia_anterior"),
        &ui,
        search_prev,
    );
    connect(&layout.get::<Button>("trocar"), &ui, search_replace_one);
    connect(
        &layout.get::<Button>("trocar_todas"),
        &ui,
        search_replace_all,
    );
    connect(&layout.get::<Button>("fechar_busca"), &ui, hide_search);
    // All tabs share these search settings.
    for (id, property) in [
        ("maiusculas", "case-sensitive"),
        ("palavra_inteira", "at-word-boundaries"),
        ("regex", "regex-enabled"),
    ] {
        layout
            .get::<gtk::ToggleButton>(id)
            .bind_property("active", &ui.borrow().search_settings, property)
            .sync_create()
            .build();
    }
    {
        let ui_s = Rc::clone(&ui);
        ui.borrow()
            .search_entry
            .connect_activate(move |_| search_next(&ui_s));
    }
    {
        let ui_s = Rc::clone(&ui);
        let search_keys = gtk::EventControllerKey::new();
        search_keys.connect_key_pressed(move |_, key, _, _| {
            if key == Key::Escape {
                hide_search(&ui_s);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        ui.borrow().search_entry.add_controller(search_keys);
    }
    {
        // Capture + released: a Popover shown on pressed is dismissed by the
        // same click. Parent later is the window so the ScrolledWindow does
        // not clip the menu. Claim so TreeView does not eat the event.
        let ui_t = Rc::clone(&ui);
        let tree = ui.borrow().tree.clone();
        let scroll = file_scroll.clone();
        let right = gtk::GestureClick::new();
        right.set_button(gtk::gdk::BUTTON_SECONDARY);
        right.set_propagation_phase(gtk::PropagationPhase::Capture);
        right.connect_pressed(|g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
        });
        right.connect_released(move |_, _, x, y| {
            let (tx, ty) = scroll.translate_coordinates(&tree, x, y).unwrap_or((x, y));
            tree_popup(&ui_t, tx, ty);
        });
        file_scroll.add_controller(right);
        let ui_del = Rc::clone(&ui);
        let del = gtk::EventControllerKey::new();
        del.connect_key_pressed(move |_, key, _, modifiers| {
            let mac_delete = atalhos::MACOS
                && key == Key::BackSpace
                && (modifiers & gtk::accelerator_get_default_mod_mask()) == atalhos::PRIMARY_MASK;
            if key == Key::Delete || key == Key::KP_Delete || mac_delete {
                let (rel, _) = selected_tree_entry(&ui_del);
                if !rel.is_empty() {
                    confirmar_apagar(&ui_del, &rel);
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        ui.borrow().tree.add_controller(del);
    }
    {
        let repl = ui.borrow().repl.downgrade();
        let weak = Rc::downgrade(&ui);
        win.connect_unrealize(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.borrow().closing.set(true);
                ui.borrow().execucao.operations.cancel_all();
                sessao::stop_copies(&ui);
                for doc in all_docs(&ui) {
                    doc.cancel_pending();
                }
            }
            if let Some(repl) = repl.upgrade() {
                repl.encerrar();
            }
        });
        let ui_close = Rc::clone(&ui);
        win.connect_close_request(move |w| {
            let ocupada = execucao_ocupada(&ui_close);
            let aceita = ui_close.borrow().interrupcao_aceita.get();
            // `closing` is not permission to kill a run. The unsaved dialog
            // used to set it and close again, and this branch then stopped
            // the program without asking.
            if ui_close.borrow().closing.get() && (!ocupada || aceita) {
                encerrar_janela(&ui_close);
                return glib::Propagation::Proceed;
            }
            let dirty: Vec<Rc<Doc>> = dirty_docs(&ui_close);
            if dirty.is_empty() && !ocupada {
                ui_close.borrow().interrupcao_aceita.set(true);
                encerrar_janela(&ui_close);
                return glib::Propagation::Proceed;
            }
            let ui_c = Rc::clone(&ui_close);
            let janela = w.clone();
            let seguir = move || {
                ui_c.borrow().interrupcao_aceita.set(true);
                ui_c.borrow().closing.set(true);
                janela.close();
            };
            if dirty.is_empty() {
                perguntar_se_interrompe(&ui_close, w, seguir);
                return glib::Propagation::Stop;
            }
            let ui_c = Rc::clone(&ui_close);
            let janela = w.clone();
            confirm_unsaved(&ui_close, dirty, move || {
                perguntar_se_interrompe(&ui_c, &janela, seguir);
            });
            glib::Propagation::Stop
        });
    }

    refresh_title(&ui);
    apply_theme(&ui);
    if !startup {
        return ui;
    }
    sessao::iniciar_copias(&ui);
    win.maximize();
    win.present();
    schedule_raise();
    {
        let ui_p = Rc::clone(&ui);
        glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            exemplos::oferecer(&ui_p, move |ui_p| {
                sessao::restaurar_sem_projeto(ui_p, move |ui_p, offered| {
                    if offered {
                        set_project_path(ui_p, "", None);
                        return;
                    }
                    let pasta = ui_p.borrow().prefs.pasta.clone();
                    async_result(
                        ui_p,
                        "Abrindo projeto inicial",
                        true,
                        move || {
                            let path = expand_tilde(&pasta);
                            let wide = store::pasta_larga(&path);
                            let valid = !pasta.is_empty() && !wide && path.is_dir();
                            Ok((path, valid, wide))
                        },
                        move |ui_p, result| {
                            let (pasta_path, valid, wide) = match result {
                                Ok(value) => value,
                                Err(e) => {
                                    set_status(ui_p, &e);
                                    return;
                                }
                            };
                            let opened = if valid {
                                open_local_project(ui_p, pasta_path);
                                true
                            } else {
                                if wide {
                                    let mut u = ui_p.borrow_mut();
                                    u.prefs.pasta.clear();
                                    u.prefs.save();
                                    drop(u);
                                    set_project_path(ui_p, "", None);
                                }
                                choose_local_folder(ui_p);
                                false
                            };
                            schedule_raise();
                            if !opened {
                                set_status(ui_p, "escolha a pasta do projeto");
                            }
                            if !lang_ok {
                                set_status(
                                    ui_p,
                                    "aviso: gramática Expressa não carregou; o texto fica sem cores",
                                );
                            }
                        },
                    );
                });
            });
        });
    }
    {
        // Place the splits once the window has its final size (the window
        // manager may maximize it a moment after it appears): re-apply
        // while the size changes, for up to 2 s.
        const OUTPUT_HEIGHT: i32 = 160;
        const DEBUG_PANEL_WIDTH: i32 = 320;
        let files_width = body.position();
        let last = std::cell::Cell::new((0, 0));
        let ticks = std::cell::Cell::new(0);
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let size = (split.allocated_width(), editor_split.allocated_height());
            if size != last.get() {
                last.set(size);
                body.set_position(files_width);
                if size.0 > DEBUG_PANEL_WIDTH + 400 {
                    split.set_position(size.0 - DEBUG_PANEL_WIDTH);
                }
                if size.1 > OUTPUT_HEIGHT + 200 {
                    editor_split.set_position(size.1 - OUTPUT_HEIGHT);
                }
            }
            ticks.set(ticks.get() + 1);
            if ticks.get() >= 20 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
    ui
}
