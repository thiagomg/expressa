//! Contract of the installed menu, independent of how GTK constructs it.
use super::{fill_projects, populate};
use crate::gtk_test::{activate_shortcut, dispose, spin_until, ui};
use crate::*;

fn attr(model: &gio::MenuModel, i: i32, name: &str) -> Option<String> {
    model.item_attribute_value(i, name, None).map(|v| {
        v.get::<String>()
            .unwrap_or_else(|| panic!("{name} must be a string: {v:?}"))
    })
}

// Keep section boundaries and nesting visible in the expected menu. Resolve
// every action against the live window, including parameterized menu items.
fn describe(model: &gio::MenuModel, win: &ApplicationWindow, indent: &str, out: &mut String) {
    use std::fmt::Write;
    for i in 0..model.n_items() {
        let label = attr(model, i, "label").unwrap_or_default();
        write!(out, "{indent}{label}").unwrap();
        if let Some(section) = model.item_link(i, "section") {
            writeln!(out, "---").unwrap();
            describe(&section, win, &format!("{indent}  "), out);
        } else if let Some(submenu) = model.item_link(i, "submenu") {
            if let Some(name) = attr(model, i, "submenu-action") {
                let action = win
                    .lookup_action(name.strip_prefix("win.").unwrap())
                    .unwrap();
                assert_eq!(
                    action.state_type().as_deref(),
                    Some(glib::VariantTy::BOOLEAN)
                );
                assert!(action.parameter_type().is_none());
                write!(out, " [{name}]").unwrap();
            }
            out.push('\n');
            describe(&submenu, win, &format!("{indent}  "), out);
        } else {
            let name = attr(model, i, "action").expect("menu item without action");
            let action = win
                .lookup_action(name.strip_prefix("win.").unwrap())
                .unwrap_or_else(|| panic!("missing {name} for {label}"));
            let target = model.item_attribute_value(i, "target", None);
            assert_eq!(
                action.parameter_type().as_deref(),
                target.as_ref().map(|v| v.type_()),
                "{name}"
            );
            write!(out, " {name}").unwrap();
            if let Some(value) = target {
                write!(out, "({})", value.get::<String>().unwrap()).unwrap();
            }
            if let Some(key) = attr(model, i, "accel") {
                write!(out, " {key}").unwrap();
            }
            out.push('\n');
        }
    }
}

fn assert_menu(app: &Application, win: &ApplicationWindow, expected: &str) {
    assert!(win.is::<adw::ApplicationWindow>());
    assert!(!win.shows_menubar());
    let bar: gtk::PopoverMenuBar = gtk_test::control(win.upcast_ref(), "barra_menu");
    let model = if atalhos::MACOS {
        assert!(!bar.is_visible());
        app.menubar().unwrap()
    } else {
        assert!(bar.is_visible());
        bar.menu_model().unwrap()
    };
    let mut text = String::new();
    describe(&model, win, "", &mut text);
    let mut lines = text.lines();
    for (i, line) in expected.lines().enumerate() {
        assert_eq!(lines.next(), Some(line), "menu line {}", i + 1);
    }
    assert_eq!(lines.next(), None, "unexpected trailing menu item");
}

const LOCAL: &str = "_Arquivo
  _Novo win.novo <Primary>n
  _Salvar win.salvar <Primary>s
  _Fechar aba win.fechar-aba <Primary>w
  Local
    Abrir projeto… win.pasta
    Projetos recentes win.recentes
  Remoto
    Conectar ao servidor… win.servidor
    Servidores anteriores win.servidores-anteriores
  ---
    Sa_ir win.encerrar <Primary>q
_Executar
  _Executar win.executar F5
  _Depurar win.depurar F6
  _Parar win.parar
_Depurar
  _Continuar win.continuar F5
  _Próximo win.proximo F10
  E_ntrar win.entrar F11
  Sair da _função win.sair <Shift>F11
  Pon_to de parada win.ponto F9
_Ver
  _Arquivos win.mostrar-arquivos F7
  Painel _depurar win.mostrar-painel F8
  Painel _inferior win.mostrar-inferior <Primary>j
  Ar_gumentos win.mostrar-argumentos <Shift>F8
  Esconder/restaurar painéis win.alternar-paineis <Primary><Shift>F12
  _Buscar win.buscar <Primary>f
  Buscar no pro_jeto win.buscar-projeto <Primary><Shift>f
  _REPL win.repl
  Ver código executado win.ver-fonte-executada
  Abrir arquivo do _projeto… win.abrir-rapido <Primary>p
  _Funções do arquivo… win.funcoes <Primary><Shift>o
  _Ir para linha win.ir-linha <Primary>g
  ---
    Letra _maior win.letra-maior <Primary>equal
    Letra m_enor win.letra-menor <Primary>minus
    _Tamanho normal win.letra-normal <Primary>0
    ---
      _Claro win.tema(claro)
      E_scuro win.tema(escuro)
  _Preferências… win.preferencias <Primary>comma
A_juda
  _Tutoriais win.tutoriais
  _Funções nativas win.ajuda F1
  _Atalhos do teclado win.atalhos <Primary>question
";

#[test]
fn installed_menu_tracks_local_and_remote_projects() {
    gtk_test::run(|| {
        let (ui, _dir, app) = ui();
        let (win, remote, projects) = {
            let u = ui.borrow();
            (
                u.window.clone(),
                u.remote_menu.clone(),
                u.projects_menu.clone(),
            )
        };
        win.present();
        let local = LOCAL.replace(
            "<Primary>",
            if atalhos::MACOS {
                "<Meta>"
            } else {
                "<Control>"
            },
        );
        assert_menu(&app, &win, &local);
        // Feed the same connection and refresh results as the server without RPC.
        populate(&remote, &projects, Some(("http://server", "ana")));
        fill_projects(&projects, vec!["a".into(), "São João".into()], "São João");
        let connected = local.replace(
            "  Remoto\n",
            "  Remoto
    Projetos do servidor conectado — http://server — ana [win.projetos-abertos]
      a win.abrir-projeto-remoto(a)
      ✓ São João win.abrir-projeto-remoto(São João)
    Novo projeto… win.novo-projeto-remoto
    Sincronização… win.sincronizacao
",
        );
        assert_menu(&app, &win, &connected);
        projetos_menu::rebuild(&ui);
        assert_menu(&app, &win, &local);
        dispose(&ui);
    });
}

#[test]
fn installed_actions_follow_theme_panels_and_debugger() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        for name in [
            "parar",
            "continuar",
            "proximo",
            "entrar",
            "sair",
            "ver-fonte-executada",
        ] {
            assert!(!win.lookup_action(name).unwrap().is_enabled(), "{name}");
        }
        let theme = win.lookup_action("tema").unwrap();
        assert_eq!(theme.state(), Some("claro".to_variant()));
        for (target, dark) in [("escuro", true), ("claro", false)] {
            theme.activate(Some(&target.to_variant()));
            assert_eq!(theme.state(), Some(target.to_variant()));
            assert_eq!(ui.borrow().prefs.dark, dark);
        }
        let panels: [(_, gtk::Widget); 4] = {
            let u = ui.borrow();
            [
                ("mostrar-arquivos", u.tree.clone().upcast()),
                ("mostrar-painel", gtk_test::child(win.upcast_ref(), "watch_entry")),
                ("mostrar-inferior", u.painel_inferior.clone().upcast()),
                ("mostrar-argumentos", u.execucao.args_entry.clone().upcast()),
            ]
        };
        for (name, widget) in panels {
            let action = win.lookup_action(name).unwrap();
            assert_eq!(action.state(), Some(true.to_variant()), "{name}");
            assert!(widget.is_visible(), "{name}");
            for visible in [false, true] {
                action.activate(None);
                assert_eq!(action.state(), Some(visible.to_variant()), "{name}");
                assert_eq!(widget.is_visible(), visible, "{name}");
            }
        }
        dispose(&ui);
    });
}

#[test]
fn installed_shortcuts_save_run_debug_step_and_resume() {
    gtk_test::run_isolated(|| {
        use gtk::PropagationPhase::{Bubble, Capture};
        let (ui, dir, _app) = ui();
        let win = ui.borrow().window.clone();
        let path = dir.path().join("main.lep");
        std::fs::write(&path, "1").unwrap();
        let doc = open_doc(&ui, Some("main.lep".into()), "1");
        *doc.revision.borrow_mut() = Some(expressa_aula_storage::revision(b"1"));
        let source = "escreva(123)\nescreva(456)\nescreva(789)\n";
        doc.buffer.set_text(source);
        assert_eq!(ui.borrow().window_title.title(), "● main.lep");
        assert!(doc.is_dirty());
        activate_shortcut(
            &win,
            if atalhos::MACOS {
                "<Meta>s"
            } else {
                "<Control>s"
            },
            Bubble,
        );
        spin_until(|| !doc.is_dirty());
        assert_eq!(ui.borrow().window_title.title(), "main.lep");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);

        let idle = || ui.borrow().execucao.execution.availability().is_ok();
        let paused_at = |line| {
            ui.borrow()
                .execucao
                .run
                .as_ref()
                .and_then(|run| run.paused.as_ref())
                .is_some_and(|(_, at, error)| *at == line && !error)
        };
        let output = || {
            let buf = ui.borrow().execucao.console.view.buffer();
            buf.text(&buf.start_iter(), &buf.end_iter(), false)
        };
        assert!(doc.toggle_breakpoint(1));
        activate_shortcut(&win, "F5", Capture);
        assert!(!idle());
        spin_until(idle);
        assert!(output().contains("789"), "{}", output());

        activate_shortcut(&win, "F6", Capture);
        spin_until(|| paused_at(1));
        assert!(win.lookup_action("proximo").unwrap().is_enabled());
        activate_shortcut(&win, "F10", Capture);
        spin_until(|| paused_at(2));
        assert!(win.lookup_action("continuar").unwrap().is_enabled());
        activate_shortcut(&win, "F5", Capture);
        spin_until(idle);
        assert!(output().contains("789"), "{}", output());
        assert!(!win.lookup_action("parar").unwrap().is_enabled());
        dispose(&ui);
    });
}
