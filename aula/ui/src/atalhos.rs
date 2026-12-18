//! Platform-specific shortcuts and the keyboard help window.

use gtk::prelude::*;
use gtk::{Box as GtkBox, Label, Orientation, ScrolledWindow};

pub(crate) const MACOS: bool = cfg!(target_os = "macos");

pub(crate) const PRIMARY_MASK: gtk::gdk::ModifierType = if MACOS {
    gtk::gdk::ModifierType::META_MASK
} else {
    gtk::gdk::ModifierType::CONTROL_MASK
};

// GTK 4 parses <Primary> as Control on every platform.
pub(crate) fn acelerador(teclas: &str) -> std::borrow::Cow<'_, str> {
    match teclas.strip_prefix("<Primary>") {
        Some(resto) => format!("{}{resto}", if MACOS { "<Meta>" } else { "<Control>" }).into(),
        None => teclas.into(),
    }
}

pub(crate) fn rotulo(teclas: &str) -> String {
    if MACOS {
        teclas
            .replace("Ctrl+Shift+", "⇧⌘")
            .replace("Ctrl+", "⌘")
            .replace("Shift+", "⇧")
    } else {
        teclas.to_owned()
    }
}

pub(crate) const PROXIMA_ABA: &str = if MACOS {
    "<Meta><Alt>Right"
} else {
    "<Primary>Page_Down"
};
pub(crate) const ABA_ANTERIOR: &str = if MACOS {
    "<Meta><Alt>Left"
} else {
    "<Primary>Page_Up"
};
pub(crate) const ABA_NUMERO_MOD: &str = if MACOS { "<Meta>" } else { "<Alt>" };
pub(crate) const TROCAR: &str = if MACOS {
    "<Meta><Shift>h"
} else {
    "<Primary>h"
};
pub(crate) const COMPLETAR: &str = if MACOS {
    "<Control><Shift>space"
} else {
    "<Control>space"
};
pub(crate) const ARRUMAR_RECUO: &str = if MACOS {
    "<Meta><Shift>i"
} else {
    "<Control><Alt>backslash"
};
pub(crate) const MOVER_LINHA_MOD: &str = if MACOS { "<Meta><Alt>" } else { "<Alt>" };
pub(crate) const LIMPAR_REPL: &str = if MACOS { "<Meta>k" } else { "<Control>l" };

pub(crate) fn nome_acelerador(teclas: &str) -> String {
    let (tecla, modificadores) =
        gtk::accelerator_parse(acelerador(teclas).as_ref()).expect("atalho válido");
    gtk::accelerator_get_label(tecla, modificadores).into()
}

pub fn mostrar(parent: &impl IsA<gtk::Window>) {
    let window = gtk::Window::builder()
        .transient_for(parent)
        .title("Atalhos do teclado")
        .default_width(520)
        .default_height(560)
        .build();
    let v = GtkBox::new(Orientation::Vertical, 4);
    v.set_margin_start(16);
    v.set_margin_end(16);
    v.set_margin_top(12);
    v.set_margin_bottom(16);

    let atalhos: &[(&str, &[(&str, &str)])] = &[
        (
            "Arquivos e abas",
            &[
                ("Ctrl+N", "arquivo novo"),
                ("Ctrl+S", "salvar"),
                ("Ctrl+W", "fechar a aba"),
                ("Ctrl+Shift+T", "reabrir a última aba fechada"),
                (
                    &format!(
                        "{} · {}",
                        nome_acelerador("<Control>Tab"),
                        nome_acelerador(PROXIMA_ABA)
                    ),
                    "próxima aba",
                ),
                (
                    &format!(
                        "{} · {}",
                        nome_acelerador("<Control><Shift>Tab"),
                        nome_acelerador(ABA_ANTERIOR)
                    ),
                    "aba anterior",
                ),
                (
                    &format!(
                        "{} … {}",
                        nome_acelerador(&format!("{ABA_NUMERO_MOD}1")),
                        nome_acelerador(&format!("{ABA_NUMERO_MOD}8"))
                    ),
                    "ir para a aba 1 … 8",
                ),
                (
                    &nome_acelerador(&format!("{ABA_NUMERO_MOD}9")),
                    "ir para a última aba",
                ),
                ("clique do meio na aba", "fechar a aba"),
                ("clique direito na aba", "fechar outras, mostrar na árvore…"),
                (
                    if MACOS { "Delete · ⌘⌫" } else { "Delete" },
                    "apagar o item selecionado na árvore de arquivos",
                ),
                ("Ctrl+Q", "sair"),
            ],
        ),
        (
            "Editar",
            &[
                ("Ctrl+/", "comentar ou descomentar as linhas"),
                ("Ctrl+D", "duplicar as linhas"),
                #[cfg(target_os = "macos")]
                ("⌥← · ⌥→", "mover o cursor uma palavra por vez"),
                #[cfg(target_os = "macos")]
                ("⌥⇧← · ⌥⇧→", "selecionar por palavra"),
                (&nome_acelerador(COMPLETAR), "mostrar sugestões de código"),
                (
                    &format!(
                        "{} · {}",
                        nome_acelerador(&format!("{MOVER_LINHA_MOD}Up")),
                        nome_acelerador(&format!("{MOVER_LINHA_MOD}Down"))
                    ),
                    "mover as linhas",
                ),
                ("Tab · Shift+Tab", "aumentar ou diminuir o recuo"),
                (&nome_acelerador(ARRUMAR_RECUO), "arrumar o recuo"),
                ("Ctrl+Z · Ctrl+Shift+Z", "desfazer · refazer"),
            ],
        ),
        (
            "Buscar e navegar",
            &[
                (
                    &format!(
                        "{} · {}",
                        nome_acelerador("<Primary>f"),
                        nome_acelerador(TROCAR)
                    ),
                    "buscar e trocar no arquivo",
                ),
                ("Ctrl+G", "ir para a linha"),
                ("Ctrl+Shift+F", "buscar (e trocar) em todos os arquivos"),
                ("Ctrl+P", "abrir um arquivo do projeto pelo nome"),
                ("Ctrl+Shift+O", "ir para uma função do arquivo"),
                ("F12 · Ctrl+clique", "ir para a definição"),
                ("F1", "ajuda sobre o nome sob o cursor"),
            ],
        ),
        (
            "Executar e depurar",
            &[
                ("F5", "executar · continuar quando pausado no depurador"),
                ("F6", "depurar"),
                ("F9", "ponto de parada"),
                ("F10", "próxima linha"),
                ("F11 · Shift+F11", "entrar na função · sair da função"),
            ],
        ),
        (
            "Ver",
            &[
                ("F7", "mostrar ou esconder os arquivos"),
                ("F8", "mostrar ou esconder o Painel depurar"),
                ("Ctrl+J", "mostrar ou esconder o painel inferior"),
                (
                    "Ctrl+Shift+F12",
                    "esconder os painéis ou restaurar a disposição anterior",
                ),
                ("Shift+F8", "mostrar ou esconder a linha de argumentos"),
                ("Ctrl+,", "preferências"),
                ("Ctrl+= · Ctrl+- · Ctrl+0", "letra maior · menor · normal"),
                ("Ctrl+?", "esta lista"),
            ],
        ),
        (
            "REPL",
            &[
                (&nome_acelerador("<Control>c"), "interromper a avaliação"),
                (&nome_acelerador(LIMPAR_REPL), "limpar o histórico visível"),
            ],
        ),
    ];
    for (secao, itens) in atalhos {
        let titulo = Label::new(None);
        titulo.set_markup(&format!("<b>{secao}</b>"));
        titulo.set_xalign(0.0);
        titulo.set_margin_top(10);
        v.append(&titulo);
        let grade = gtk::Grid::new();
        grade.set_column_spacing(24);
        grade.set_row_spacing(2);
        for (i, (teclas, o_que)) in itens.iter().enumerate() {
            let t = Label::new(Some(&rotulo(teclas)));
            t.set_xalign(0.0);
            t.add_css_class("monospace");
            let o = Label::new(Some(o_que));
            o.set_xalign(0.0);
            grade.attach(&t, 0, i as i32, 1, 1);
            grade.attach(&o, 1, i as i32, 1, 1);
        }
        v.append(&grade);
    }
    let rolagem = ScrolledWindow::builder().child(&v).vexpand(true).build();
    window.set_child(Some(&rolagem));
    let fechar = gtk::ShortcutController::new();
    if let Some(trigger) = gtk::ShortcutTrigger::parse_string("Escape") {
        let w = window.clone();
        fechar.add_shortcut(gtk::Shortcut::new(
            Some(trigger),
            Some(gtk::CallbackAction::new(move |_, _| {
                w.close();
                gtk::glib::Propagation::Stop
            })),
        ));
    }
    window.add_controller(fechar);
    window.present();
}
