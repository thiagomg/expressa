//! Appearance preferences. Changes also apply to open tabs and the console.
use crate::{
    UiRc,
    prefs::{DEFAULT_FONT, MAX_FONT, MIN_FONT},
};
use gtk::glib;
use sourceview5::prelude::*;

fn row(label: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let title = gtk::Label::with_mnemonic(label);
    title.set_mnemonic_widget(Some(control));
    title.set_hexpand(true);
    title.set_xalign(0.0);
    row.append(&title);
    row.append(control);
    row
}

pub(crate) fn mostrar(ui: &UiRc) {
    let u = ui.borrow();
    let window = gtk::Window::builder()
        .title("Preferências")
        .transient_for(&u.window)
        .destroy_with_parent(true)
        .modal(true)
        .default_width(460)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    window.set_child(Some(&content));

    let dark = gtk::Switch::builder().active(u.prefs.dark).build();
    content.append(&row("_Tema escuro", &dark));
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let heading = gtk::Label::new(Some("Editor e console"));
    heading.set_xalign(0.0);
    heading.add_css_class("heading");
    content.append(&heading);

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
    let family = gtk::DropDown::from_strings(&labels);
    family.set_enable_search(true);
    family.set_selected(selected);
    content.append(&row("_Fonte", &family));
    let size = gtk::SpinButton::with_range(MIN_FONT.into(), MAX_FONT.into(), 1.0);
    size.set_value(u.prefs.font_size.into());
    content.append(&row("T_amanho (pt)", &size));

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
    content.append(
        &gtk::ScrolledWindow::builder()
            .has_frame(true)
            .min_content_height(132)
            .vexpand(true)
            .child(&preview)
            .build(),
    );
    drop(u);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let reset = gtk::Button::with_label("Restaurar fonte e tamanho");
    let close = gtk::Button::with_label("Fechar");
    close.set_hexpand(true);
    close.set_halign(gtk::Align::End);
    actions.append(&reset);
    actions.append(&close);
    content.append(&actions);
    close.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));

    names.insert(0, String::new());
    family.connect_selected_notify(glib::clone!(
        #[strong]
        ui,
        move |dropdown| {
            let Some(name) = names.get(dropdown.selected() as usize) else {
                return;
            };
            let mut u = ui.borrow_mut();
            u.prefs.font_family.clone_from(name);
            u.font_css.apply(&u.prefs);
            u.prefs.save();
        }
    ));
    size.connect_value_changed(glib::clone!(
        #[strong]
        ui,
        move |spin| {
            let mut u = ui.borrow_mut();
            u.prefs.font_size = spin.value_as_int() as u32;
            u.font_css.apply(&u.prefs);
            u.prefs.save();
        }
    ));
    dark.connect_active_notify(glib::clone!(
        #[strong]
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
