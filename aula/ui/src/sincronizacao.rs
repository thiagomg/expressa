//! A single place to review remote files and locally preserved editor text.
//! Local projects keep automatic recovery without a synchronization interface.
use crate::pendencias;
use crate::{UiRc, all_docs, em_segundo_plano, set_status};
use gtk::prelude::*;
use std::rc::Rc;

pub fn close(ui: &UiRc) {
    let window = ui.borrow_mut().sync_window.take();
    if let Some(window) = window {
        window.close();
    }
}

pub fn parent(ui: &UiRc) -> gtk::Window {
    let u = ui.borrow();
    u.sync_window
        .clone()
        .unwrap_or_else(|| u.window.clone().upcast())
}

pub fn notify(ui: &UiRc) {
    let remote = ui.borrow().files.is_remote();
    if !remote {
        crate::pendencias_ui::notify_local_failure(ui);
        return;
    }
    let (identity, context) = {
        let u = ui.borrow();
        let Ok(identity) = u.files.known_identity(&u.project) else {
            return;
        };
        (identity, crate::sessao::synchronization_context(ui))
    };
    let expected = identity.clone();
    em_segundo_plano(
        ui,
        move || {
            let files = pendencias::scan_project(&pendencias::root(), &identity);
            let edits = context
                .map(|(store, owned)| {
                    let scan = store.scan();
                    scan.copies
                        .iter()
                        .any(|c| !c.backup.paths.iter().any(|p| owned.contains(p)))
                        || !scan.errors.is_empty()
                })
                .unwrap_or(false);
            !files.runs.is_empty() || !files.errors.is_empty() || edits
        },
        move |ui, pending| {
            let u = ui.borrow();
            if u.files.known_identity(&u.project).ok().as_ref() != Some(&expected) {
                return;
            }
            if pending {
                let message = "Há arquivos ou edições para revisar em Arquivo → Sincronização…";
                u.execucao.console.stderr(&format!("{message}\n"));
                drop(u);
                set_status(ui, message);
            }
        },
    );
}

pub fn show(ui: &UiRc) {
    if !ui.borrow().files.is_remote() {
        return;
    }
    if let Some(window) = ui.borrow().sync_window.as_ref() {
        window.present();
        return;
    }
    let builder = crate::recursos::interface("sincronizacao.ui");
    let window: gtk::Window = builder.object("janela").expect("janela: GtkWindow");
    let source: gtk::Label = builder.object("origem").expect("origem: GtkLabel");
    let files: gtk::Label = builder.object("arquivos").expect("arquivos: GtkLabel");
    let edits: gtk::Label = builder.object("edicoes").expect("edicoes: GtkLabel");
    let status: gtk::Label = builder.object("status").expect("status: GtkLabel");
    let review_files: gtk::Button = builder
        .object("revisar_arquivos")
        .expect("revisar_arquivos: GtkButton");
    let review_edits: gtk::Button = builder
        .object("revisar_edicoes")
        .expect("revisar_edicoes: GtkButton");
    let refresh: gtk::Button = builder.object("atualizar").expect("atualizar: GtkButton");
    let dismiss: gtk::Button = builder.object("fechar").expect("fechar: GtkButton");
    window.set_transient_for(Some(&ui.borrow().window));
    let origin = {
        let u = ui.borrow();
        u.files
            .known_identity(&u.project)
            .map(|i| i.label())
            .unwrap_or_default()
    };
    source.set_text(&format!("Projeto no servidor\n{origin}"));
    let weak = Rc::downgrade(ui);
    review_files.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            crate::pendencias_ui::show(&ui);
        }
    });
    let weak = Rc::downgrade(ui);
    review_edits.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            crate::sessao::review_sync_edits(&ui);
        }
    });
    let weak = window.downgrade();
    dismiss.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    let weak = Rc::downgrade(ui);
    window.connect_close_request(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.borrow_mut().sync_window = None;
        }
        gtk::glib::Propagation::Proceed
    });
    let weak = Rc::downgrade(ui);
    let view = (files, edits, status);
    let labels = view.clone();
    refresh.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            refresh_summary(&ui, labels.clone());
        }
    });
    ui.borrow_mut().sync_window = Some(window.clone());
    window.present();
    refresh_summary(ui, view);
}

fn refresh_summary(ui: &UiRc, labels: (gtk::Label, gtk::Label, gtk::Label)) {
    let (identity, context) = {
        let u = ui.borrow();
        if !u.files.is_remote() {
            return;
        }
        let Ok(identity) = u.files.known_identity(&u.project) else {
            return;
        };
        (identity, crate::sessao::synchronization_context(ui))
    };
    let expected = identity.clone();
    let dirty = all_docs(ui).iter().filter(|d| d.is_dirty()).count();
    labels
        .2
        .set_text("Verificando as cópias guardadas neste computador…");
    em_segundo_plano(
        ui,
        move || {
            let files = pendencias::scan_project(&pendencias::root(), &identity);
            let file_count: usize = files.runs.iter().map(|r| r.files.len()).sum();
            let (edits, errors) = context
                .map(|(store, owned)| {
                    let scan = store.scan();
                    (
                        scan.copies
                            .iter()
                            .filter(|c| !c.backup.paths.iter().any(|p| owned.contains(p)))
                            .count(),
                        scan.errors.len(),
                    )
                })
                .unwrap_or_default();
            (file_count, edits, files.errors.len() + errors)
        },
        move |ui, (files, edits, errors)| {
            let u = ui.borrow();
            if !u.files.is_remote()
                || u.files.known_identity(&u.project).ok().as_ref() != Some(&expected)
            {
                return;
            }
            labels.0.set_text(if files == 0 {
                "Nenhum arquivo aguardando envio."
            } else {
                ""
            });
            if files > 0 {
                labels
                    .0
                    .set_text(&format!("{files} arquivo(s) aguardando envio."));
            }
            labels.1.set_text(&format!("{dirty} aba(s) com edições abertas; {edits} cópia(s) de sessões anteriores para revisar."));
            labels.2.set_text(if errors == 0 { "Revisar não substitui arquivos mais recentes no servidor." } else { "Algumas cópias não puderam ser lidas. Elas foram preservadas; use Revisar para conferir ou exportar." });
        },
    );
}
