//! Window chrome: menubar, shortcuts, CSS, status, dialogs, and platform startup.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::gio::{self, prelude::*};
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    ApplicationWindow, Box as GtkBox, Button, Entry, Label, Orientation, Paned, ScrolledWindow,
};
use sourceview5::LanguageManager;

use crate::docs::Doc;
use crate::prefs::path_for_display;
use crate::*;

pub(crate) fn editor_panes(
    editor: &impl IsA<gtk::Widget>,
    bottom: &impl IsA<gtk::Widget>,
) -> Paned {
    let pane = Paned::new(Orientation::Vertical);
    pane.add_css_class("aula-paned");
    pane.set_wide_handle(false);
    pane.set_start_child(Some(editor));
    pane.set_end_child(Some(bottom));
    pane.set_resize_start_child(true);
    pane.set_resize_end_child(false);
    pane.set_shrink_start_child(true);
    pane.set_shrink_end_child(false);
    pane
}

pub(crate) fn encerrar(ui: &UiRc) {
    let w = ui.borrow().window.clone();
    w.close();
}

pub(crate) fn fechar_janelas_filhas(ui: &UiRc) {
    let (graficos, telas_graf) = {
        let u = ui.borrow();
        (
            Rc::clone(&u.execucao.graficos),
            Rc::clone(&u.execucao.telas_graf),
        )
    };
    graficos.fechar_janela_destacada();
    telas_graf.fechar_todas();
}

pub(crate) fn open_ajuda(ui: &UiRc) {
    let (panel, focus) = {
        let u = ui.borrow();
        (Rc::clone(&u.ajuda), gtk::prelude::GtkWindowExt::focus(&u.window))
    };
    panel.open(focus.as_ref());
}

pub(crate) fn connect(button: &impl IsA<Button>, ui: &UiRc, f: impl Fn(&UiRc) + 'static) {
    let ui = Rc::clone(ui);
    button.connect_clicked(move |_| f(&ui));
}

pub(crate) fn add_shortcut(
    controller: &gtk::ShortcutController,
    accel: &str,
    f: impl Fn() + 'static,
) {
    add_shortcut_if(controller, accel, move || {
        f();
        true
    });
}

pub(crate) fn menu_item(label: &str, action: &str, accel: Option<&str>) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(label), Some(action));
    if let Some(accel) = accel {
        item.set_attribute_value(
            "accel",
            Some(&atalhos::acelerador(accel).as_ref().to_variant()),
        );
    }
    item
}

pub(crate) fn menu_radio(label: &str, action: &str, target: &str) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(label), None);
    item.set_action_and_target_value(Some(action), Some(&target.to_variant()));
    item
}

pub(crate) fn add_win_action(
    win: &ApplicationWindow,
    ui: &UiRc,
    name: &str,
    f: impl Fn(&UiRc) + 'static,
) -> gio::SimpleAction {
    let action = gio::SimpleAction::new(name, None);
    let ui = Rc::clone(ui);
    action.connect_activate(move |_, _| f(&ui));
    win.add_action(&action);
    action
}

pub(crate) fn add_win_toggle(
    win: &ApplicationWindow,
    name: &str,
    initial: bool,
    f: impl Fn(bool) + 'static,
) -> gio::SimpleAction {
    let action = gio::SimpleAction::new_stateful(name, None, &initial.to_variant());
    // Stateful actions: GTK toggles via change-state (menu checkbox, activate).
    // Connecting activate and inverting again would flip twice.
    action.connect_change_state(move |a, value| {
        let Some(value) = value else { return };
        let on = value.get::<bool>().unwrap_or(initial);
        if a.state().and_then(|v| v.get::<bool>()) == Some(on) {
            return;
        }
        a.set_state(value);
        f(on);
    });
    win.add_action(&action);
    action
}

pub(crate) fn set_action_enabled(win: &ApplicationWindow, name: &str, on: bool) {
    if let Some(a) = win.lookup_action(name)
        && let Ok(a) = a.downcast::<gio::SimpleAction>()
    {
        a.set_enabled(on);
    }
}

/// Hide the auxiliary panels together, then restore their individual visibility.
/// Use the same actions as the menu so its checkmarks always follow the layout.
fn install_panel_actions(
    win: &ApplicationWindow,
    panels: &[(&str, gtk::Widget)],
    focus_editor: impl Fn() + 'static,
) {
    let actions: Vec<_> = panels
        .iter()
        .map(|(name, widget)| {
            let panel = widget.clone();
            add_win_toggle(win, name, widget.get_visible(), move |on| {
                panel.set_visible(on)
            })
        })
        .collect();
    let saved = RefCell::new(None::<Vec<bool>>);
    let action = gio::SimpleAction::new("alternar-paineis", None);
    action.connect_activate(move |_, _| {
        let previous = saved.borrow_mut().take();
        if let Some(previous) = previous {
            for (panel, visible) in actions.iter().zip(previous) {
                panel.change_state(&visible.to_variant());
            }
        } else {
            let previous: Vec<_> = actions
                .iter()
                .map(|a| a.state().and_then(|v| v.get::<bool>()).unwrap_or(true))
                .collect();
            // If everything is already hidden, this command reveals all panels.
            if previous.iter().all(|visible| !visible) {
                for panel in &actions {
                    panel.change_state(&true.to_variant());
                }
            } else {
                saved.replace(Some(previous));
                for panel in &actions {
                    panel.change_state(&false.to_variant());
                }
            }
        }
        focus_editor();
    });
    win.add_action(&action);
}

fn restore_panel_visibility(win: &ApplicationWindow, ui: &UiRc) {
    let panels = {
        let u = ui.borrow();
        [
            ("mostrar-argumentos", u.prefs.mostrar_argumentos),
            ("mostrar-painel", u.prefs.mostrar_painel),
            ("mostrar-inferior", u.prefs.mostrar_inferior),
        ]
    };
    for (name, visible) in panels {
        let action = win.lookup_action(name).expect("panel action installed");
        action.change_state(&visible.to_variant());
        let ui = Rc::downgrade(ui);
        action.connect_state_notify(move |action| {
            let Some(ui) = ui.upgrade() else { return };
            let Some(visible) = action.state().and_then(|v| v.get::<bool>()) else {
                return;
            };
            let mut u = ui.borrow_mut();
            match name {
                "mostrar-argumentos" => u.prefs.mostrar_argumentos = visible,
                "mostrar-painel" => u.prefs.mostrar_painel = visible,
                _ => u.prefs.mostrar_inferior = visible,
            }
            u.prefs.save();
        });
    }
}

pub(crate) fn trigger_win_action(win: &ApplicationWindow, name: &str) {
    if let Some(a) = win.lookup_action(name) {
        gio::prelude::ActionExt::activate(&a, None);
    }
}

pub(crate) fn set_action_state_str(win: &ApplicationWindow, name: &str, value: &str) {
    if let Some(a) = win.lookup_action(name)
        && let Ok(a) = a.downcast::<gio::SimpleAction>()
    {
        a.set_state(&value.to_variant());
    }
}

pub(crate) fn set_project_path(ui: &UiRc, shown: &str, tooltip: Option<&str>) {
    let u = ui.borrow();
    u.project_path.set_text(shown);
    if tooltip.unwrap_or("").is_empty() {
        u.project_path.set_tooltip_text(None);
    } else {
        u.project_path.set_tooltip_text(tooltip);
    }
}

pub(crate) fn set_local_project_path(ui: &UiRc, path: &std::path::Path) {
    let full = path.display().to_string();
    set_project_path(ui, &path_for_display(path), Some(&full));
}

pub(crate) fn install_menubar(
    win: &ApplicationWindow,
    ui: &UiRc,
    file_scroll: &ScrolledWindow,
    debug_panel: &GtkBox,
    args_row: &GtkBox,
    bottom: &GtkBox,
) {
    add_win_action(win, ui, "novo", new_untitled_tab);
    add_win_action(win, ui, "salvar", |ui| {
        if let Some(d) = current_doc(ui) {
            save_doc(ui, &d);
        }
    });
    add_win_action(win, ui, "fechar-aba", |ui| {
        close_current_tab(ui);
    });
    add_win_action(win, ui, "pasta", |ui| {
        choose_local_folder(ui);
    });
    add_win_action(win, ui, "servidor", ask_server);
    add_win_action(win, ui, "trocar-projeto", trocar_projeto);
    add_win_action(win, ui, "recentes", navegar::recentes);
    add_win_action(
        win,
        ui,
        "servidores-anteriores",
        navegar::servidores_anteriores,
    );
    add_win_action(win, ui, "novo-projeto-remoto", trocar_projeto);
    add_win_action(win, ui, "sincronizacao", sincronizacao::show)
        .set_enabled(ui.borrow().files.is_remote());
    add_win_action(win, ui, "buscar-projeto", buscar_no_projeto);
    add_win_action(win, ui, "repl", mostrar_repl);
    add_win_action(win, ui, "ver-fonte-executada", inspect_execution_source);
    set_action_enabled(win, "ver-fonte-executada", false);
    add_win_action(win, ui, "abrir-rapido", navegar::abrir_rapido);
    add_win_action(win, ui, "funcoes", navegar::funcoes_do_arquivo);
    add_win_action(win, ui, "executar", |ui| executar(ui, false));
    add_win_action(win, ui, "depurar", |ui| executar(ui, true));
    add_win_action(win, ui, "parar", |ui| send_debug_cmd(ui, "terminar"));
    add_win_action(win, ui, "continuar", |ui| send_debug_cmd(ui, "continuar"));
    add_win_action(win, ui, "proximo", |ui| send_debug_cmd(ui, "proximo"));
    add_win_action(win, ui, "entrar", |ui| send_debug_cmd(ui, "entrar"));
    add_win_action(win, ui, "sair", |ui| send_debug_cmd(ui, "sair"));
    add_win_action(win, ui, "ponto", toggle_breakpoint_here);
    add_win_action(win, ui, "preferencias", crate::preferencias::mostrar);
    add_win_action(win, ui, "letra-maior", |ui| zoom(ui, 1));
    add_win_action(win, ui, "letra-menor", |ui| zoom(ui, -1));
    add_win_action(win, ui, "letra-normal", |ui| zoom(ui, 0));
    add_win_action(win, ui, "ajuda", open_ajuda);
    add_win_action(win, ui, "atalhos", |ui| {
        atalhos::mostrar(&ui.borrow().window)
    });
    add_win_action(win, ui, "tutoriais", |ui| {
        if let Err(e) = tutoriais::spawn_tutorial() {
            set_status(ui, &e);
        }
    });
    add_win_action(win, ui, "buscar", show_search);
    add_win_action(win, ui, "ir-linha", ir_para_linha);
    add_win_action(win, ui, "encerrar", encerrar);
    for name in ["continuar", "proximo", "entrar", "sair", "parar"] {
        set_action_enabled(win, name, false);
    }

    install_panel_actions(
        win,
        &[
            ("mostrar-arquivos", file_scroll.clone().upcast()),
            ("mostrar-painel", debug_panel.clone().upcast()),
            ("mostrar-argumentos", args_row.clone().upcast()),
            ("mostrar-inferior", bottom.clone().upcast()),
        ],
        {
            let ui = Rc::clone(ui);
            move || {
                if let Some(d) = current_doc(&ui) {
                    d.view.grab_focus();
                }
            }
        },
    );
    restore_panel_visibility(win, ui);
    {
        let dark = ui.borrow().prefs.dark;
        let initial = if dark { "escuro" } else { "claro" };
        let action = gio::SimpleAction::new_stateful(
            "tema",
            Some(gtk::glib::VariantTy::STRING),
            &initial.to_variant(),
        );
        let ui = Rc::clone(ui);
        action.connect_change_state(move |a, value| {
            let Some(value) = value else { return };
            if a.state().as_ref() == Some(value) {
                return;
            }
            a.set_state(value);
            set_dark(&ui, value.str() == Some("escuro"));
        });
        win.add_action(&action);
    }

    let arquivo = gio::Menu::new();
    arquivo.append_item(&menu_item("_Novo", "win.novo", Some("<Primary>n")));
    arquivo.append_item(&menu_item("_Salvar", "win.salvar", Some("<Primary>s")));
    arquivo.append_item(&menu_item(
        "_Fechar aba",
        "win.fechar-aba",
        Some("<Primary>w"),
    ));
    projetos_menu::install(ui, &arquivo);
    let sair = gio::Menu::new();
    sair.append_item(&menu_item("Sa_ir", "win.encerrar", Some("<Primary>q")));
    arquivo.append_section(None, &sair);

    let exec = gio::Menu::new();
    exec.append_item(&menu_item("_Executar", "win.executar", Some("F5")));
    exec.append_item(&menu_item("_Depurar", "win.depurar", Some("F6")));
    exec.append_item(&menu_item("_Parar", "win.parar", None));

    let debug = gio::Menu::new();
    debug.append_item(&menu_item("_Continuar", "win.continuar", Some("F5")));
    debug.append_item(&menu_item("_Próximo", "win.proximo", Some("F10")));
    debug.append_item(&menu_item("E_ntrar", "win.entrar", Some("F11")));
    debug.append_item(&menu_item(
        "Sair da _função",
        "win.sair",
        Some("<Shift>F11"),
    ));
    debug.append_item(&menu_item("Pon_to de parada", "win.ponto", Some("F9")));

    let ver = gio::Menu::new();
    ver.append_item(&menu_item("_Arquivos", "win.mostrar-arquivos", Some("F7")));
    ver.append_item(&menu_item(
        "Painel _depurar",
        "win.mostrar-painel",
        Some("F8"),
    ));
    ver.append_item(&menu_item(
        "Painel _inferior",
        "win.mostrar-inferior",
        Some("<Primary>j"),
    ));
    ver.append_item(&menu_item(
        "Ar_gumentos",
        "win.mostrar-argumentos",
        Some("<Shift>F8"),
    ));
    ver.append_item(&menu_item(
        "Esconder/restaurar painéis",
        "win.alternar-paineis",
        Some("<Primary><Shift>F12"),
    ));
    ver.append_item(&menu_item("_Buscar", "win.buscar", Some("<Primary>f")));
    ver.append_item(&menu_item(
        "Buscar no pro_jeto",
        "win.buscar-projeto",
        Some("<Primary><Shift>f"),
    ));
    ver.append_item(&menu_item("_REPL", "win.repl", None));
    ver.append_item(&menu_item(
        "Ver código executado",
        "win.ver-fonte-executada",
        None,
    ));
    ver.append_item(&menu_item(
        "Abrir arquivo do _projeto…",
        "win.abrir-rapido",
        Some("<Primary>p"),
    ));
    ver.append_item(&menu_item(
        "_Funções do arquivo…",
        "win.funcoes",
        Some("<Primary><Shift>o"),
    ));
    ver.append_item(&menu_item(
        "_Ir para linha",
        "win.ir-linha",
        Some("<Primary>g"),
    ));
    let aparencia = gio::Menu::new();
    aparencia.append_item(&menu_item(
        "Letra _maior",
        "win.letra-maior",
        Some("<Primary>equal"),
    ));
    aparencia.append_item(&menu_item(
        "Letra m_enor",
        "win.letra-menor",
        Some("<Primary>minus"),
    ));
    aparencia.append_item(&menu_item(
        "_Tamanho normal",
        "win.letra-normal",
        Some("<Primary>0"),
    ));
    let tema = gio::Menu::new();
    tema.append_item(&menu_radio("_Claro", "win.tema", "claro"));
    tema.append_item(&menu_radio("E_scuro", "win.tema", "escuro"));
    aparencia.append_section(None, &tema);
    ver.append_section(None, &aparencia);
    ver.append_item(&menu_item(
        "_Preferências…",
        "win.preferencias",
        Some("<Primary>comma"),
    ));

    let ajuda = gio::Menu::new();
    ajuda.append_item(&menu_item("_Tutoriais", "win.tutoriais", None));
    ajuda.append_item(&menu_item("_Funções nativas", "win.ajuda", Some("F1")));
    ajuda.append_item(&menu_item(
        "_Atalhos do teclado",
        "win.atalhos",
        Some("<Primary>question"),
    ));

    let model = gio::Menu::new();
    model.append_submenu(Some("_Arquivo"), &arquivo);
    model.append_submenu(Some("_Executar"), &exec);
    model.append_submenu(Some("_Depurar"), &debug);
    model.append_submenu(Some("_Ver"), &ver);
    model.append_submenu(Some("A_juda"), &ajuda);

    if let Some(app) = win.application() {
        app.set_menubar(Some(&model));
    }
    win.set_show_menubar(true);
    menu_teclado::install(win);
}

/// Like `add_shortcut`, but `f` returning false lets the key through.
pub(crate) fn add_shortcut_if(
    controller: &gtk::ShortcutController,
    accel: &str,
    f: impl Fn() -> bool + 'static,
) {
    let Some(trigger) = gtk::ShortcutTrigger::parse_string(atalhos::acelerador(accel).as_ref())
    else {
        return;
    };
    controller.add_shortcut(gtk::Shortcut::new(
        Some(trigger),
        Some(gtk::CallbackAction::new(move |_, _| {
            if f() {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        })),
    ));
}

pub(crate) fn install_css() {
    let css = gtk::CssProvider::new();
    css.load_from_data(
        "
        paned.aula-paned > separator {
            min-width: 4px;
            min-height: 4px;
            margin: 0;
            background-color: alpha(currentColor, 0.12);
        }
        flowbox.aula-run-bar { padding: 0; }
        flowbox.aula-run-bar > flowboxchild { padding: 0; }
        flowbox.aula-run-bar button:disabled,
        flowbox.aula-run-bar button:disabled:hover {
            background-image: none;
            background-color: alpha(currentColor, 0.08);
            color: alpha(currentColor, 0.40);
            border-color: alpha(currentColor, 0.12);
        }
        flowbox.aula-run-bar button:disabled label { color: inherit; }
        menubar { padding: 2px 8px 0 8px; }
        .aula-ajuda-topo, .aula-ajuda-detalhes { padding: 10px 12px; }
        .aula-ajuda row { padding: 5px 12px; }
        .aula-ajuda-assinatura { font-weight: bold; }
        .aula-ajuda-exemplo {
            background-color: alpha(currentColor, 0.07);
            border-radius: 4px;
            padding: 8px;
        }
        paned.aula-paned > separator:hover {
            background-color: alpha(currentColor, 0.28);
        }
        /* GtkSourceView default is 150px; that clips name, params and nativa. */
        popover.completion > contents,
        assistant.completion > contents {
            min-width: 32em;
        }
        popover.menu > contents {
            min-width: 0;
        }
        popover.aula-context-menu > contents {
            min-width: 190px;
            border-radius: 4px;
            padding: 4px 0;
        }
        popover.aula-context-menu modelbutton,
        popover.aula-context-menu button.model {
            min-height: 24px;
            margin: 0;
            padding: 2px 12px;
            border: none;
            border-radius: 0;
            background: none;
            box-shadow: none;
            outline: none;
        }
        popover.aula-context-menu modelbutton:hover,
        popover.aula-context-menu modelbutton:selected,
        popover.aula-context-menu modelbutton:focus-visible,
        popover.aula-context-menu button.model:hover,
        popover.aula-context-menu button.model:selected,
        popover.aula-context-menu button.model:focus-visible {
            background-color: @aula_hover;
        }
        popover.aula-context-menu separator {
            min-height: 1px;
            margin: 4px 8px;
            background-color: @aula_border;
        }
        ",
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Documents copy created by the installer, if it already exists.
pub(crate) fn existing_exemplos_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(d) = crate::exemplos::dest_dir() {
        candidates.push(d);
    }
    if let Some(docs) = glib::user_special_dir(glib::UserDirectory::Documents)
        && !docs.as_os_str().is_empty()
    {
        candidates.push(docs.join("Expressa").join("exemplos"));
        // Keep examples from older installers accessible until the new copy exists.
        candidates.push(docs.join("Expressa Aula").join("exemplos"));
    }
    candidates.push(glib::user_data_dir().join("expressa-aula").join("exemplos"));
    candidates
        .into_iter()
        .find(|dir| dir.join("linguagem").is_dir())
}

pub(crate) fn data_dir() -> PathBuf {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("res");
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let bundled = dir.join("res");
        if bundled.join("language-specs").is_dir() {
            return bundled;
        }
        // Cargo runs the editor from the profile directory and tests from its
        // deps subdirectory. Use the checkout's assets for both.
        if Path::new(env!("OUT_DIR"))
            .ancestors()
            .nth(3)
            .is_some_and(|profile| dir.starts_with(profile))
            && checkout.join("language-specs").is_dir()
        {
            return checkout;
        }
    }
    let share = PathBuf::from("/usr/share/expressa-aula");
    if share.join("language-specs").is_dir() {
        return share;
    }
    checkout
}

/// GTK 4's GL renderer is often unusable on Intel GMA / Core 2-class GPUs.
/// Leave `GSK_RENDERER` alone when the user already set it.
pub(crate) fn prefer_software_renderer_on_old_cpus() {
    if std::env::var_os("GSK_RENDERER").is_some() {
        return;
    }
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    if should_use_cairo_renderer(cores, cpu_has_avx()) {
        // SAFETY: GTK has not started yet; same pattern as `prepare_runtime_prefix`.
        unsafe {
            std::env::set_var("GSK_RENDERER", "cairo");
        }
    }
}

pub(crate) fn should_use_cairo_renderer(cores: usize, has_avx: bool) -> bool {
    cores <= 2 && !has_avx
}

fn cpu_has_avx() -> bool {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        std::is_x86_feature_detected!("avx")
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
    {
        true
    }
}

/// A packaged build keeps GTK data beside the exe. Point GLib, GDK and
/// fontconfig at that tree before GTK starts. A dev build has no `share/`
/// next to the binary and keeps using `deps/gtk` from the environment.
pub(crate) fn prepare_runtime_prefix() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    let schemas = dir.join("share").join("glib-2.0").join("schemas");
    if !schemas.join("gschemas.compiled").is_file() {
        return;
    }
    let fonts = dir.join("etc").join("fonts").join("fonts.conf");
    let loaders = dir
        .join("lib")
        .join("gdk-pixbuf-2.0")
        .join("2.10.0")
        .join("loaders.cache");
    let share = dir.join("share");
    unsafe {
        std::env::set_var("GSETTINGS_SCHEMA_DIR", &schemas);
        if fonts.is_file() {
            std::env::set_var("FONTCONFIG_FILE", &fonts);
        }
        if loaders.is_file() {
            std::env::set_var("GDK_PIXBUF_MODULE_FILE", &loaders);
        }
        if share.is_dir() {
            std::env::set_var("XDG_DATA_DIRS", &share);
        }
    }
}

pub(crate) fn language_manager() -> LanguageManager {
    // GtkSourceView 5 search paths are the folders that *contain* *.lang
    // files (e.g. .../language-specs), not the parent of that folder.
    let lm = LanguageManager::default();
    if let Some(path) = data_dir().join("language-specs").to_str() {
        lm.prepend_search_path(path);
    }
    lm
}

thread_local! {
    /// `Rc` pointer of each `Ui` → its status generation. The counter also
    /// lives on `Ui`, but `set_status` often runs while that `RefCell` is
    /// already borrowed, so the idle path reads the clone registered here.
    static GERACAO_STATUS: RefCell<Vec<(usize, Rc<Cell<u64>>)>> =
        const { RefCell::new(Vec::new()) };
}

pub(crate) fn registrar_status(ui: &UiRc) {
    let chave = Rc::as_ptr(ui) as usize;
    let celula = Rc::clone(&ui.borrow().geracao_status);
    GERACAO_STATUS.with(|lista| {
        let mut lista = lista.borrow_mut();
        if let Some(entrada) = lista.iter_mut().find(|(k, _)| *k == chave) {
            entrada.1 = celula;
        } else {
            lista.push((chave, celula));
        }
    });
}

fn celula_do_status(ui: &UiRc) -> Option<Rc<Cell<u64>>> {
    let chave = Rc::as_ptr(ui) as usize;
    GERACAO_STATUS.with(|lista| {
        lista
            .borrow()
            .iter()
            .find(|(k, _)| *k == chave)
            .map(|(_, celula)| Rc::clone(celula))
    })
}

pub(crate) fn set_status(ui: &UiRc, text: &str) {
    let Some(celula) = celula_do_status(ui) else {
        if let Ok(u) = ui.try_borrow() {
            u.status.set_text(text);
        }
        return;
    };
    let geracao = celula.get().wrapping_add(1);
    celula.set(geracao);
    aplicar_status(Rc::clone(ui), celula, geracao, text.to_string());
}

fn aplicar_status(ui: UiRc, celula: Rc<Cell<u64>>, geracao: u64, texto: String) {
    if celula.get() != geracao {
        return;
    }
    if let Ok(u) = ui.try_borrow() {
        if celula.get() == geracao {
            u.status.set_text(&texto);
        }
        return;
    }
    // Still borrowed. Try the same message again; a newer `set_status`
    // has a higher generation and this one gives up.
    glib::idle_add_local_once(move || aplicar_status(ui, celula, geracao, texto));
}

pub(crate) fn refresh_cursor(ui: &UiRc, buffer: &sourceview5::Buffer) {
    let it = buffer.iter_at_mark(&buffer.get_insert());
    let text = format!("{}:{}", it.line() + 1, it.line_offset() + 1);
    if let Ok(u) = ui.try_borrow() {
        u.cursor_pos.set_text(&text);
    }
}

pub(crate) fn remember_arquivo(ui: &UiRc, doc: &Doc) {
    let Some(path) = doc.path.borrow().clone() else {
        return;
    };
    if let Ok(mut u) = ui.try_borrow_mut()
        && u.prefs.arquivo != path
    {
        u.prefs.arquivo = path;
        u.prefs.save();
    }
    sessao::salvar(ui);
}

/// Last path component without a dot gets `.lep`. A dot in a folder name
/// (`aula.v2/prog`) does not count.
pub(crate) fn com_extensao_lep(nome: &str) -> String {
    let nome = nome.trim().trim_start_matches('/');
    let arquivo = nome.rsplit('/').next().unwrap_or(nome);
    if arquivo.contains('.') {
        nome.to_string()
    } else if nome.is_empty() {
        nome.to_string()
    } else {
        format!("{nome}.lep")
    }
}

/// Words separated by whitespace. `"..."` and `'...'` are one argument.
/// A backslash keeps the next character, including inside quotes.
pub(crate) fn parse_run_args(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut atual = String::new();
    let mut chars = s.chars().peekable();
    let mut aspas: Option<char> = None;
    let mut algum = false;
    while let Some(c) = chars.next() {
        if let Some(q) = aspas {
            if c == '\\' {
                if let Some(n) = chars.next() {
                    atual.push(n);
                    algum = true;
                }
                continue;
            }
            if c == q {
                aspas = None;
                algum = true;
                continue;
            }
            atual.push(c);
            algum = true;
            continue;
        }
        match c {
            '"' | '\'' => {
                aspas = Some(c);
                algum = true;
            }
            '\\' => {
                if let Some(n) = chars.next() {
                    atual.push(n);
                    algum = true;
                }
            }
            c if c.is_whitespace() => {
                if algum {
                    args.push(std::mem::take(&mut atual));
                    algum = false;
                }
            }
            c => {
                atual.push(c);
                algum = true;
            }
        }
    }
    if algum {
        args.push(atual);
    }
    args
}
// ── Dialogs ────────────────────────────────────────────────────────────────

pub(crate) fn perguntar_linha(parent: &impl IsA<gtk::Window>, pergunta: &str) -> Option<String> {
    let dialog = gtk::Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(pergunta)
        .default_width(400)
        .build();
    let v = GtkBox::new(Orientation::Vertical, 10);
    v.set_margin_start(16);
    v.set_margin_end(16);
    v.set_margin_top(16);
    v.set_margin_bottom(16);
    let lbl = Label::new(Some(pergunta));
    lbl.set_wrap(true);
    lbl.set_xalign(0.0);
    let entry = Entry::new();
    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    let cancel = Button::with_label("Cancelar");
    let ok = Button::with_label("OK");
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    v.append(&lbl);
    v.append(&entry);
    v.append(&buttons);
    dialog.set_child(Some(&v));

    let loop_ = glib::MainLoop::new(None, false);
    let out = Rc::new(RefCell::new(None::<String>));
    let accept = Rc::new({
        let loop_q = loop_.clone();
        let out_q = Rc::clone(&out);
        let entry_q = entry.clone();
        let dialog_q = dialog.clone();
        move || {
            *out_q.borrow_mut() = Some(entry_q.text().to_string());
            dialog_q.close();
            loop_q.quit();
        }
    });
    {
        let accept = Rc::clone(&accept);
        ok.connect_clicked(move |_| accept());
    }
    {
        let accept = Rc::clone(&accept);
        entry.connect_activate(move |_| accept());
    }
    {
        let loop_c = loop_.clone();
        let dialog_c = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog_c.close();
            loop_c.quit();
        });
    }
    {
        let loop_c = loop_.clone();
        dialog.connect_close_request(move |_| {
            loop_c.quit();
            glib::Propagation::Proceed
        });
    }
    dialog.present();
    entry.grab_focus();
    loop_.run();
    out.borrow_mut().take()
}
/// Ask Windows to put our top-level window in front. A newly started process
/// is often not allowed to cover the window that already has focus, so the
/// IDE was opening maximized and invisible behind it.
pub(crate) fn schedule_raise() {
    #[cfg(windows)]
    win32_foreground::schedule();
}

/// Stop stealing focus while a folder or server dialog is open.
pub(crate) fn pause_raise() {
    #[cfg(windows)]
    win32_foreground::pause();
}

pub(crate) fn resume_raise() {
    #[cfg(windows)]
    win32_foreground::resume();
}
#[cfg(windows)]
pub(crate) mod win32_foreground {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

    static HWND: AtomicUsize = AtomicUsize::new(0);
    static AREA: AtomicI64 = AtomicI64::new(0);
    static PAUSED: AtomicBool = AtomicBool::new(false);

    pub fn pause() {
        PAUSED.store(true, Ordering::SeqCst);
    }

    pub fn resume() {
        PAUSED.store(false, Ordering::SeqCst);
    }

    const SW_SHOWMAXIMIZED: i32 = 3;
    const KEYEVENTF_KEYUP: u32 = 2;
    const VK_MENU: u8 = 0x12;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    unsafe extern "system" {
        fn EnumWindows(
            cb: Option<unsafe extern "system" fn(*mut c_void, isize) -> i32>,
            lparam: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentThreadId() -> u32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn GetWindowTextW(hwnd: *mut c_void, buf: *mut u16, max: i32) -> i32;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn BringWindowToTop(hwnd: *mut c_void) -> i32;
        fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
        fn AttachThreadInput(from: u32, to: u32, attach: i32) -> i32;
        fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn LoadImageW(
            inst: *mut c_void,
            name: *const u16,
            typ: u32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> *mut c_void;
        fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn SetClassLongPtrW(hwnd: *mut c_void, index: i32, new_long: isize) -> isize;
    }

    const IMAGE_ICON: u32 = 1;
    const LR_SHARED: u32 = 0x8000;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const GCLP_HICON: i32 = -14;
    const GCLP_HICONSM: i32 = -34;

    static ICON_SET: AtomicBool = AtomicBool::new(false);

    /// The file icon is resource 1. Point the window class at it so the
    /// taskbar and the title bar use the same picture as the exe.
    fn apply_icon(hwnd: *mut c_void) {
        if ICON_SET.swap(true, Ordering::SeqCst) {
            return;
        }
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let id = 1u16 as usize as *const u16;
            let big = LoadImageW(module, id, IMAGE_ICON, 32, 32, LR_SHARED);
            let small = LoadImageW(module, id, IMAGE_ICON, 16, 16, LR_SHARED);
            if !big.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG, big as isize);
                SetClassLongPtrW(hwnd, GCLP_HICON, big as isize);
            }
            if !small.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small as isize);
                SetClassLongPtrW(hwnd, GCLP_HICONSM, small as isize);
            }
        }
    }

    enum Step {
        Wait,
        Done,
        Failed,
    }

    pub fn schedule() {
        let ticks = std::cell::Cell::new(0i32);
        let fails = std::cell::Cell::new(0i32);
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            ticks.set(ticks.get() + 1);
            match poke() {
                Step::Done => gtk::glib::ControlFlow::Break,
                Step::Failed => {
                    fails.set(fails.get() + 1);
                    if fails.get() >= 3 {
                        gtk::glib::ControlFlow::Break
                    } else {
                        gtk::glib::ControlFlow::Continue
                    }
                }
                Step::Wait => {
                    if ticks.get() >= 40 {
                        gtk::glib::ControlFlow::Break
                    } else {
                        gtk::glib::ControlFlow::Continue
                    }
                }
            }
        });
    }

    fn poke() -> Step {
        let hwnd = our_main_hwnd();
        if !hwnd.is_null() {
            apply_icon(hwnd);
        }
        if PAUSED.load(Ordering::SeqCst) {
            return Step::Done;
        }
        if hwnd.is_null() {
            return Step::Wait;
        }
        unsafe {
            if GetForegroundWindow() == hwnd {
                return Step::Done;
            }
            let fg = GetForegroundWindow();
            let mut fg_pid = 0u32;
            let fg_thread = GetWindowThreadProcessId(fg, &mut fg_pid);
            let our_thread = GetCurrentThreadId();
            let attached = fg_thread != 0
                && fg_thread != our_thread
                && AttachThreadInput(fg_thread, our_thread, 1) != 0;
            ShowWindow(hwnd, SW_SHOWMAXIMIZED);
            BringWindowToTop(hwnd);
            // A bare Alt press is what lets SetForegroundWindow succeed when
            // this process was not started by the foreground window. Release
            // it before taking focus so the menu bar does not open.
            keybd_event(VK_MENU, 0x38, 0, 0);
            keybd_event(VK_MENU, 0x38, KEYEVENTF_KEYUP, 0);
            SetForegroundWindow(hwnd);
            if attached {
                AttachThreadInput(fg_thread, our_thread, 0);
            }
            if GetForegroundWindow() == hwnd {
                Step::Done
            } else {
                Step::Failed
            }
        }
    }

    fn our_main_hwnd() -> *mut c_void {
        HWND.store(0, Ordering::Relaxed);
        AREA.store(0, Ordering::Relaxed);
        unsafe {
            EnumWindows(Some(enum_our_window), 0);
        }
        HWND.load(Ordering::Relaxed) as *mut c_void
    }

    unsafe extern "system" fn enum_our_window(hwnd: *mut c_void, _lparam: isize) -> i32 {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != GetCurrentProcessId() || IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let mut title = [0u16; 4];
            if GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) <= 0 {
                return 1;
            }
            let mut rect = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd, &mut rect) == 0 {
                return 1;
            }
            let area = (rect.right - rect.left) as i64 * (rect.bottom - rect.top) as i64;
            if area > AREA.load(Ordering::Relaxed) {
                AREA.store(area, Ordering::Relaxed);
                HWND.store(hwnd as usize, Ordering::Relaxed);
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_editor_prefers_checkout_resources_over_the_installed_copy() {
        assert_eq!(
            data_dir(),
            Path::new(env!("CARGO_MANIFEST_DIR")).join("res")
        );
    }

    #[test]
    fn panel_preferences_survive_reopening_and_argument_shortcut_toggles() {
        crate::gtk_test::run(|| {
            let app = gtk::Application::builder()
                .application_id("dev.expressa.aula.tests.panelprefs")
                .flags(gio::ApplicationFlags::NON_UNIQUE)
                .build();
            app.register(None::<&gio::Cancellable>).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("prefs");
            let ui = build_ui_with_prefs(
                &app,
                false,
                Prefs {
                    config_path: Some(path.clone()),
                    ..Prefs::default()
                },
            );
            let window = ui.borrow().window.clone();
            let controllers = window.observe_controllers();
            let shortcut = (0..controllers.n_items())
                .filter_map(|i| {
                    controllers
                        .item(i)?
                        .downcast::<gtk::ShortcutController>()
                        .ok()
                })
                .filter(|c| c.propagation_phase() == gtk::PropagationPhase::Capture)
                .flat_map(|c| {
                    (0..c.n_items())
                        .filter_map(|i| c.item(i)?.downcast::<gtk::Shortcut>().ok())
                        .collect::<Vec<_>>()
                })
                .find(|s| s.trigger().is_some_and(|t| t.to_str() == "<Shift>F8"))
                .expect("Shift+F8 shortcut installed");
            assert!(shortcut.action().unwrap().activate(
                gtk::ShortcutActionFlags::empty(),
                &window,
                None
            ));
            trigger_win_action(&window, "mostrar-painel");
            trigger_win_action(&window, "mostrar-inferior");
            assert!(crate::background::persistence().flush(std::time::Duration::from_secs(5)));
            let mut saved = Prefs::parse(&std::fs::read_to_string(&path).unwrap());
            assert!(!saved.mostrar_argumentos && !saved.mostrar_painel && !saved.mostrar_inferior);
            ui.borrow().closing.set(true);
            window.destroy();

            saved.config_path = Some(path.clone());
            let reopened = build_ui_with_prefs(&app, false, saved);
            let window = reopened.borrow().window.clone();
            for name in ["mostrar-argumentos", "mostrar-painel", "mostrar-inferior"] {
                assert_eq!(window.action_state(name), Some(false.to_variant()));
            }
            assert!(
                !reopened
                    .borrow()
                    .painel_inferior
                    .parent()
                    .unwrap()
                    .get_visible()
            );
            assert!(
                !reopened
                    .borrow()
                    .execucao
                    .args_entry
                    .parent()
                    .unwrap()
                    .get_visible()
            );
            // Explicitly opening a lower tab reveals it and saves that choice.
            mostrar_pagina_inferior(&reopened, PaginaInferior::Saida);
            trigger_win_action(&window, "mostrar-argumentos");
            trigger_win_action(&window, "mostrar-painel");
            assert!(crate::background::persistence().flush(std::time::Duration::from_secs(5)));
            let saved = Prefs::parse(&std::fs::read_to_string(&path).unwrap());
            assert!(saved.mostrar_argumentos && saved.mostrar_painel && saved.mostrar_inferior);
            reopened.borrow().closing.set(true);
            window.destroy();
        });
    }

    fn layout_frame(window: &ApplicationWindow) {
        let done = Rc::new(Cell::new(false));
        let ready = done.clone();
        window.add_tick_callback(move |_, _| {
            ready.set(true);
            glib::ControlFlow::Break
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !done.get() || glib::MainContext::default().pending() {
            assert!(std::time::Instant::now() < deadline, "layout timed out");
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn panels_hide_completely_and_restore_the_previous_layout() {
        crate::gtk_test::run(|| {
            let app = gtk::Application::builder()
                .application_id("dev.expressa.aula.tests.panels")
                .flags(gio::ApplicationFlags::NON_UNIQUE)
                .build();
            app.register(None::<&gio::Cancellable>).unwrap();
            let editor = gtk::TextView::new();
            let bottom = GtkBox::new(Orientation::Vertical, 0);
            bottom.set_size_request(-1, 100);
            let tabs = gtk::Notebook::new();
            tabs.append_page(&Label::new(Some("saída")), Some(&Label::new(Some("Saída"))));
            tabs.append_page(&gtk::Entry::new(), Some(&Label::new(Some("REPL"))));
            bottom.append(&tabs);
            tabs.set_current_page(Some(1));
            let pane = editor_panes(&editor, &bottom);
            pane.set_vexpand(true);
            pane.set_position(220);
            let files = Label::new(Some("arquivos"));
            let debug = Label::new(Some("depurador"));
            let args = GtkBox::new(Orientation::Horizontal, 0);
            args.append(&Entry::new());
            let root = GtkBox::new(Orientation::Vertical, 0);
            root.append(&args);
            root.append(&files);
            root.append(&debug);
            root.append(&pane);
            let window = ApplicationWindow::builder()
                .application(&app)
                .default_width(800)
                .default_height(500)
                .child(&root)
                .build();
            install_panel_actions(
                &window,
                &[
                    ("mostrar-arquivos", files.clone().upcast()),
                    ("mostrar-painel", debug.clone().upcast()),
                    ("mostrar-argumentos", args.clone().upcast()),
                    ("mostrar-inferior", bottom.clone().upcast()),
                ],
                {
                    let editor = editor.clone();
                    move || {
                        editor.grab_focus();
                    }
                },
            );
            window.present();
            layout_frame(&window);
            let editor_height = editor.height();
            let position = pane.position();

            // The lower pane disappears entirely, including its minimum height.
            trigger_win_action(&window, "mostrar-inferior");
            assert_eq!(
                window.action_state("mostrar-inferior"),
                Some(false.to_variant())
            );
            layout_frame(&window);
            assert!(!bottom.is_mapped());
            assert!(editor.height() > editor_height + 50);
            trigger_win_action(&window, "mostrar-inferior");
            layout_frame(&window);
            assert!(bottom.is_mapped());
            assert_eq!(pane.position(), position);
            assert_eq!(tabs.current_page(), Some(1));

            // Starting with a hidden sidebar must preserve that choice.
            trigger_win_action(&window, "mostrar-arquivos");
            trigger_win_action(&window, "alternar-paineis");
            layout_frame(&window);
            assert!(!files.is_visible() && !debug.is_visible());
            assert!(!args.is_visible() && !bottom.is_visible());
            assert_eq!(editor.height(), pane.height());
            assert!(editor.has_focus());
            trigger_win_action(&window, "alternar-paineis");
            layout_frame(&window);
            assert!(!files.is_visible());
            assert!(debug.is_visible() && args.is_visible() && bottom.is_visible());
            assert_eq!(tabs.current_page(), Some(1));
            assert_eq!(
                window.action_state("mostrar-arquivos"),
                Some(false.to_variant())
            );
            assert_eq!(
                window.action_state("mostrar-inferior"),
                Some(true.to_variant())
            );

            // With every panel hidden individually, the command reveals all.
            for name in ["mostrar-painel", "mostrar-argumentos", "mostrar-inferior"] {
                trigger_win_action(&window, name);
            }
            trigger_win_action(&window, "alternar-paineis");
            assert!(files.is_visible() && debug.is_visible());
            assert!(args.is_visible() && bottom.is_visible());
            window.close();
        });
    }

    #[test]
    fn core_two_duo_prefers_cairo() {
        assert!(should_use_cairo_renderer(2, false));
        assert!(should_use_cairo_renderer(1, false));
        assert!(!should_use_cairo_renderer(2, true));
        assert!(!should_use_cairo_renderer(4, false));
    }

    #[test]
    fn argumentos_com_aspas_e_extensao_lep() {
        assert_eq!(
            parse_run_args(r#"um "Maria Silva" 'dois tres' fim"#),
            ["um", "Maria Silva", "dois tres", "fim"]
        );
        assert_eq!(parse_run_args(r#" "a b" "#), ["a b"]);
        assert_eq!(parse_run_args(r#"vazio "" resto"#), ["vazio", "", "resto"]);
        assert_eq!(
            parse_run_args(r#"aspas \"internas\""#),
            ["aspas", "\"internas\""]
        );
        assert_eq!(com_extensao_lep("aula.v2/prog"), "aula.v2/prog.lep");
        assert_eq!(com_extensao_lep("aula.v2/prog.lep"), "aula.v2/prog.lep");
        assert_eq!(com_extensao_lep("notas.txt"), "notas.txt");
    }
}
