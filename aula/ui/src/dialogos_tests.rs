//! Exercise the actual dialogs, including GTK's nested loop for text prompts.
use crate::gtk_test::{activate_shortcut, child, control, dialog_for, dispose, spin_until, ui};
use crate::*;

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

#[test]
fn servidor_remoto_devolve_os_campos_apenas_ao_confirmar() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        for action in ["conectar", "enter", "cancelar", "close"] {
            let parent = win.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            glib::idle_add_local_once(move || {
                let dialog = dialog_for(&parent);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let endereco = control::<Entry>(&dialog, "endereco");
                    let aluno = control::<Entry>(&dialog, "aluno");
                    assert!(dialog.is_modal());
                    assert_eq!(endereco.text(), "http://localhost:50051");
                    assert_eq!(aluno.text(), "ana");
                    let focus = GtkWindowExt::focus(&dialog).unwrap();
                    assert!(
                        focus == *endereco.upcast_ref::<gtk::Widget>()
                            || focus.is_ancestor(&endereco)
                    );
                    endereco.set_text("http://servidor:50051");
                    aluno.set_text("bia");
                    respond(&dialog, &aluno, action);
                    dialog.downgrade()
                }));
                if result.is_err() {
                    dialog.close();
                }
                tx.send(result).unwrap();
            });
            let answer = perguntar_servidor(&win, "http://localhost:50051", "ana");
            let weak = rx
                .try_recv()
                .unwrap()
                .unwrap_or_else(|err| std::panic::resume_unwind(err));
            assert_eq!(
                answer,
                matches!(action, "conectar" | "enter")
                    .then(|| ("http://servidor:50051".into(), "bia".into()))
            );
            spin_until(|| weak.upgrade().is_none());
        }
        dispose(&ui);
    });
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
        // A profile from before the panel preferences were introduced.
        let mut initial =
            Prefs::parse("tema=escuro\nfonte=17\nfamilia_fonte=Unavailable Aula Test Font\n");
        initial.config_path = Some(path.clone());
        let ui = build_ui_with_prefs(&app, false, initial.clone());
        let win = ui.borrow().window.clone();
        win.present();
        trigger_win_action(&win, "preferencias");
        let dialog = dialog_for(&win);
        let family = control::<gtk::DropDown>(&dialog, "fonte");
        let size = control::<gtk::SpinButton>(&dialog, "tamanho");
        let dark = control::<gtk::Switch>(&dialog, "tema_escuro");
        assert!(dialog.is_modal() && dark.is_active());
        assert!(adw::StyleManager::default().is_dark());
        assert_eq!(size.value_as_int(), 17);
        assert_eq!(selected_font(&family), "Fonte indisponível");
        assert_eq!(ui.borrow().prefs, initial);
        flush();
        assert!(!path.exists(), "opening preferences wrote a file");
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
        assert!(!adw::StyleManager::default().is_dark());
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
fn closing_preferences_from_the_menu_returns_focus_to_the_document() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        let doc = open_doc(&ui, None, "1");
        // A keyboard menu activation leaves the editor without focus.
        GtkWindowExt::set_focus(&win, None::<&gtk::Widget>);
        trigger_win_action(&win, "preferencias");
        dialog_for(&win).close();
        assert_eq!(
            GtkWindowExt::focus(&win).as_ref(),
            Some(doc.view.upcast_ref())
        );
        dispose(&ui);
    });
}

#[test]
fn preferencias_update_preview_editor_and_console() {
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
        let manager = adw::StyleManager::default();
        let contrast = manager.is_high_contrast();
        let current = doc.buffer.tag_table().lookup("debug-current").unwrap();
        let current_light = current.background_rgba().unwrap();
        ui.borrow().execucao.console.stderr("Erro de exemplo");
        let light = stderr.foreground_rgba().unwrap();
        dark.set_active(true);
        assert!(dark.is_active() && ui.borrow().prefs.dark);
        assert_eq!(manager.color_scheme(), adw::ColorScheme::ForceDark);
        assert!(manager.is_dark());
        assert_eq!(manager.is_high_contrast(), contrast);
        assert_ne!(current.background_rgba().unwrap(), current_light);
        assert_eq!(buffer.style_scheme(), theme_scheme(&ui).1);
        assert_eq!(doc.buffer.style_scheme(), buffer.style_scheme());
        assert_ne!(stderr.foreground_rgba().unwrap(), light);
        dark.set_active(false);
        assert!(!ui.borrow().prefs.dark);
        assert_eq!(manager.color_scheme(), adw::ColorScheme::ForceLight);
        assert!(!manager.is_dark());
        assert_eq!(manager.is_high_contrast(), contrast);
        assert_eq!(current.background_rgba().unwrap(), current_light);
        let output = console.buffer();
        assert_eq!(
            output.text(&output.start_iter(), &output.end_iter(), false),
            "Erro de exemplo"
        );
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

#[test]
fn closed_editors_release_views_and_buffers() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        let first = open_doc(&ui, None, "1");
        let mut closed = Vec::new();
        for i in 0..100 {
            let doc = open_doc(&ui, None, "escreva(1)\n");
            spin_until(|| doc.view.width() > 0);
            if i % 2 == 0 {
                switch_to(&ui, &first);
            }
            closed.push((doc.view.downgrade(), doc.buffer.downgrade()));
            remove_tab(&ui, &doc);
        }
        spin_until(|| {
            closed
                .iter()
                .all(|(v, b)| v.upgrade().is_none() && b.upgrade().is_none())
        });
        dispose(&ui);
    });
}

#[test]
fn selecionar_projeto_cria_abre_e_cancela() {
    crate::gtk_test::run(|| {
        let (ui, dir, _app) = crate::gtk_test::ui();
        let parent = ui.borrow().window.clone();
        parent.present();

        with_server(dir.path(), |rpc| {
            {
                let chosen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let show = |projetos, atual: &str| {
                    let chosen = chosen.clone();
                    crate::escolher_projeto(
                        &ui,
                        &parent,
                        rpc.clone(),
                        "ana",
                        projetos,
                        atual,
                        false,
                        move |nome| chosen.borrow_mut().push(nome),
                    );
                    crate::gtk_test::dialog_for(&parent)
                };
                let dialog = show(vec![], "");
                let abrir = crate::gtk_test::control::<gtk::Button>(&dialog, "abrir");
                assert!(!abrir.is_sensitive());
                let novo = crate::gtk_test::control::<gtk::Entry>(&dialog, "novo");
                let aviso = crate::gtk_test::control::<gtk::Label>(&dialog, "aviso");
                novo.set_text("nome inválido");
                crate::gtk_test::control::<gtk::Button>(&dialog, "criar").emit_clicked();
                assert!(aviso.text().contains("sem espaços"));
                novo.set_text("aula-03");
                novo.emit_activate();
                crate::gtk_test::spin_until(|| abrir.is_sensitive());
                assert!(aviso.text().contains("criado `aula-03`"));
                assert!(
                    rpc.list_projects("ana")
                        .unwrap()
                        .contains(&"aula-03".to_string())
                );
                abrir.emit_clicked();
                assert_eq!(chosen.borrow().as_slice(), ["aula-03"]);
                let dialog = show(vec!["um".into(), "dois".into()], "dois");
                let lista = crate::gtk_test::control::<gtk::ListBox>(&dialog, "lista");
                assert_eq!(lista.selected_row().unwrap().index(), 1);
                crate::gtk_test::control::<gtk::Button>(&dialog, "cancelar").emit_clicked();
                assert!(!dialog.is_visible());
                assert_eq!(chosen.borrow().len(), 1);
            }
            crate::gtk_test::dispose(&ui);
        });
    });
}

fn with_server(root: &std::path::Path, test: impl FnOnce(std::sync::Arc<crate::rpc::Rpc>)) {
    use expressa_aula_proto::turma_server::TurmaServer;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let aula = expressa_aula_server::Aula::new(root.into());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            tonic::transport::Server::builder()
                .add_service(TurmaServer::new(aula))
                .serve_with_incoming_shutdown(
                    tokio_stream::wrappers::TcpListenerStream::new(listener),
                    async {
                        let _ = stopped.await;
                    },
                )
                .await
                .unwrap();
        });
    });
    let rpc = std::sync::Arc::new(crate::rpc::Rpc::connect(&url).unwrap());
    test(rpc);
    stop.send(()).unwrap();
    server.join().unwrap();
}

#[test]
fn sincronizacao_atualiza_revisa_e_libera_a_janela() {
    gtk_test::run_isolated(|| {
        let (ui, dir, _app) = ui();
        ui.borrow().window.present();
        sincronizacao::show(&ui);
        assert!(ui.borrow().sync_window.is_none());
        with_server(dir.path(), |rpc| {
            ui.borrow_mut().files = Files::Remote {
                rpc,
                projeto: "aula-03".into(),
            };
            ui.borrow_mut().project = "ana".into();
            sincronizacao::show(&ui);
            let dialog = ui.borrow().sync_window.clone().unwrap();
            sincronizacao::show(&ui);
            assert_eq!(ui.borrow().sync_window.as_ref(), Some(&dialog));
            assert!(
                control::<Label>(&dialog, "origem")
                    .text()
                    .contains("aula-03")
            );
            let files = control::<Label>(&dialog, "arquivos");
            let edits = control::<Label>(&dialog, "edicoes");
            spin_until(|| files.text() == "Nenhum arquivo aguardando envio.");
            assert!(edits.text().starts_with("0 aba(s)"));
            let doc = open_doc(&ui, None, "");
            doc.buffer.insert_at_cursor("x");
            control::<Button>(&dialog, "atualizar").emit_clicked();
            spin_until(|| edits.text().starts_with("1 aba(s)"));
            control::<Button>(&dialog, "revisar_arquivos").emit_clicked();
            spin_until(|| {
                ui.borrow()
                    .status
                    .text()
                    .contains("todos os arquivos gerados")
            });
            control::<Button>(&dialog, "revisar_edicoes").emit_clicked();
            spin_until(|| {
                doc.copia_recuperacao.borrow().is_some() && !ui.borrow().recuperacao_aberta
            });
            control::<Button>(&dialog, "fechar").emit_clicked();
            assert!(ui.borrow().sync_window.is_none());
            let weak = dialog.downgrade();
            drop(dialog);
            spin_until(|| weak.upgrade().is_none());
            dispose(&ui);
            ui.borrow_mut().files = Files::None;
        });
    });
}

#[test]
fn remote_header_identifies_the_student_and_project() {
    gtk_test::run_isolated(|| {
        let (ui, dir, _app) = ui();
        with_server(dir.path(), |rpc| {
            {
                let mut u = ui.borrow_mut();
                u.files = Files::Remote {
                    rpc,
                    projeto: "aula-03".into(),
                };
                u.project = "ana".into();
            }
            open_doc(&ui, Some("exemplo.lep".into()), "1");
            let header = ui.borrow().window_title.clone();
            assert_eq!(header.title(), "exemplo.lep");
            assert_eq!(header.subtitle(), "ana / aula-03");
            dispose(&ui);
        });
    });
}

#[test]
fn server_menu_lists_current_projects_and_focuses_creation_separately() {
    gtk_test::run_isolated(|| {
        let (ui, dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        with_server(dir.path(), |rpc| {
            rpc.create_project("ana", "b").unwrap();
            {
                let mut u = ui.borrow_mut();
                u.files = Files::Remote {
                    rpc: rpc.clone(),
                    projeto: "b".into(),
                };
                u.project = "ana".into();
            }
            refresh_title(&ui);
            for name in ["trocar-projeto", "novo-projeto-remoto", "sincronizacao"] {
                assert!(win.lookup_action(name).unwrap().is_enabled(), "{name}");
            }
            // A project created after connecting must appear on the next request.
            rpc.create_project("ana", "a").unwrap();
            for action in ["trocar-projeto", "novo-projeto-remoto"] {
                trigger_win_action(&win, action);
                spin_until(|| {
                    gtk::Window::list_toplevels().iter().any(|w| {
                        w.downcast_ref::<gtk::Window>().is_some_and(|w| {
                            w.is_visible() && w.transient_for().as_ref() == Some(win.upcast_ref())
                        })
                    })
                });
                let dialog = dialog_for(&win);
                let list = control::<gtk::ListBox>(&dialog, "lista");
                let selected = list.selected_row().unwrap();
                assert_eq!(
                    selected.child().and_downcast::<Label>().unwrap().text(),
                    "b"
                );
                assert!(list.row_at_index(1).is_some());
                let focus = GtkWindowExt::focus(&dialog).unwrap();
                if action == "trocar-projeto" {
                    assert_eq!(focus, selected.upcast::<gtk::Widget>());
                } else {
                    assert!(focus.is_ancestor(&control::<Entry>(&dialog, "novo")));
                }
                dialog.close();
            }
            dispose(&ui);
        });
    });
}

#[test]
fn remote_conflict_preserves_edits_until_explicit_overwrite() {
    gtk_test::run_isolated(|| {
        let (ui, dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        with_server(dir.path(), |rpc| {
            rpc.create_project("ana", "aula").unwrap();
            let files = Files::Remote {
                rpc,
                projeto: "aula".into(),
            };
            let path = "teste.lep";
            files.create_file("ana", path, "original").unwrap();
            {
                let mut u = ui.borrow_mut();
                u.files = files.clone();
                u.project = "ana".into();
            }
            open_path(&ui, path);
            spin_until(|| current_doc(&ui).is_some());
            let doc = current_doc(&ui).unwrap();
            assert_eq!(doc.text(), "original");
            doc.buffer.insert_at_cursor("!");
            let edited = doc.text();
            let revision = doc.revision.borrow().clone().unwrap();
            files
                .write_file(
                    "ana",
                    path,
                    "outra edição",
                    &store::Expected::Revision(revision),
                )
                .unwrap();

            save_doc(&ui, &doc);
            spin_until(|| {
                gtk::Window::list_toplevels().iter().any(|w| {
                    w.downcast_ref::<gtk::Dialog>().is_some_and(|d| {
                        d.is_visible() && d.transient_for().as_ref() == Some(win.upcast_ref())
                    })
                })
            });
            assert!(doc.is_dirty());
            assert_eq!(doc.text(), edited);
            assert_eq!(files.read_file("ana", path).unwrap(), "outra edição");
            let alert = dialog_for(&win).downcast::<gtk::Dialog>().unwrap();
            let overwrite = alert
                .widget_for_response(gtk::ResponseType::Other(4))
                .unwrap();
            let button = overwrite.downcast::<Button>().unwrap();
            assert_eq!(button.label().as_deref(), Some("Substituir"));
            button.emit_clicked();
            spin_until(|| !doc.is_dirty());
            assert_eq!(files.read_file("ana", path).unwrap(), edited);
            assert_eq!(doc.text(), edited);
            dispose(&ui);
            ui.borrow_mut().files = Files::None;
        });
    });
}
