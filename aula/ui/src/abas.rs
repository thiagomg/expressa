//! Tabs: moving between them from the keyboard, the right-click menu on a
//! tab, middle-click to close, and reopening tabs closed by mistake.

use std::rc::Rc;

use gtk::prelude::*;

use crate::docs::Doc;
use crate::{
    MenuSection, UiRc, all_docs, close_doc, confirm_unsaved, mostrar_menu, remove_tab,
    revelar_na_arvore, set_status, switch_to,
};

/// How many closed tabs Ctrl+Shift+T can bring back.
const FECHADAS_MAXIMO: usize = 20;

/// Ctrl+Tab / Ctrl+PgDn (`passo` 1) and Ctrl+Shift+Tab / Ctrl+PgUp (-1), in
/// tab order, wrapping around.
pub fn vizinha(ui: &UiRc, passo: i32) {
    let nb = ui.borrow().notebook.clone();
    let n = nb.n_pages() as i32;
    if n < 2 {
        return;
    }
    let atual = nb.current_page().map_or(0, |p| p as i32);
    let alvo = (atual + passo).rem_euclid(n);
    mostrar_pagina(ui, alvo as u32);
}

/// Alt+1…Alt+8: that tab. Alt+9: the last one, however many there are.
pub fn numero(ui: &UiRc, n: u32) {
    let nb = ui.borrow().notebook.clone();
    let total = nb.n_pages();
    if total == 0 {
        return;
    }
    let alvo = if n == 9 { total - 1 } else { n - 1 };
    if alvo < total {
        mostrar_pagina(ui, alvo);
    }
}

fn mostrar_pagina(ui: &UiRc, pagina: u32) {
    let nb = ui.borrow().notebook.clone();
    let Some(widget) = nb.nth_page(Some(pagina)) else {
        return;
    };
    let doc = all_docs(ui)
        .into_iter()
        .find(|d| d.page.upcast_ref::<gtk::Widget>() == &widget);
    match doc {
        Some(d) => switch_to(ui, &d),
        None => nb.set_current_page(Some(pagina)),
    }
}

/// Mouse on `doc`'s tab: middle button closes it, right button opens the
/// tab menu.
pub fn ligar(ui: &UiRc, doc: &Rc<Doc>) {
    let clique = gtk::GestureClick::new();
    clique.set_button(0);
    let ui = Rc::downgrade(ui);
    let weak = Rc::downgrade(doc);
    clique.connect_pressed(move |g, _, x, y| {
        let (Some(ui), Some(doc)) = (ui.upgrade(), weak.upgrade()) else {
            return;
        };
        match g.current_button() {
            2 => {
                g.set_state(gtk::EventSequenceState::Claimed);
                fechar(&ui, &doc);
            }
            3 => {
                g.set_state(gtk::EventSequenceState::Claimed);
                menu(&ui, &doc, x, y);
            }
            _ => {}
        }
    });
    doc.tab.add_controller(clique);
}

fn menu(ui: &UiRc, doc: &Rc<Doc>, x: f64, y: f64) {
    let mais = |f: fn(&UiRc, &Rc<Doc>)| -> Box<dyn FnOnce()> {
        let ui = Rc::clone(ui);
        let doc = Rc::clone(doc);
        Box::new(move || f(&ui, &doc))
    };
    let fechar: MenuSection = vec![
        ("Fechar", "window-close-symbolic", mais(fechar)),
        (
            "Fechar as outras",
            "window-close-symbolic",
            mais(fechar_outras),
        ),
        (
            "Fechar as da direita",
            "window-close-symbolic",
            mais(fechar_a_direita),
        ),
    ];
    let mut secoes = vec![fechar];
    if !doc.is_untitled() {
        secoes.push(vec![
            (
                "Mostrar na árvore",
                "folder-open-symbolic",
                mais(|ui, d| revelar_na_arvore(ui, &d.name())),
            ),
            ("Copiar caminho", "edit-copy-symbolic", mais(copiar_caminho)),
        ]);
    }
    mostrar_menu(ui, doc.tab.upcast_ref(), x, y, secoes);
}

/// Close one tab (asks about unsaved changes); Ctrl+Shift+T can reopen it.
pub fn fechar(ui: &UiRc, doc: &Rc<Doc>) {
    close_doc(ui, doc);
}

fn fechar_outras(ui: &UiRc, doc: &Rc<Doc>) {
    let outras = all_docs(ui)
        .into_iter()
        .filter(|d| !Rc::ptr_eq(d, doc))
        .collect();
    fechar_varias(ui, outras);
}

fn fechar_a_direita(ui: &UiRc, doc: &Rc<Doc>) {
    let nb = ui.borrow().notebook.clone();
    let Some(aqui) = nb.page_num(&doc.page) else {
        return;
    };
    let direita = all_docs(ui)
        .into_iter()
        .filter(|d| nb.page_num(&d.page).is_some_and(|p| p > aqui))
        .collect();
    fechar_varias(ui, direita);
}

/// Close `docs`, with one question for all the unsaved ones among them.
fn fechar_varias(ui: &UiRc, docs: Vec<Rc<Doc>>) {
    let sujas: Vec<Rc<Doc>> = docs.iter().filter(|d| d.is_dirty()).cloned().collect();
    let fechar_todas = {
        let ui = Rc::clone(ui);
        move || {
            for d in &docs {
                lembrar_fechada(&ui, d);
                remove_tab(&ui, d);
            }
        }
    };
    if sujas.is_empty() {
        fechar_todas();
    } else {
        confirm_unsaved(ui, sujas, fechar_todas);
    }
}

/// `doc` is being closed by the user: keep where it was, for Ctrl+Shift+T.
/// Tabs never saved have no file to reopen.
pub fn lembrar_fechada(ui: &UiRc, doc: &Rc<Doc>) {
    if doc.is_untitled() {
        return;
    }
    let linha = doc.cursor().line() as u32 + 1;
    let mut u = ui.borrow_mut();
    u.abas_fechadas.retain(|(n, _)| *n != doc.name());
    u.abas_fechadas.push((doc.name(), linha));
    if u.abas_fechadas.len() > FECHADAS_MAXIMO {
        u.abas_fechadas.remove(0);
    }
}

/// Ctrl+Shift+T: reopen the last closed tab, on the line it was at.
pub fn reabrir(ui: &UiRc) {
    let Some((nome, linha)) = ui.borrow_mut().abas_fechadas.pop() else {
        set_status(ui, "nenhuma aba fechada para reabrir");
        return;
    };
    crate::open_path_status(ui, &nome, move |ui, result| match result {
        Ok(doc) => doc.goto_line(linha),
        Err(crate::OpenFailure::Failed) => reabrir(ui),
        Err(crate::OpenFailure::Cancelled) => {}
    });
}

fn copiar_caminho(ui: &UiRc, doc: &Rc<Doc>) {
    let caminho = {
        let u = ui.borrow();
        match &u.files {
            crate::store::Files::Local(raiz) => raiz.join(doc.name()).display().to_string(),
            _ => doc.name(),
        }
    };
    let window = ui.borrow().window.clone();
    window.clipboard().set_text(&caminho);
    crate::avisar_editor(ui, &format!("Caminho copiado: {caminho}"));
}

#[cfg(test)]
mod tests {
    #[test]
    fn atalhos_das_abas_sao_validos() {
        use crate::atalhos::{ABA_ANTERIOR, ABA_NUMERO_MOD, PROXIMA_ABA, acelerador};
        use gtk::gdk::ModifierType;
        use std::ffi::CString;

        let mut teclas = vec![
            "<Control>Tab".to_string(),
            PROXIMA_ABA.into(),
            "<Control><Shift>Tab".into(),
            "<Control><Shift>ISO_Left_Tab".into(),
            ABA_ANTERIOR.into(),
            "<Primary><Shift>t".into(),
            "<Primary>question".into(),
        ];
        teclas.extend((1..=9).map(|n| format!("{ABA_NUMERO_MOD}{n}")));
        for t in teclas {
            let accel = CString::new(acelerador(&t).as_bytes()).unwrap();
            let (mut key, mut mods) = (0, 0);
            // SAFETY: Keyval accelerator parsing does not need GTK initialization
            // or a display. The C string and both output pointers are valid.
            let aceita =
                unsafe { gtk::ffi::gtk_accelerator_parse(accel.as_ptr(), &mut key, &mut mods) };
            assert_ne!(aceita, 0, "{t}");
            if t.starts_with("<Primary>") {
                let primarios = ModifierType::META_MASK | ModifierType::CONTROL_MASK;
                let esperado = if cfg!(target_os = "macos") {
                    ModifierType::META_MASK
                } else {
                    ModifierType::CONTROL_MASK
                };
                assert_eq!(mods & primarios.bits(), esperado.bits(), "{t}");
            }
        }
    }
}
