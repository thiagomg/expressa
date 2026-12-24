//! Searchable native reference alongside the code. Contextual F1 help lives in `assist`.

use gtk::subclass::prelude::*;
use std::cell::OnceCell;

use expressa::runtime::{BuiltinDoc, NATIVAS, docs_agrupados, lookup_alvo, tema_de};
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Box as GtkBox, Button, Label, ListBox, ListBoxRow, Orientation, Paned, ScrolledWindow,
    SearchEntry, TemplateChild, Widget, pango,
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

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/expressa/aula/ui/ajuda.ui")]
    pub struct PainelAjuda {
        #[template_child]
        pub(super) search: TemplateChild<SearchEntry>,
        #[template_child]
        pub(super) results: TemplateChild<ListBox>,
        #[template_child]
        pub(super) results_scroll: TemplateChild<ScrolledWindow>,
        #[template_child]
        pub(super) detail_scroll: TemplateChild<ScrolledWindow>,
        #[template_child]
        pub(super) details: TemplateChild<GtkBox>,
        #[template_child]
        pub(super) signature: TemplateChild<Label>,
        #[template_child]
        pub(super) module: TemplateChild<Label>,
        #[template_child]
        pub(super) summary: TemplateChild<Label>,
        #[template_child]
        pub(super) example_box: TemplateChild<GtkBox>,
        #[template_child]
        pub(super) example: TemplateChild<Label>,
        #[template_child]
        pub(super) copy: TemplateChild<Button>,
        #[template_child]
        pub(super) close_help: TemplateChild<Button>,
        entries: OnceCell<Vec<EntryRef>>,
        pub(super) return_focus: glib::WeakRef<Widget>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PainelAjuda {
        const NAME: &'static str = "ExpressaPainelAjuda";
        type Type = super::PainelAjuda;
        type ParentType = GtkBox;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PainelAjuda {
        fn constructed(&self) {
            self.parent_constructed();
            // Cambalache 1.0.3 drops accessibility properties on save.
            self.close_help
                .update_property(&[gtk::accessible::Property::Label("Fechar ajuda")]);
            self.search
                .update_property(&[gtk::accessible::Property::Label(
                    "Buscar funções ou módulos",
                )]);
            let keys = gtk::ShortcutController::new();
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            let panel = self.obj().downgrade();
            crate::add_shortcut_if(&keys, "Escape", move || {
                if let Some(panel) = panel.upgrade() {
                    panel.imp().close();
                }
                true
            });
            self.obj().add_controller(keys);

            let keys = gtk::ShortcutController::new();
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            for (key, step) in [("Up", -1), ("Down", 1)] {
                let panel = self.obj().downgrade();
                crate::add_shortcut_if(&keys, key, move || {
                    if let Some(panel) = panel.upgrade() {
                        panel.imp().move_selection(step);
                    }
                    true
                });
            }
            self.search.add_controller(keys);
        }

        fn dispose(&self) {
            self.dispose_template();
        }
    }

    impl WidgetImpl for PainelAjuda {}
    impl BoxImpl for PainelAjuda {}

    #[gtk::template_callbacks]
    impl PainelAjuda {
        #[template_callback]
        fn on_map(&self) {
            self.obj().add_tick_callback(|widget, _| {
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
        }

        #[template_callback]
        fn select_result(&self, row: Option<&ListBoxRow>) {
            self.show_details(row.and_then(|row| lookup_alvo(&row.widget_name())));
        }

        #[template_callback]
        fn copy_example(&self) {
            self.copy.clipboard().set_text(&self.example.text());
        }

        #[template_callback]
        fn close(&self) {
            self.obj().set_visible(false);
            if let Some(previous) = self.return_focus.upgrade() {
                previous.grab_focus();
            }
            self.return_focus.set(None);
        }

        #[template_callback]
        pub(super) fn filter(&self) {
            let query = sem_marca(self.search.text().trim());
            let mut matches: Vec<_> = self
                .entries
                .get_or_init(|| docs_agrupados().into_iter().map(EntryRef::new).collect())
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

        pub(super) fn move_selection(&self, step: i32) {
            let index = self.results.selected_row().map_or(-1, |row| row.index());
            if let Some(row) = self.results.row_at_index(index + step) {
                self.results.select_row(Some(&row));
                if let Some(bounds) = row.compute_bounds(&*self.results) {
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
}

glib::wrapper! {
    pub struct PainelAjuda(ObjectSubclass<imp::PainelAjuda>)
        @extends GtkBox, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl PainelAjuda {
    pub(crate) fn new() -> Self {
        crate::recursos::registrar();
        glib::Object::new()
    }

    pub(crate) fn open(&self, previous_focus: Option<&Widget>) {
        let panel = self.imp();
        if !self.is_visible() {
            panel.return_focus.set(previous_focus);
            if panel.results.row_at_index(0).is_none() && panel.search.text().is_empty() {
                panel.filter();
            }
            self.set_visible(true);
        }
        panel.search.grab_focus();
        panel.search.select_region(0, -1);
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
    fn template_and_shortcuts_release_the_panel() {
        crate::gtk_test::run(|| {
            let panel = PainelAjuda::new();
            let search = panel.imp().search.downgrade();
            let weak = panel.downgrade();
            drop(panel);
            assert!(weak.upgrade().is_none());
            assert!(search.upgrade().is_none());
        });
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
            let widget = ui.borrow().ajuda.clone();
            let panel = widget.imp();
            window.present();
            let initial_focus = gtk::prelude::GtkWindowExt::focus(&window);

            assert!(!widget.is_visible());
            crate::open_ajuda(&ui);
            assert_eq!(widget.root(), window.root());
            assert!(widget.is_visible());
            let focus = gtk::prelude::GtkWindowExt::focus(&window).unwrap();
            assert!(
                focus == panel.search.get().upcast::<Widget>() || focus.is_ancestor(&*panel.search)
            );
            let split = widget.parent().and_downcast::<Paned>().unwrap();
            let editor = split.start_child().unwrap();
            wait_for_layout(|| split.is_position_set() && (320..=340).contains(&widget.width()));
            let initial_width = widget.width();
            split.set_position(split.position() + 54);
            wait_for_layout(|| widget.width() < initial_width);
            split.set_position(split.position() - 108);
            wait_for_layout(|| widget.width() > initial_width);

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

            let resized_width = widget.width();
            let editor_width = editor.width();
            panel.close_help.emit_clicked();
            assert!(!widget.is_visible());
            assert_eq!(gtk::prelude::GtkWindowExt::focus(&window), initial_focus);
            wait_for_layout(|| editor.width() > editor_width);
            crate::open_ajuda(&ui);
            wait_for_layout(|| widget.is_mapped() && widget.width() == resized_width);
            window.destroy();
        });
    }
}
