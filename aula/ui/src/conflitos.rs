//! Conflict UI. Storage/controller operations remain conditional even when the
//! student explicitly chooses overwrite, since the destination can change again.

use crate::docs::Doc;
use crate::store::{Expected, TextSnapshot};
use crate::{UiRc, all_docs, async_result, perguntar_linha, set_status};
use gtk::{gio, glib, prelude::*};
use std::rc::Rc;

mod resposta {
    // Button positions in conflito.ui.
    pub const COMPARAR: i32 = 1;
    pub const RECARREGAR: i32 = 2;
    pub const SALVAR_COMO: i32 = 3;
    pub const SUBSTITUIR: i32 = 4;
}

pub fn mostrar(ui: &UiRc, doc: &Rc<Doc>) {
    let name = doc.name();
    if !documento_atual(ui, doc, &name) {
        return;
    }
    let (files, project) = {
        let u = ui.borrow();
        (u.files.clone(), u.project.clone())
    };
    let path = name.clone();
    let weak = Rc::downgrade(doc);
    async_result(
        ui,
        &format!("Comparando {name}"),
        true,
        move || files.current_text(&project, &path),
        move |ui, result| {
            let Some(doc) = weak.upgrade() else {
                return;
            };
            if !documento_atual(ui, &doc, &name) {
                return;
            }
            match result {
                Ok(snapshot) => mostrar_com_snapshot(ui, &doc, snapshot),
                Err(e) => set_status(ui, &format!("não foi possível comparar {name}: {e}")),
            }
        },
    );
}

fn mostrar_com_snapshot(ui: &UiRc, doc: &Rc<Doc>, snapshot: Option<TextSnapshot>) {
    let name = doc.name();
    if !documento_atual(ui, doc, &name) {
        return;
    }
    let detail = if snapshot.is_some() {
        "O arquivo salvo mudou desde que esta aba foi aberta. Suas alterações continuam na aba. Substituir grava o texto da aba sobre a versão deste aviso; uma nova mudança será detectada."
    } else {
        "O arquivo foi removido. Suas alterações continuam na aba. Substituir recria o arquivo somente se o nome ainda estiver livre."
    };
    let builder = crate::recursos::interface("conflito.ui");
    let dialog: gtk::AlertDialog = builder.object("opcoes").expect("opcoes: GtkAlertDialog");
    dialog.set_message(&format!("Conflito ao salvar {name}"));
    dialog.set_detail(detail);
    let window = ui.borrow().window.clone();
    let ui = Rc::clone(ui);
    let doc = Rc::clone(doc);
    dialog.choose(Some(&window), None::<&gio::Cancellable>, move |result| {
        // A delayed response must not act on a closed, renamed or old-project tab.
        if !documento_atual(&ui, &doc, &name) {
            return;
        }
        match result {
            Ok(resposta::COMPARAR) => comparar(&ui, &doc, snapshot),
            Ok(resposta::RECARREGAR) => crate::reload_doc(&ui, &doc),
            Ok(resposta::SALVAR_COMO) => {
                let window = ui.borrow().window.clone();
                let Some(new_name) =
                    perguntar_linha(&window, &format!("Salvar cópia de `{name}` como:"))
                else {
                    return;
                };
                if !documento_atual(&ui, &doc, &name) {
                    return;
                }
                crate::save_request(&ui, &doc, Some(&new_name), true, None, |_| {});
            }
            Ok(resposta::SUBSTITUIR) => {
                let expected = snapshot.map_or(Expected::Missing, |s| {
                    s.revision
                        .map(Expected::Revision)
                        .unwrap_or(Expected::Unversioned)
                });
                crate::save_request(&ui, &doc, None, false, Some(&expected), |_| {});
            }
            _ => {}
        }
    });
}

fn documento_atual(ui: &UiRc, doc: &Rc<Doc>, name: &str) -> bool {
    doc.name() == name && all_docs(ui).iter().any(|d| Rc::ptr_eq(d, doc))
}

fn comparar(ui: &UiRc, doc: &Rc<Doc>, snapshot: Option<TextSnapshot>) {
    let compared_name = doc.name();
    let parent = ui.borrow().window.clone();
    let builder = crate::recursos::interface("comparar-conflito.ui");
    let window: gtk::Window = builder.object("comparacao").expect("comparacao: GtkWindow");
    let aba: gtk::TextView = builder.object("aba").expect("aba: GtkTextView");
    let salvo: gtk::TextView = builder.object("salvo").expect("salvo: GtkTextView");
    let back: gtk::Button = builder.object("voltar").expect("voltar: GtkButton");
    window.set_transient_for(Some(&parent));
    window.set_title(Some(&format!("Comparar — {compared_name}")));
    aba.buffer().set_text(&doc.text());
    salvo.buffer().set_text(
        snapshot
            .as_ref()
            .map_or("O arquivo foi removido.", |s| s.text.as_str()),
    );
    let (ui, doc) = (Rc::clone(ui), Rc::clone(doc));
    back.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| {
            window.close();
            // Keep the revision actually displayed. Re-reading here would silently
            // approve an external change made while the comparison was open.
            if documento_atual(&ui, &doc, &compared_name) {
                mostrar_com_snapshot(&ui, &doc, snapshot.clone());
            }
        }
    ));
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gtk_test::{control, dialog_for, dispose, spin_until};

    #[test]
    fn comparar_mostra_as_duas_versoes_e_voltar_preserva_a_aba() {
        crate::gtk_test::run(|| {
            let (ui, _dir, _app) = crate::gtk_test::ui();
            let parent = ui.borrow().window.clone();
            parent.present();
            let doc = crate::open_doc(&ui, Some("a.lep".into()), "base");
            doc.buffer.set_text("edição local");
            let builder = crate::recursos::interface("conflito.ui");
            let alert: gtk::AlertDialog = builder.object("opcoes").unwrap();
            assert_eq!(
                alert
                    .buttons()
                    .iter()
                    .map(|b| b.as_str())
                    .collect::<Vec<_>>(),
                [
                    "Cancelar",
                    "Comparar",
                    "Recarregar",
                    "Salvar como…",
                    "Substituir"
                ]
            );
            assert_eq!(alert.cancel_button(), 0);
            assert_eq!(alert.default_button(), resposta::COMPARAR);
            for disk in [Some("versão no disco"), None] {
                let snapshot = disk.map(|s| TextSnapshot {
                    text: s.into(),
                    revision: None,
                });
                mostrar_com_snapshot(&ui, &doc, snapshot);
                let options = dialog_for(&parent).downcast::<gtk::Dialog>().unwrap();
                options.response(gtk::ResponseType::Other(resposta::COMPARAR as u16));
                drop(options);
                spin_until(|| {
                    gtk::Window::list_toplevels()
                        .into_iter()
                        .filter_map(|w| w.downcast::<gtk::Window>().ok())
                        .any(|w| w.title().as_deref() == Some("Comparar — a.lep"))
                });
                let comparison = dialog_for(&parent);
                for (id, expected) in [
                    ("aba", "edição local"),
                    ("salvo", disk.unwrap_or("O arquivo foi removido.")),
                ] {
                    let view = control::<gtk::TextView>(&comparison, id);
                    assert!(!view.is_editable());
                    let b = view.buffer();
                    assert_eq!(b.text(&b.start_iter(), &b.end_iter(), false), expected);
                }
                let weak = comparison.downgrade();
                control::<gtk::Button>(&comparison, "voltar").emit_clicked();
                drop(comparison);
                spin_until(|| weak.upgrade().is_none());
                let options = dialog_for(&parent).downcast::<gtk::Dialog>().unwrap();
                options.response(gtk::ResponseType::Other(0));
                drop(options);
                spin_until(|| {
                    !gtk::Window::list_toplevels()
                        .into_iter()
                        .filter_map(|w| w.downcast::<gtk::Window>().ok())
                        .any(|w| w.transient_for().as_ref() == Some(parent.upcast_ref()))
                });
                assert_eq!(doc.text(), "edição local");
            }
            dispose(&ui);
        });
    }
}
