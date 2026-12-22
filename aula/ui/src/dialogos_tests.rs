//! Exercise the actual dialogs, including GTK's nested loop for text prompts.
use crate::gtk_test::{activate_shortcut, dispose, spin_until, ui};
use crate::*;

fn dialog_for(parent: &ApplicationWindow) -> gtk::Window {
    gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Window>().ok())
        .find(|w| w.transient_for().as_ref() == Some(parent.upcast_ref()))
        .expect("missing transient dialog")
}

fn child(window: &gtk::Window, id: &str) -> gtk::Widget {
    fn find(widget: &gtk::Widget, id: &str) -> Option<gtk::Widget> {
        if widget.buildable_id().as_deref() == Some(id) {
            return Some(widget.clone());
        }
        let mut child = widget.first_child();
        while let Some(w) = child {
            if let Some(found) = find(&w, id) {
                return Some(found);
            }
            child = w.next_sibling();
        }
        None
    }
    find(window.upcast_ref(), id).unwrap_or_else(|| panic!("missing {id}"))
}

fn focused_entry(dialog: &gtk::Window) -> Entry {
    assert!(dialog.is_modal());
    let entry = child(dialog, "entrada").downcast::<Entry>().unwrap();
    let focus = GtkWindowExt::focus(dialog).unwrap();
    assert!(focus == *entry.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&entry));
    assert!(entry.text().is_empty());
    entry
}

fn respond(dialog: &gtk::Window, entry: &Entry, action: &str) {
    match action {
        "enter" => entry.emit_activate(),
        "close" => dialog.close(),
        id => child(dialog, id)
            .downcast::<Button>()
            .unwrap()
            .emit_clicked(),
    }
}

#[test]
fn ctrl_g_navigates_and_releases_each_dialog_and_closed_tab() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        let doc = open_doc(&ui, None, "a\nb\nc");
        doc.view.grab_focus();
        for (input, action, line) in [
            (" 2 ", "enter", 2),
            ("0", "confirmar", 2),
            ("abc", "enter", 2),
            ("3", "confirmar", 3),
            ("1", "close", 3),
        ] {
            activate_shortcut(
                &win,
                &atalhos::acelerador("<Primary>g"),
                gtk::PropagationPhase::Bubble,
            );
            let dialog = dialog_for(&win);
            let entry = focused_entry(&dialog);
            entry.set_text(input);
            respond(&dialog, &entry, action);
            assert_eq!(doc.cursor().line() + 1, line);
            let weak = dialog.downgrade();
            let weak_entry = entry.downgrade();
            drop(entry);
            drop(dialog);
            spin_until(|| weak.upgrade().is_none() && weak_entry.upgrade().is_none());
            assert_eq!(
                GtkWindowExt::focus(&win).as_ref(),
                Some(doc.view.upcast_ref())
            );
        }
        let weak = Rc::downgrade(&doc);
        remove_tab(&ui, &doc);
        drop(doc);
        let idle = Rc::new(std::cell::Cell::new(false));
        let done = idle.clone();
        glib::idle_add_local_once(move || done.set(true));
        spin_until(|| idle.get() && weak.upgrade().is_none());
        dispose(&ui);
    });
}

#[test]
fn text_prompt_keeps_input_on_accept_only_and_releases_the_window() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        let doc = open_doc(&ui, None, "1");
        doc.view.grab_focus();
        for (action, expected) in [
            ("confirmar", Some("São João.lep")),
            ("cancelar", None),
            ("enter", Some("São João.lep")),
            ("close", None),
        ] {
            let question = format!("Nome ({action}):");
            let title = question.clone();
            let parent = win.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            glib::idle_add_local_once(move || {
                let dialog = dialog_for(&parent);
                // Report assertions back outside the GTK callback and always
                // leave the nested loop, even if a widget check fails.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    assert_eq!(dialog.title().as_deref(), Some(title.as_str()));
                    let label = child(&dialog, "pergunta").downcast::<Label>().unwrap();
                    assert_eq!(label.text().as_str(), title);
                    let entry = focused_entry(&dialog);
                    entry.set_text("São João.lep");
                    respond(&dialog, &entry, action);
                    assert!(!dialog.get_visible());
                    dialog.downgrade()
                }));
                if result.is_err() {
                    dialog.close();
                }
                tx.send(result).unwrap();
            });
            let response = perguntar_linha(&win, &question);
            let weak = rx
                .try_recv()
                .unwrap()
                .unwrap_or_else(|err| std::panic::resume_unwind(err));
            assert_eq!(response.as_deref(), expected);
            spin_until(|| weak.upgrade().is_none());
            assert_eq!(
                GtkWindowExt::focus(&win).as_ref(),
                Some(doc.view.upcast_ref())
            );
        }
        dispose(&ui);
    });
}

fn control<T: IsA<gtk::Widget>>(dialog: &gtk::Window, id: &str) -> T {
    child(dialog, id)
        .downcast()
        .unwrap_or_else(|_| panic!("wrong type for {id}"))
}

fn selected_font(family: &gtk::DropDown) -> String {
    family
        .selected_item()
        .and_downcast::<gtk::StringObject>()
        .unwrap()
        .string()
        .to_string()
}

#[test]
fn preferencias_open_without_writing_and_restore_saved_font_after_restart() {
    gtk_test::run(|| {
        let app = Application::builder()
            .application_id("dev.expressa.aula.tests.preferences")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs");
        let flush = || assert!(background::persistence().flush(std::time::Duration::from_secs(5)));
        let initial = Prefs {
            config_path: Some(path.clone()),
            dark: true,
            font_size: 17,
            font_family: "Unavailable Aula Test Font".into(),
            ..Prefs::default()
        };
        let ui = build_ui_with_prefs(&app, false, initial.clone());
        let win = ui.borrow().window.clone();
        win.present();
        let changes = Rc::new(std::cell::Cell::new(0));
        let count = changes.clone();
        win.lookup_action("tema")
            .unwrap()
            .connect_state_notify(move |_| count.set(count.get() + 1));
        trigger_win_action(&win, "preferencias");
        let dialog = dialog_for(&win);
        let family = control::<gtk::DropDown>(&dialog, "fonte");
        let size = control::<gtk::SpinButton>(&dialog, "tamanho");
        let dark = control::<gtk::Switch>(&dialog, "tema_escuro");
        assert!(dialog.is_modal() && dark.is_active());
        assert_eq!(size.value_as_int(), 17);
        assert_eq!(selected_font(&family), "Fonte indisponível");
        assert_eq!(ui.borrow().prefs, initial);
        flush();
        assert!(!path.exists(), "opening preferences wrote a file");
        assert_eq!(changes.get(), 0);
        for id in ["tema_escuro", "fonte", "tamanho"] {
            assert_eq!(child(&dialog, id).list_mnemonic_labels().len(), 1, "{id}");
        }

        family.set_selected(1);
        let chosen = selected_font(&family);
        assert_ne!(chosen, "Fonte indisponível");
        size.set_value(22.);
        dark.set_active(false);
        let weak = dialog.downgrade();
        control::<Button>(&dialog, "fechar").emit_clicked();
        drop((dialog, family, size, dark));
        spin_until(|| weak.upgrade().is_none());
        flush();
        let saved = Prefs::parse(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(saved.font_family, chosen);
        assert_eq!(saved.font_size, 22);
        assert!(!saved.dark);
        dispose(&ui);

        let reopened = build_ui_with_prefs(&app, false, saved);
        let win = reopened.borrow().window.clone();
        win.present();
        preferencias::mostrar(&reopened);
        let dialog = dialog_for(&win);
        let family = control::<gtk::DropDown>(&dialog, "fonte");
        let size = control::<gtk::SpinButton>(&dialog, "tamanho");
        assert_eq!(selected_font(&family), chosen);
        assert_eq!(size.value_as_int(), 22);
        assert!(!control::<gtk::Switch>(&dialog, "tema_escuro").is_active());
        control::<Button>(&dialog, "restaurar").emit_clicked();
        assert_eq!(family.selected(), 0);
        assert_eq!(size.value_as_int(), prefs::DEFAULT_FONT as i32);
        assert!(reopened.borrow().prefs.font_family.is_empty());
        assert_eq!(reopened.borrow().prefs.font_size, prefs::DEFAULT_FONT);
        dialog.close();
        dispose(&reopened);
    });
}

#[test]
fn preferencias_follow_the_menu_editor_and_console() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        let doc = open_doc(&ui, None, "1");
        let console = ui.borrow().execucao.console.view.clone();
        let stderr = console.buffer().tag_table().lookup("stderr").unwrap();
        preferencias::mostrar(&ui);
        let dialog = dialog_for(&win);
        let dark = control::<gtk::Switch>(&dialog, "tema_escuro");
        let scroll = control::<gtk::ScrolledWindow>(&dialog, "previa");
        let preview = scroll.child().and_downcast::<sourceview5::View>().unwrap();
        let buffer = preview.buffer().downcast::<sourceview5::Buffer>().unwrap();
        assert!(!preview.is_editable());
        let light = stderr.foreground_rgba().unwrap();
        let theme = win.lookup_action("tema").unwrap();
        theme.activate(Some(&"escuro".to_variant()));
        assert!(dark.is_active() && ui.borrow().prefs.dark);
        assert_eq!(buffer.style_scheme(), theme_scheme(&ui).1);
        assert_eq!(doc.buffer.style_scheme(), buffer.style_scheme());
        assert_ne!(stderr.foreground_rgba().unwrap(), light);
        dark.set_active(false);
        assert_eq!(theme.state(), Some("claro".to_variant()));
        assert_eq!(doc.buffer.style_scheme(), buffer.style_scheme());
        assert_eq!(buffer.style_scheme(), theme_scheme(&ui).1);
        assert_eq!(stderr.foreground_rgba().unwrap(), light);

        let size = control::<gtk::SpinButton>(&dialog, "tamanho");
        let font = |w: &gtk::Widget| w.pango_context().font_description().unwrap();
        let original = font(preview.upcast_ref()).size();
        let family = control::<gtk::DropDown>(&dialog, "fonte");
        family.set_selected(1);
        size.set_value(24.);
        spin_until(|| font(preview.upcast_ref()).size() > original);
        let applied = font(preview.upcast_ref());
        for view in [doc.view.upcast_ref::<gtk::Widget>(), console.upcast_ref()] {
            assert_eq!(font(view).size(), applied.size());
            assert_eq!(font(view).family(), applied.family());
        }
        dialog.close();
        dispose(&ui);
    });
}
