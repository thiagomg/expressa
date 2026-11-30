//! Searchable native reference alongside the code. Contextual F1 help lives in `assist`.

use std::rc::Rc;

use expressa::runtime::{BuiltinDoc, NATIVAS, docs_agrupados, lookup_alvo, tema_de};
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, Button, Label, ListBox, ListBoxRow, Orientation, Paned, PolicyType,
    ScrolledWindow, SearchEntry, SelectionMode, Widget, pango,
};

const LARGURA_INICIAL: i32 = 336;

struct EntryRef {
    doc: &'static BuiltinDoc,
    key: String,
    names: Vec<String>,
    keywords: String,
}

fn sem_marca(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'Á' | 'À' | 'Â' | 'Ã' => 'a',
            'é' | 'ê' | 'É' | 'Ê' => 'e',
            'í' | 'Í' => 'i',
            'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => 'o',
            'ú' | 'Ú' => 'u',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

impl EntryRef {
    fn new(doc: &'static BuiltinDoc) -> Self {
        let module = doc.module.as_deref();
        let key = module.map_or_else(|| doc.name.clone(), |m| format!("{m}::{}", doc.name));
        let mut names = vec![sem_marca(&doc.name)];
        if let Some(native) = NATIVAS
            .iter()
            .find(|n| n.module == module && n.names[0] == doc.name)
        {
            for alias in &native.names[1..] {
                names.push(sem_marca(alias));
                if let Some(m) = module {
                    names.push(format!("{m}::{}", sem_marca(alias)));
                }
            }
        }
        names.push(sem_marca(&key));
        let keywords = format!(
            "{} {} {} {}",
            names.join(" "),
            module.unwrap_or("nucleo"),
            sem_marca(tema_de(module, &doc.name)),
            sem_marca(&doc.summary)
        );
        Self {
            doc,
            key,
            names,
            keywords,
        }
    }

    fn rank(&self, query: &str) -> Option<u8> {
        if query.is_empty() {
            return Some(0);
        }
        if self.names.iter().any(|name| name == query) {
            Some(0)
        } else if self.names.iter().any(|name| name.starts_with(query)) {
            Some(1)
        } else if query
            .split_whitespace()
            .all(|term| self.keywords.contains(term))
        {
            Some(2)
        } else {
            None
        }
    }
}

pub(crate) struct PainelAjuda {
    pub(crate) widget: GtkBox,
    search: SearchEntry,
    results: ListBox,
    results_scroll: ScrolledWindow,
    detail_scroll: ScrolledWindow,
    details: GtkBox,
    signature: Label,
    module: Label,
    summary: Label,
    example_box: GtkBox,
    example: Label,
    copy: Button,
    entries: Vec<EntryRef>,
    return_focus: glib::WeakRef<Widget>,
}

impl PainelAjuda {
    pub(crate) fn new() -> Rc<Self> {
        let widget = GtkBox::new(Orientation::Vertical, 0);
        widget.add_css_class("aula-ajuda");
        widget.set_visible(false);
        widget.connect_map(|widget| {
            widget.add_tick_callback(|widget, _| {
                let Some(split) = widget.parent().and_downcast::<Paned>() else {
                    return glib::ControlFlow::Break;
                };
                if !split.is_position_set() {
                    if split.width() == 0 {
                        return glib::ControlFlow::Continue;
                    }
                    split.set_position((split.width() - LARGURA_INICIAL).max(0));
                }
                glib::ControlFlow::Break
            });
        });

        let header = GtkBox::new(Orientation::Horizontal, 8);
        let heading = Label::new(Some("Funções nativas"));
        heading.add_css_class("heading");
        heading.set_hexpand(true);
        heading.set_xalign(0.0);
        let close = Button::from_icon_name("window-close-symbolic");
        close.add_css_class("flat");
        close.set_tooltip_text(Some("Fechar ajuda (Esc)"));
        close.update_property(&[gtk::accessible::Property::Label("Fechar ajuda")]);
        header.append(&heading);
        header.append(&close);

        let search = SearchEntry::builder()
            .placeholder_text("Buscar funções ou módulos")
            .build();
        search.update_property(&[gtk::accessible::Property::Label(
            "Buscar funções ou módulos",
        )]);

        let top = GtkBox::new(Orientation::Vertical, 8);
        top.add_css_class("aula-ajuda-topo");
        top.append(&header);
        top.append(&search);
        widget.append(&top);

        let results = ListBox::new();
        results.set_selection_mode(SelectionMode::Single);
        let empty = Label::new(Some("Nenhuma função encontrada."));
        empty.add_css_class("dim-label");
        empty.set_margin_top(16);
        empty.set_margin_bottom(16);
        results.set_placeholder(Some(&empty));
        let results_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .min_content_height(144)
            .child(&results)
            .build();
        widget.append(&results_scroll);
        widget.append(&gtk::Separator::new(Orientation::Horizontal));

        let signature = Self::detail_label(true);
        signature.add_css_class("aula-ajuda-assinatura");
        let module = Self::detail_label(true);
        module.add_css_class("dim-label");
        let summary = Self::detail_label(false);

        let example_heading = GtkBox::new(Orientation::Horizontal, 8);
        let title = Label::new(Some("Exemplo"));
        title.add_css_class("heading");
        title.set_xalign(0.0);
        title.set_hexpand(true);
        let copy = Button::with_label("Copiar");
        copy.add_css_class("flat");
        copy.set_tooltip_text(Some("Copiar exemplo"));
        example_heading.append(&title);
        example_heading.append(&copy);

        let example = Self::detail_label(true);
        example.add_css_class("aula-ajuda-exemplo");
        let example_box = GtkBox::new(Orientation::Vertical, 4);
        example_box.append(&example_heading);
        example_box.append(&example);

        let details = GtkBox::new(Orientation::Vertical, 10);
        details.add_css_class("aula-ajuda-detalhes");
        details.append(&signature);
        details.append(&module);
        details.append(&summary);
        details.append(&example_box);
        let detail_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vexpand(true)
            .child(&details)
            .build();
        widget.append(&detail_scroll);

        let panel = Rc::new(Self {
            widget,
            search,
            results,
            results_scroll,
            detail_scroll,
            details,
            signature,
            module,
            summary,
            example_box,
            example,
            copy,
            entries: docs_agrupados().into_iter().map(EntryRef::new).collect(),
            return_focus: glib::WeakRef::new(),
        });
        panel.connect(close);
        panel
    }

    fn detail_label(code: bool) -> Label {
        let label = Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .max_width_chars(36)
            .selectable(true)
            .build();
        if code {
            label.add_css_class("monospace");
        }
        label
    }

    pub(crate) fn open(&self, previous_focus: Option<&Widget>) {
        if !self.widget.is_visible() {
            self.return_focus.set(previous_focus);
            if self.results.row_at_index(0).is_none() && self.search.text().is_empty() {
                self.filter();
            }
            self.widget.set_visible(true);
        }
        self.search.grab_focus();
        self.search.select_region(0, -1);
    }

    fn close(&self) {
        self.widget.set_visible(false);
        if let Some(previous) = self.return_focus.upgrade() {
            previous.grab_focus();
        }
        self.return_focus.set(None);
    }

    fn connect(self: &Rc<Self>, close: Button) {
        let panel = Rc::downgrade(self);
        self.search.connect_changed(move |_| {
            if let Some(panel) = panel.upgrade() {
                panel.filter();
            }
        });
        let panel = Rc::downgrade(self);
        self.results.connect_row_selected(move |_, row| {
            if let Some(panel) = panel.upgrade() {
                panel.show_details(row.and_then(|row| lookup_alvo(&row.widget_name())));
            }
        });
        let panel = Rc::downgrade(self);
        self.copy.connect_clicked(move |button| {
            if let Some(panel) = panel.upgrade() {
                button.clipboard().set_text(&panel.example.text());
            }
        });
        let panel = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(panel) = panel.upgrade() {
                panel.close();
            }
        });
        let keys = gtk::ShortcutController::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let panel = Rc::downgrade(self);
        crate::add_shortcut_if(&keys, "Escape", move || {
            if let Some(panel) = panel.upgrade() {
                panel.close();
            }
            true
        });
        self.widget.add_controller(keys);

        let keys = gtk::ShortcutController::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        for (key, step) in [("Up", -1), ("Down", 1)] {
            let panel = Rc::downgrade(self);
            crate::add_shortcut_if(&keys, key, move || {
                if let Some(panel) = panel.upgrade() {
                    panel.move_selection(step);
                }
                true
            });
        }
        self.search.add_controller(keys);
    }

    fn filter(&self) {
        let query = sem_marca(self.search.text().trim());
        let mut matches: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| entry.rank(&query).map(|rank| (rank, entry)))
            .collect();
        matches.sort_by_key(|(rank, _)| *rank);
        while let Some(row) = self.results.row_at_index(0) {
            self.results.remove(&row);
        }
        for (_, entry) in matches {
            let name = Label::builder()
                .label(&entry.doc.name)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .hexpand(true)
                .build();
            name.add_css_class("monospace");
            let origin = Label::new(Some(entry.doc.module.as_deref().unwrap_or("Núcleo")));
            origin.add_css_class("dim-label");
            let item = GtkBox::new(Orientation::Horizontal, 8);
            item.append(&name);
            item.append(&origin);
            let row = ListBoxRow::builder().child(&item).build();
            row.set_widget_name(&entry.key);
            self.results.append(&row);
        }
        let first = self.results.row_at_index(0);
        self.results.select_row(first.as_ref());
        self.results_scroll.vadjustment().set_value(0.0);
        if first.is_none() {
            self.show_details(None);
        }
    }

    fn move_selection(&self, step: i32) {
        let index = self.results.selected_row().map_or(-1, |row| row.index());
        if let Some(row) = self.results.row_at_index(index + step) {
            self.results.select_row(Some(&row));
            if let Some(bounds) = row.compute_bounds(&self.results) {
                let y = f64::from(bounds.y());
                self.results_scroll
                    .vadjustment()
                    .clamp_page(y, y + f64::from(bounds.height()));
            }
        }
    }

    fn show_details(&self, doc: Option<&BuiltinDoc>) {
        self.details.set_visible(doc.is_some());
        let Some(doc) = doc else { return };
        let signature = if doc.signatures.is_empty() {
            doc.name.clone()
        } else {
            doc.signatures.join("\n")
        };
        self.signature.set_text(&signature);
        if let Some(module) = &doc.module {
            self.module.set_text(&format!("importe \"{module}\""));
        } else {
            self.module.set_text("Núcleo");
        }
        self.summary.set_text(&doc.summary);
        self.summary.set_visible(!doc.summary.is_empty());
        self.example.set_text(&doc.example);
        self.example_box.set_visible(!doc.example.is_empty());
        self.detail_scroll.vadjustment().set_value(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for_layout(done: impl Fn() -> bool) {
        let context = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "layout timed out");
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn search_matches_names_aliases_and_accented_topics() {
        let entries: Vec<_> = docs_agrupados().into_iter().map(EntryRef::new).collect();
        let rank =
            |key: &str, query: &str| entries.iter().find(|e| e.key == key).unwrap().rank(query);
        assert_eq!(rank("crono::data", "data"), Some(0));
        assert!(rank("crono::agora", "data").is_some());
        assert_eq!(rank("mat::seno", "mat::sen"), Some(0));
        assert!(rank("escreva", "saida nucleo").is_some());
        assert_eq!(rank("escreva", "nomeinexistente"), None);
    }

    #[test]
    fn reference_stays_inside_the_editor_and_updates_with_the_search() {
        crate::gtk_test::run(|| {
            let app = gtk::Application::builder()
                .application_id("dev.expressa.aula.tests.ajuda")
                .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
                .build();
            app.register(None::<&gtk::gio::Cancellable>).unwrap();
            let ui = crate::build_ui_state(&app, false);
            let window = ui.borrow().window.clone();
            let panel = ui.borrow().ajuda.clone();
            window.present();
            let initial_focus = gtk::prelude::GtkWindowExt::focus(&window);

            assert!(!panel.widget.is_visible());
            crate::open_ajuda(&ui);
            assert_eq!(panel.widget.root(), window.root());
            assert!(panel.widget.is_visible());
            let focus = gtk::prelude::GtkWindowExt::focus(&window).unwrap();
            assert!(
                focus == panel.search.clone().upcast::<Widget>()
                    || focus.is_ancestor(&panel.search)
            );
            let split = panel.widget.parent().and_downcast::<Paned>().unwrap();
            let editor = split.start_child().unwrap();
            wait_for_layout(|| {
                split.is_position_set() && (320..=340).contains(&panel.widget.width())
            });
            let initial_width = panel.widget.width();
            split.set_position(split.position() + 54);
            wait_for_layout(|| panel.widget.width() < initial_width);
            split.set_position(split.position() - 108);
            wait_for_layout(|| panel.widget.width() > initial_width);

            panel.search.set_text("matriz::zeros");
            assert_eq!(
                panel.results.selected_row().unwrap().widget_name(),
                "matriz::zeros"
            );
            assert!(panel.signature.text().starts_with("zeros("));
            assert_eq!(panel.module.text(), "importe \"matriz\"");
            assert!(panel.summary.is_visible());
            assert_eq!(panel.example.text(), "zeros(2, 3)");
            assert!(panel.example_box.is_visible());
            panel.copy.emit_clicked();
            let clipboard = panel.copy.clipboard();
            let copied = glib::MainContext::default()
                .block_on(clipboard.read_text_future())
                .unwrap()
                .unwrap();
            assert_eq!(copied, "zeros(2, 3)");

            panel.search.set_text("nomeinexistente");
            assert!(panel.results.selected_row().is_none());
            assert!(!panel.details.is_visible());
            panel.search.set_text("crono");
            let first = panel.results.selected_row().unwrap();
            panel.move_selection(1);
            assert_eq!(
                panel.results.selected_row().unwrap().index(),
                first.index() + 1
            );

            let resized_width = panel.widget.width();
            let editor_width = editor.width();
            panel.close();
            assert!(!panel.widget.is_visible());
            assert_eq!(gtk::prelude::GtkWindowExt::focus(&window), initial_focus);
            wait_for_layout(|| editor.width() > editor_width);
            crate::open_ajuda(&ui);
            wait_for_layout(|| panel.widget.is_mapped() && panel.widget.width() == resized_width);
            window.destroy();
        });
    }
}
