use crate::gtk_test::{activate_shortcut, control, dialog_for, dispose, spin_until, ui};
use crate::*;

#[test]
fn search_controls_navigate_replace_and_return_focus() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        let doc = open_doc(&ui, None, "soma SOMA somar soma");
        doc.buffer.place_cursor(&doc.buffer.start_iter());
        doc.view.grab_focus();
        activate_shortcut(
            &win,
            &atalhos::acelerador("<Primary>f"),
            gtk::PropagationPhase::Bubble,
        );
        let entry = ui.borrow().search_entry.clone();
        assert!(ui.borrow().search_revealer.reveals_child());
        assert!(GtkWindowExt::focus(&win).unwrap().is_ancestor(&entry));
        let click = |id| control::<Button>(win.upcast_ref(), id).emit_clicked();
        for id in ["maiusculas", "palavra_inteira", "regex"] {
            control::<gtk::ToggleButton>(win.upcast_ref(), id).set_active(true);
        }
        let settings = ui.borrow().search_settings.clone();
        assert!(settings.is_case_sensitive());
        assert!(settings.is_at_word_boundaries());
        assert!(settings.is_regex_enabled());
        entry.set_text("s.ma");
        entry.emit_activate();
        let selected = || doc.buffer.selection_bounds().unwrap().0.offset();
        assert_eq!(selected(), 0);
        click("proxima_ocorrencia");
        assert_eq!(selected(), 16);
        click("ocorrencia_anterior");
        assert_eq!(selected(), 0);
        ui.borrow().replace_entry.set_text("total");
        click("trocar");
        assert_eq!(doc.text(), "total SOMA somar soma");
        click("trocar_todas");
        assert_eq!(
            ui.borrow().aviso_editor.title().as_deref(),
            Some("Substituições feitas")
        );
        assert_eq!(doc.text(), "total SOMA somar total");
        click("fechar_busca");
        assert!(!ui.borrow().search_revealer.reveals_child());
        assert_eq!(
            GtkWindowExt::focus(&win).as_ref(),
            Some(doc.view.upcast_ref())
        );
        dispose(&ui);
    });
}

#[test]
fn resizing_gives_extra_width_to_the_editor() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        let editor = ui.borrow().notebook.clone();
        let files = control::<gtk::Paned>(win.upcast_ref(), "divisor_arquivos");
        win.set_default_size(1050, 650);
        win.present();
        open_doc(&ui, None, "1");
        spin_until(|| editor.width() > 200);
        let width = editor.width();
        assert_eq!(files.position(), 208);
        let panel = control::<GtkBox>(win.upcast_ref(), "painel_arquivos");
        trigger_win_action(&win, "mostrar-arquivos");
        assert!(!panel.get_visible());
        trigger_win_action(&win, "mostrar-arquivos");
        assert!(panel.is_visible());
        win.set_default_size(1350, 800);
        spin_until(|| editor.width() > width + 200);
        assert_eq!(files.position(), 208);
        dispose(&ui);
    });
}

#[test]
fn reopen_session_and_confirm_close_while_paused() {
    gtk_test::run_isolated(|| {
        let (first, dir, app) = ui();
        let win = first.borrow().window.clone();
        win.present();
        let source = "escreva(1)\nescreva(2)\n";
        for name in ["a.lep", "b.lep"] {
            std::fs::write(dir.path().join(name), source).unwrap();
            first.borrow_mut().project_files.push(name.into());
        }
        sessao::restaurar(&first);
        spin_until(|| first.borrow().sessao_pronta);
        assert!(all_docs(&first).is_empty());
        let a = open_doc(&first, Some("a.lep".into()), source);
        open_doc(&first, Some("b.lep".into()), source);
        switch_to(&first, &a);
        a.goto_line(2);
        assert!(a.toggle_breakpoint(1));
        win.close();
        assert!(background::persistence().flush(std::time::Duration::from_secs(5)));

        let prefs = Prefs {
            pasta: dir.path().display().to_string(),
            exemplos_perguntados: true,
            ..Default::default()
        };
        let reopened = build_ui_with_prefs(&app, true, prefs);
        let win = reopened.borrow().window.clone();
        spin_until(|| {
            let u = reopened.borrow();
            matches!(u.files, Files::Local(_)) && u.sessao_pronta
        });
        assert_eq!(all_docs(&reopened).len(), 2);
        let active = current_doc(&reopened).unwrap();
        assert_eq!(active.name(), "a.lep");
        assert_eq!(active.cursor().line(), 1);
        assert!(active.breakpoint_lines().contains(&1));
        activate_shortcut(&win, "F6", gtk::PropagationPhase::Capture);
        spin_until(|| {
            reopened
                .borrow()
                .execucao
                .run
                .as_ref()
                .is_some_and(|r| r.paused.is_some())
        });
        win.close();
        assert!(win.is_visible());
        let dialog = dialog_for(&win).downcast::<gtk::Dialog>().unwrap();
        dialog.response(gtk::ResponseType::Other(1));
        spin_until(|| !win.is_visible());
        assert!(reopened.borrow().interrupcao_aceita.get());
    });
}

#[test]
fn argument_and_status_bars_use_the_live_controls() {
    gtk_test::run(|| {
        let (ui, dir, _app) = ui();
        let win = ui.borrow().window.clone();
        let window = win.upcast_ref();
        let args = control::<Entry>(window, "argumentos");
        let active = control::<Button>(window, "argumentos_ativos");
        assert!(!args.parent().unwrap().get_visible());
        assert!(!active.get_visible());
        args.set_text("um dois");
        assert!(active.get_visible());
        active.emit_clicked();
        assert!(args.parent().unwrap().get_visible());
        assert!(!active.get_visible());
        assert_eq!(ui.borrow().execucao.args_entry.text(), "um dois");
        let size = ui.borrow().prefs.font_size;
        trigger_win_action(&win, "letra-maior");
        assert_eq!(ui.borrow().prefs.font_size, size + 1);
        trigger_win_action(&win, "letra-menor");
        assert_eq!(ui.borrow().prefs.font_size, size);

        set_local_project_path(&ui, dir.path());
        assert_eq!(
            control::<Label>(window, "caminho").text(),
            prefs::path_for_display(dir.path())
        );
        let doc = open_doc(&ui, None, "1\n2");
        doc.goto_line(2);
        assert_eq!(control::<Label>(window, "cursor").text(), "2:1");
        *doc.diag.borrow_mut() = Some(docs::Diag {
            line: 2,
            message: "erro".into(),
            start: 2,
            end: 3,
        });
        refresh_diag_label(&ui);
        assert!(
            control::<Label>(window, "diagnostico")
                .text()
                .contains("linha 2: erro")
        );

        let button = control::<gtk::MenuButton>(window, "operacoes");
        assert!(!button.get_visible());
        let operation = ui
            .borrow()
            .execucao
            .operations
            .begin("Abrindo", Default::default(), true);
        assert!(button.get_visible());
        drop(operation);
        assert!(!button.get_visible());
        dispose(&ui);
    });
}

#[test]
fn header_tracks_the_active_document_and_project() {
    gtk_test::run_isolated(|| {
        let (ui, dir, _app) = ui();
        let win = ui.borrow().window.clone();
        let header = ui.borrow().window_title.clone();
        win.present();
        assert_eq!(header.title(), "Expressa Aula");
        assert!(header.subtitle().is_empty());
        assert_eq!(win.title().as_deref(), Some(APP_TITLE));

        let project = dir.path().join("Meu Projeto");
        std::fs::create_dir(&project).unwrap();
        open_local_project(&ui, project);
        spin_until(|| header.subtitle() == "Meu Projeto");
        assert_eq!(header.title(), "Expressa Aula");

        let doc = open_doc(&ui, Some("exemplo.lep".into()), "1");
        doc.buffer.set_text("2");
        assert_eq!(header.title(), "● exemplo.lep");
        assert_eq!(
            win.title().unwrap(),
            format!("● exemplo.lep — Meu Projeto — {APP_TITLE}")
        );
        let other = open_doc(&ui, Some("outro.lep".into()), "3");
        assert_eq!(header.title(), "outro.lep");
        ui.borrow().notebook.set_current_page(Some(0));
        spin_until(|| header.title() == "● exemplo.lep");
        doc.mark_saved();
        assert_eq!(header.title(), "exemplo.lep");
        close_doc(&ui, &doc);
        assert_eq!(header.title(), "outro.lep");
        close_doc(&ui, &other);
        assert_eq!(header.title(), "Expressa Aula");
        assert_eq!(header.subtitle(), "Meu Projeto");
        assert_eq!(win.title().unwrap(), format!("Meu Projeto — {APP_TITLE}"));
        dispose(&ui);
    });
}

#[test]
fn hidden_arguments_are_used_during_interactive_runs() {
    gtk_test::run_isolated(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.present();
        let doc = open_doc(
            &ui,
            None,
            "escreva(argumentos[0])\nescreva(\"recebi \" + leia())\n",
        );
        let args = ui.borrow().execucao.args_entry.clone();
        let indicator = control::<Button>(win.upcast_ref(), "argumentos_ativos");
        let stop = control::<Button>(win.upcast_ref(), "parar_execucao");
        let debug = control::<gtk::FlowBox>(win.upcast_ref(), "barra_execucao");
        activate_shortcut(&win, "<Shift>F8", gtk::PropagationPhase::Capture);
        assert!(GtkWindowExt::focus(&win).unwrap().is_ancestor(&args));
        args.set_text("\"um dois\"");
        control::<Button>(win.upcast_ref(), "fechar_argumentos").emit_clicked();
        assert!(indicator.is_visible());
        assert_eq!(
            GtkWindowExt::focus(&win).as_ref(),
            Some(doc.view.upcast_ref())
        );
        let console = ui.borrow().execucao.console.clone();
        activate_shortcut(&win, "F5", gtk::PropagationPhase::Capture);
        spin_until(|| console.is_reading());
        assert!(stop.is_visible());
        assert!(!debug.get_visible());
        console.replace_input("resposta");
        assert!(console.commit_input());
        spin_until(|| ui.borrow().execucao.execution.availability().is_ok());
        assert!(!stop.is_visible());
        let buffer = console.view.buffer();
        let output = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        assert!(
            output.contains("um dois") && output.contains("recebi resposta"),
            "{output}"
        );
        activate_shortcut(&win, "F5", gtk::PropagationPhase::Capture);
        spin_until(|| console.is_reading());
        stop.emit_clicked();
        spin_until(|| ui.borrow().execucao.execution.availability().is_ok());
        assert!(!console.is_reading());
        assert!(!stop.is_visible());
        args.set_text("   ");
        assert!(!indicator.get_visible());
        dispose(&ui);
    });
}

#[test]
fn editor_toast_preserves_focus_status_and_console_space() {
    gtk_test::run(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        let doc = open_doc(&ui, None, "escreva(1)");
        win.present();
        doc.view.grab_focus();
        let overlay = control::<adw::ToastOverlay>(win.upcast_ref(), "avisos_editor");
        let toast = ui.borrow().aviso_editor.clone();
        let console = ui.borrow().execucao.console.view.clone();
        assert!(doc.view.is_ancestor(&overlay));
        assert!(!console.is_ancestor(&overlay));
        spin_until(|| overlay.height() > 0);
        let height = overlay.height();
        set_status(&ui, "execução pausada");
        let dismissed = Rc::new(std::cell::Cell::new(false));
        let flag = Rc::clone(&dismissed);
        toast.connect_dismissed(move |_| flag.set(true));
        trigger_win_action(&win, "letra-maior");
        trigger_win_action(&win, "letra-menor");
        assert!(
            toast
                .title()
                .unwrap()
                .contains(&format!("{} pt", ui.borrow().prefs.font_size))
        );
        assert!(toast.timeout() > 0);
        spin_until(|| dismissed.get());
        assert_eq!(overlay.height(), height);
        assert_eq!(ui.borrow().status.text(), "execução pausada");
        assert_eq!(
            GtkWindowExt::focus(&win).as_ref(),
            Some(doc.view.upcast_ref())
        );
        dispose(&ui);
    });
}

#[test]
fn long_tabs_open_at_the_top_and_allow_navigation_after_restoring_a_line() {
    gtk_test::run_isolated(|| {
        let (ui, dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.set_default_size(1050, 680);
        win.present();
        spin_until(|| ui.borrow().notebook.height() > 0);
        let text = "escreva(123)\n".repeat(500);
        std::fs::write(dir.path().join("longo.lep"), &text).unwrap();
        open_path(&ui, "longo.lep");
        spin_until(|| current_doc(&ui).is_some());
        let doc = current_doc(&ui).unwrap();
        let adjustment = doc.view.vadjustment().unwrap();
        spin_until(|| doc.view.height() > 0 && adjustment.upper() > adjustment.page_size());
        assert_eq!(doc.cursor().line(), 0);
        assert!(doc.view.visible_rect().y() <= 0);

        // Session restoration requests a line before the new page has a size.
        let restored = open_doc(&ui, None, &text);
        restored.goto_line(500);
        let view = &restored.view;
        let visible = |line| {
            let rect = view.visible_rect();
            let (top, height) = view.line_yrange(&restored.buffer.iter_at_line(line).unwrap());
            height > 0 && top >= rect.y() && top + height <= rect.y() + rect.height()
        };
        spin_until(|| visible(499));
        view.emit_move_cursor(gtk::MovementStep::BufferEnds, -1, false);
        spin_until(|| restored.cursor().line() == 0 && visible(0));

        // Scrolling by hand must not move the caret or snap back to it.
        restored.goto_line(500);
        let adjustment = view.vadjustment().unwrap();
        spin_until(|| adjustment.value() >= adjustment.upper() - adjustment.page_size());
        adjustment.set_value(adjustment.lower());
        spin_until(|| visible(0));
        assert_eq!(restored.cursor().line(), 499);
        switch_to(&ui, &doc);
        spin_until(|| doc.view.is_mapped());
        assert!(doc.view.visible_rect().y() <= 0);
        dispose(&ui);
    });
}

#[test]
fn short_tab_keeps_the_first_line_visible_with_the_cursor_at_the_end() {
    gtk_test::run_isolated(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.set_default_size(1050, 680);
        win.present();
        let doc = open_doc(&ui, None, "a\nb\nc\nd\ne");
        let view = &doc.view;
        spin_until(|| view.height() > 0 && view.has_focus());
        let divider = control::<gtk::Paned>(win.upcast_ref(), "divisor_editor");
        let (y, h) = view.line_yrange(&doc.buffer.end_iter());
        let needed = view.top_margin() + y + h;
        divider.set_position(divider.position() - view.height() + needed + h);
        spin_until(|| view.height() >= needed && view.height() < needed + view.bottom_margin());

        // Reopen at the last line before the new page is allocated.
        let doc = open_doc(&ui, None, "a\nb\nc\nd\ne");
        let view = &doc.view;
        doc.goto_line(5);
        // Restore another tab before GTK allocates the first one.
        let other = open_doc(&ui, None, "other");
        spin_until(|| other.view.height() > 0);
        let ready = std::time::Instant::now() + std::time::Duration::from_millis(100);
        spin_until(|| std::time::Instant::now() >= ready);
        switch_to(&ui, &doc);
        spin_until(|| view.height() > 0 && view.has_focus());

        // Allow GTK's animated scroll to finish before checking both edges.
        let check = || {
            let end = std::time::Instant::now() + std::time::Duration::from_millis(350);
            spin_until(|| std::time::Instant::now() >= end);
            assert_eq!(doc.cursor().line(), 4);
            let rect = view.visible_rect();
            assert_eq!(rect.y(), -view.top_margin());
            assert!(rect.y() + rect.height() >= y + h);
        };
        check();
        view.emit_move_cursor(gtk::MovementStep::BufferEnds, -1, false);
        spin_until(|| doc.cursor().line() == 0);
        view.emit_move_cursor(gtk::MovementStep::BufferEnds, 1, false);
        check();
        dispose(&ui);
    });
}

#[test]
fn first_layout_aligns_line_one_without_resetting_manual_scroll_on_tab_switch() {
    gtk_test::run_isolated(|| {
        let (ui, _dir, _app) = ui();
        let win = ui.borrow().window.clone();
        win.set_default_size(920, 680);
        win.present();
        spin_until(|| ui.borrow().notebook.height() > 0);

        let text = "escreva(1)\n".repeat(60);
        let doc = open_doc(&ui, None, &text);
        let view = &doc.view;
        let adjustment = view.vadjustment().unwrap();
        // Simulate a stale offset that clips the first three pixels of line one.
        let injected = Rc::new(std::cell::Cell::new(false));
        let flag = Rc::clone(&injected);
        let offset = f64::from(view.top_margin() + 3);
        adjustment.connect_changed(move |a| {
            if a.page_size() > 0.0 && a.upper() > a.page_size() + offset && !flag.replace(true) {
                a.set_value(offset);
            }
        });
        spin_until(|| injected.get() && view.height() > 0);
        assert_eq!(view.visible_rect().y(), -view.top_margin());

        adjustment.set_value(offset);
        let other = open_doc(&ui, None, &text);
        spin_until(|| other.view.height() > 0);
        switch_to(&ui, &doc);
        spin_until(|| view.is_mapped());
        assert_eq!(adjustment.value(), offset);
        dispose(&ui);
    });
}
