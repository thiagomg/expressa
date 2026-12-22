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
