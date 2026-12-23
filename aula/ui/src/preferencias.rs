//! Appearance preferences. Changes also apply to open tabs and the console.
use crate::{
    UiRc,
    prefs::{DEFAULT_FONT, MAX_FONT, MIN_FONT},
};
use gtk::glib;
use sourceview5::prelude::*;

pub(crate) fn mostrar(ui: &UiRc) {
    let builder = gtk::Builder::new();
    builder
        .add_from_string(include_str!("../res/ui/preferencias.ui"))
        .expect("preferencias.ui: erro ao carregar a janela");
    let window: gtk::Window = builder.object("janela").expect("janela: GtkWindow");
    let dark: gtk::Switch = builder
        .object("tema_escuro")
        .expect("tema_escuro: GtkSwitch");
    let family: gtk::DropDown = builder.object("fonte").expect("fonte: GtkDropDown");
    let size: gtk::SpinButton = builder.object("tamanho").expect("tamanho: GtkSpinButton");
    let scroll: gtk::ScrolledWindow = builder.object("previa").expect("previa: GtkScrolledWindow");
    let reset: gtk::Button = builder.object("restaurar").expect("restaurar: GtkButton");
    let close: gtk::Button = builder.object("fechar").expect("fechar: GtkButton");

    let u = ui.borrow();
    window.set_transient_for(Some(&u.window));
    // Initialize before connecting the handlers that save preferences.
    u.window
        .lookup_action("tema")
        .expect("win.tema")
        .bind_property("state", &dark, "active")
        .transform_to(|_, state: glib::Variant| Some(state.str() == Some("escuro")))
        .sync_create()
        .build();

    let mut names: Vec<_> = window
        .pango_context()
        .list_families()
        .into_iter()
        .filter(|f| f.is_monospace())
        .map(|f| f.name().to_string())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    let mut labels = vec!["Padrão do sistema"];
    labels.extend(names.iter().map(String::as_str));
    let selected = if u.prefs.font_family.is_empty() {
        0
    } else if let Some(i) = names.iter().position(|n| n == &u.prefs.font_family) {
        i as u32 + 1
    } else {
        labels.push("Fonte indisponível");
        labels.len() as u32 - 1
    };
    family.set_model(Some(&gtk::StringList::new(&labels)));
    family.set_selected(selected);
    size.set_range(MIN_FONT.into(), MAX_FONT.into());
    size.set_increments(1.0, 10.0);
    size.set_value(u.prefs.font_size.into());

    let buffer = sourceview5::Buffer::new(None::<&gtk::TextTagTable>);
    buffer.set_language(u.languages.language("expressa").as_ref());
    buffer.set_style_scheme(crate::theme_scheme(ui).1.as_ref());
    buffer.set_text("tokens = funcao()\ninicio\n    escreva(\"Olá! 0O 1Il\")\nfim");
    let preview = sourceview5::View::with_buffer(&buffer);
    preview.set_editable(false);
    preview.set_cursor_visible(false);
    preview.set_monospace(true);
    preview.add_css_class("aula-code");
    preview.set_left_margin(10);
    preview.set_top_margin(8);
    scroll.set_child(Some(&preview));
    drop(u);

    close.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));

    names.insert(0, String::new());
    family.connect_selected_notify(glib::clone!(
        #[weak]
        ui,
        move |dropdown| {
            let Some(name) = names.get(dropdown.selected() as usize) else {
                return;
            };
            let mut u = ui.borrow_mut();
            u.prefs.font_family.clone_from(name);
            u.theme_css.apply_font(&u.prefs);
            u.prefs.save();
        }
    ));
    size.connect_value_changed(glib::clone!(
        #[weak]
        ui,
        move |spin| {
            let mut u = ui.borrow_mut();
            u.prefs.font_size = spin.value_as_int() as u32;
            u.theme_css.apply_font(&u.prefs);
            u.prefs.save();
        }
    ));
    dark.connect_active_notify(glib::clone!(
        #[weak]
        ui,
        move |switch| {
            crate::set_dark(&ui, switch.is_active());
            buffer.set_style_scheme(crate::theme_scheme(&ui).1.as_ref());
        }
    ));
    reset.connect_clicked(move |_| {
        family.set_selected(0);
        size.set_value(DEFAULT_FONT.into());
    });
    window.present();
}
