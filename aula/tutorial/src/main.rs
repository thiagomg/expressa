#![cfg_attr(windows, windows_subsystem = "windows")]

mod code_view;
mod markdown;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::gio::prelude::FileExt;

use gtk::gdk;
use gtk::pango;
use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, CssProvider, Label, ListBox, ListBoxRow,
    Orientation, Paned, PolicyType, ScrolledWindow, SelectionMode, TextBuffer, TextTag, TextView,
};

use code_view::{CODE_BLOCK_TAG, CodeView};
use markdown::{Block, Inline};

const APP_ID: &str = "dev.expressa.tutorial";
const LIVROS: [(&str, &str, &str); 3] = [
    (
        "Básico",
        "basico.md",
        include_str!("../../../docs/tutoriais/basico.md"),
    ),
    (
        "Avançado",
        "avancado.md",
        include_str!("../../../docs/tutoriais/avancado.md"),
    ),
    (
        "Manual",
        "../manual.md",
        include_str!("../../../docs/manual.md"),
    ),
];
const PAGINA_MANUAL: usize = 2;

fn main() {
    let app = Application::builder()
        .application_id(APP_ID)
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &Application) {
    install_css();
    let win = ApplicationWindow::builder()
        .application(app)
        .title("Tutoriais e manual — Expressa")
        .default_width(960)
        .default_height(640)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 0);
    outer.set_hexpand(true);
    outer.set_vexpand(true);
    let tabs = gtk::Notebook::new();
    tabs.set_hexpand(true);
    tabs.set_vexpand(true);
    let tutorial = tutorial_dir();
    let navegacao = Rc::new(RefCell::new(Vec::new()));
    for (origem, (title, path, embedded)) in LIVROS.into_iter().enumerate() {
        let src = load_text(tutorial.as_deref(), path, embedded);
        let abrir = {
            let tabs = tabs.downgrade();
            let tutorial = tutorial.clone();
            let navegacao = Rc::clone(&navegacao);
            Rc::new(move |href: &str, widget: &gtk::Widget| {
                if let Some(tabs) = tabs.upgrade() {
                    abrir_link(
                        href,
                        origem,
                        &tabs,
                        &navegacao.borrow(),
                        tutorial.as_deref(),
                        widget,
                    );
                }
            })
        };
        let (page, indice) = book_page(&src, abrir);
        page.set_hexpand(true);
        page.set_vexpand(true);
        let lab = Label::new(Some(title));
        tabs.append_page(&page, Some(&lab));
        navegacao.borrow_mut().push(indice);
    }
    outer.append(&tabs);
    win.set_child(Some(&outer));
    win.present();
}

fn load_text(dir: Option<&Path>, name: &str, embedded: &str) -> String {
    if let Some(dir) = dir {
        let path = dir.join(name);
        if let Ok(s) = std::fs::read_to_string(&path) {
            return s;
        }
    }
    embedded.to_string()
}

fn tutorial_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("EXPRESSA_TUTORIAL") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for cand in candidatos_do_executavel(dir) {
            if cand.join("basico.md").is_file() {
                return Some(cand);
            }
        }
    }
    let share = PathBuf::from("/usr/share/expressa/docs/tutoriais");
    if share.join("basico.md").is_file() {
        return Some(share);
    }
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/tutoriais");
    if dev.join("basico.md").is_file() {
        return Some(dev);
    }
    None
}

fn candidatos_do_executavel(dir: &Path) -> [PathBuf; 3] {
    [
        dir.join("docs/tutoriais"),
        dir.parent()
            .map(|pai| pai.join("share/expressa/docs/tutoriais"))
            .unwrap_or_default(),
        dir.parent()
            .map(|pai| pai.join("docs/tutoriais"))
            .unwrap_or_default(),
    ]
}

fn destino_do_link(href: &str, origem: usize) -> Destino<'_> {
    let caminho = href.split(['#', '?']).next().unwrap_or(href);
    if caminho.starts_with("http://") || caminho.starts_with("https://") {
        return Destino::Endereco(caminho);
    }
    let ancora = href.split_once('#').map(|(_, ancora)| ancora);
    let pagina = if caminho.is_empty() && ancora.is_some() {
        Some(origem)
    } else {
        let relativo = if origem == PAGINA_MANUAL {
            caminho
                .strip_prefix("tutoriais/")
                .or_else(|| (caminho == "manual.md").then_some(LIVROS[PAGINA_MANUAL].1))
        } else {
            Some(caminho)
        };
        LIVROS
            .iter()
            .position(|(_, path, _)| Some(*path) == relativo)
    };
    if let Some(pagina) = pagina {
        return Destino::Livro { pagina, ancora };
    }
    Destino::Arquivo(caminho)
}

enum Destino<'a> {
    Livro {
        pagina: usize,
        ancora: Option<&'a str>,
    },
    Endereco(&'a str),
    Arquivo(&'a str),
}

fn abrir_link(
    href: &str,
    origem: usize,
    tabs: &gtk::Notebook,
    navegacao: &[Navegacao],
    tutorial: Option<&Path>,
    widget: &gtk::Widget,
) {
    match destino_do_link(href, origem) {
        Destino::Livro { pagina, ancora } => {
            tabs.set_current_page(Some(pagina as u32));
            if let Some(ancora) = ancora {
                navegacao[pagina].selecionar(ancora);
            }
        }
        Destino::Endereco(uri) => {
            let pai = widget
                .root()
                .and_then(|raiz| raiz.downcast::<gtk::Window>().ok());
            gtk::show_uri(pai.as_ref(), uri, 0);
        }
        Destino::Arquivo(rel) => {
            let Some(base) = tutorial else {
                avisar(
                    widget,
                    "não achei a pasta dos tutoriais para abrir o arquivo",
                );
                return;
            };
            let pasta = Path::new(LIVROS[origem].1)
                .parent()
                .unwrap_or(Path::new(""));
            let alvo = base.join(pasta).join(rel);
            if !alvo.is_file() {
                avisar(widget, &format!("não achei o arquivo `{rel}`"));
                return;
            }
            let uri = gtk::gio::File::for_path(&alvo).uri();
            let pai = widget
                .root()
                .and_then(|raiz| raiz.downcast::<gtk::Window>().ok());
            gtk::show_uri(pai.as_ref(), uri.as_str(), 0);
        }
    }
}

fn avisar(widget: &gtk::Widget, texto: &str) {
    let pai = widget
        .root()
        .and_then(|raiz| raiz.downcast::<gtk::Window>().ok());
    let dialog = gtk::MessageDialog::new(
        pai.as_ref(),
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Info,
        gtk::ButtonsType::Close,
        texto,
    );
    dialog.connect_response(|dialog, _| dialog.close());
    dialog.present();
}

struct Navegacao {
    lista: gtk::glib::WeakRef<ListBox>,
    capitulos: Rc<Vec<markdown::Chapter>>,
}

impl Navegacao {
    fn selecionar(&self, ancora: &str) {
        let Some(indice) = self.capitulos.iter().position(|c| c.ancora() == ancora) else {
            return;
        };
        if let Some(lista) = self.lista.upgrade()
            && let Some(linha) = lista.row_at_index(indice as i32)
        {
            lista.select_row(Some(&linha));
        }
    }
}

fn book_page(src: &str, abrir: Rc<dyn Fn(&str, &gtk::Widget)>) -> (Paned, Navegacao) {
    let blocks = Rc::new(markdown::parse(src));
    let chapters = markdown::chapters(&blocks);

    let list = ListBox::new();
    list.set_selection_mode(SelectionMode::Single);
    list.set_activate_on_single_click(false);
    list.add_css_class("navigation-sidebar");
    list.set_vexpand(true);
    for ch in chapters.iter() {
        let lab = Label::new(Some(&ch.title));
        lab.set_xalign(0.0);
        lab.set_wrap(true);
        lab.set_wrap_mode(pango::WrapMode::WordChar);
        let row = ListBoxRow::new();
        row.set_child(Some(&lab));
        list.append(&row);
    }

    let list_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .min_content_width(220)
        .vexpand(true)
        .child(&list)
        .build();

    let buffer = TextBuffer::new(None);
    install_tags(&buffer);

    let view: CodeView = gtk::glib::Object::builder()
        .property("buffer", &buffer)
        .build();
    view.set_editable(false);
    view.set_cursor_visible(false);
    view.set_wrap_mode(gtk::WrapMode::WordChar);
    view.set_left_margin(18);
    view.set_right_margin(18);
    view.set_top_margin(14);
    view.set_bottom_margin(24);
    view.set_hexpand(true);
    view.set_vexpand(true);
    view.add_css_class("tutorial-body");
    let body = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .vexpand(true)
        .hexpand(true)
        .child(&view)
        .build();

    let chapters = Rc::new(chapters);
    let links: Rc<RefCell<Vec<(i32, i32, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let mostrado = Rc::new(Cell::new(None));
    let show = {
        let buffer = buffer.clone();
        let blocks = Rc::clone(&blocks);
        let chapters = Rc::clone(&chapters);
        let links = Rc::clone(&links);
        let mostrado = Rc::clone(&mostrado);
        let view = view.downgrade();
        move |i: usize| {
            if mostrado.get() == Some(i) {
                return;
            }
            mostrado.set(Some(i));
            let span = markdown::chapter_span(&chapters, i, blocks.len());
            let slice = if span.is_empty() {
                blocks.as_slice()
            } else {
                &blocks[span]
            };
            buffer.set_text("");
            let mut achados = Vec::new();
            fill_buffer(&buffer, slice, &mut achados);
            *links.borrow_mut() = achados;
            if let Some(view) = view.upgrade() {
                view.scroll_to_iter(&mut buffer.start_iter(), 0.0, true, 0.0, 0.0);
            }
        }
    };
    list.connect_row_selected({
        let show = show.clone();
        move |_, row| {
            let Some(row) = row else { return };
            let i = row.index();
            if i >= 0 {
                show(i as usize);
            }
        }
    });
    show(0);
    if let Some(row) = list.row_at_index(0) {
        list.select_row(Some(&row));
    }

    let clique = gtk::GestureClick::new();
    clique.set_button(1);
    clique.connect_pressed({
        let links = Rc::clone(&links);
        let abrir = Rc::clone(&abrir);
        move |gesto, _, x, y| {
            let Some(widget) = gesto.widget() else {
                return;
            };
            let Some(view) = widget.downcast_ref::<TextView>().cloned() else {
                return;
            };
            let (x, y) =
                view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
            let Some(iter) = view.iter_at_location(x, y) else {
                return;
            };
            let off = iter.offset();
            let href = links
                .borrow()
                .iter()
                .find(|(inicio, fim, _)| off >= *inicio && off < *fim)
                .map(|(_, _, href)| href.clone());
            if let Some(href) = href {
                gesto.set_state(gtk::EventSequenceState::Claimed);
                abrir(&href, view.upcast_ref());
            }
        }
    });
    view.add_controller(clique);

    let paned = Paned::new(Orientation::Horizontal);
    paned.set_hexpand(true);
    paned.set_vexpand(true);
    paned.set_start_child(Some(&list_scroll));
    paned.set_end_child(Some(&body));
    paned.set_resize_start_child(false);
    paned.set_shrink_start_child(true);
    paned.set_resize_end_child(true);
    paned.set_position(260);
    (
        paned,
        Navegacao {
            lista: list.downgrade(),
            capitulos: chapters,
        },
    )
}

fn install_tags(buffer: &TextBuffer) {
    let tag = |name: &str, apply: fn(&TextTag)| {
        let t = TextTag::new(Some(name));
        apply(&t);
        buffer.tag_table().add(&t);
    };
    tag("h1", |t| {
        t.set_weight(700);
        t.set_scale(1.6);
        t.set_pixels_above_lines(16);
        t.set_pixels_below_lines(8);
    });
    tag("h2", |t| {
        t.set_weight(700);
        t.set_scale(1.25);
        t.set_pixels_above_lines(14);
        t.set_pixels_below_lines(6);
    });
    tag("h3", |t| {
        t.set_weight(600);
        t.set_scale(1.1);
        t.set_pixels_above_lines(10);
        t.set_pixels_below_lines(4);
    });
    tag("code", |t| {
        t.set_family(Some("monospace"));
        t.set_scale(0.95);
        t.set_background(Some("#ececec"));
    });
    tag(CODE_BLOCK_TAG, |t| {
        t.set_family(Some("monospace"));
        t.set_scale(0.95);
        t.set_left_margin(30);
        t.set_right_margin(30);
    });
    tag("bold", |t| t.set_weight(700));
    tag("quote", |t| {
        t.set_style(pango::Style::Italic);
        t.set_left_margin(18);
        t.set_pixels_above_lines(6);
        t.set_pixels_below_lines(6);
    });
    tag("link", |t| {
        t.set_underline(pango::Underline::Single);
        t.set_foreground(Some("#1a5fb4"));
    });
    tag("hr", |t| {
        t.set_pixels_above_lines(8);
        t.set_pixels_below_lines(8);
    });
}

fn fill_buffer(buffer: &TextBuffer, blocks: &[Block], links: &mut Vec<(i32, i32, String)>) {
    for block in blocks {
        match block {
            Block::Heading { level, text } => {
                let tag = match level {
                    1 => "h1",
                    2 => "h2",
                    _ => "h3",
                };
                let start = buffer.end_iter().offset();
                insert_inlines(buffer, &markdown::inlines(text), links);
                buffer.apply_tag_by_name(tag, &buffer.iter_at_offset(start), &buffer.end_iter());
                buffer.insert(&mut buffer.end_iter(), "\n");
            }
            Block::Paragraph(xs) => {
                insert_inlines(buffer, xs, links);
                buffer.insert(&mut buffer.end_iter(), "\n\n");
            }
            Block::Quote(xs) => {
                let start = buffer.end_iter().offset();
                insert_inlines(buffer, xs, links);
                let a = buffer.iter_at_offset(start);
                let b = buffer.end_iter();
                buffer.apply_tag_by_name("quote", &a, &b);
                buffer.insert(&mut buffer.end_iter(), "\n\n");
            }
            Block::Code { text, .. } => {
                let start = buffer.end_iter().offset();
                buffer.insert(&mut buffer.end_iter(), text);
                buffer.insert(&mut buffer.end_iter(), "\n");
                let a = buffer.iter_at_offset(start);
                let b = buffer.end_iter();
                buffer.apply_tag_by_name(CODE_BLOCK_TAG, &a, &b);
                buffer.insert(&mut buffer.end_iter(), "\n");
            }
            Block::List(items) => {
                for it in items {
                    buffer.insert(&mut buffer.end_iter(), "• ");
                    insert_inlines(buffer, it, links);
                    buffer.insert(&mut buffer.end_iter(), "\n");
                }
                buffer.insert(&mut buffer.end_iter(), "\n");
            }
            Block::Table { headers, rows } => {
                let mut insert_row = |cols: &[Vec<Inline>], header| {
                    let start = buffer.end_iter().offset();
                    for (i, cell) in cols.iter().enumerate() {
                        if i > 0 {
                            buffer.insert(&mut buffer.end_iter(), "  ·  ");
                        }
                        insert_inlines(buffer, cell, links);
                    }
                    if header {
                        buffer.apply_tag_by_name(
                            "bold",
                            &buffer.iter_at_offset(start),
                            &buffer.end_iter(),
                        );
                    }
                    buffer.insert(&mut buffer.end_iter(), "\n");
                };
                insert_row(headers, true);
                for row in rows {
                    insert_row(row, false);
                }
                buffer.insert(&mut buffer.end_iter(), "\n");
            }
            Block::Hr => {
                insert_tagged(buffer, "────────", "hr");
                buffer.insert(&mut buffer.end_iter(), "\n\n");
            }
        }
    }
}

fn insert_tagged(buffer: &TextBuffer, text: &str, tag: &str) {
    let start = buffer.end_iter().offset();
    buffer.insert(&mut buffer.end_iter(), text);
    let a = buffer.iter_at_offset(start);
    let b = buffer.end_iter();
    buffer.apply_tag_by_name(tag, &a, &b);
}

fn insert_inlines(buffer: &TextBuffer, xs: &[Inline], links: &mut Vec<(i32, i32, String)>) {
    for x in xs {
        match x {
            Inline::Text(s) => buffer.insert(&mut buffer.end_iter(), s),
            Inline::Bold(s) => insert_tagged(buffer, s, "bold"),
            Inline::Code(s) => insert_tagged(buffer, s, "code"),
            Inline::Link { text, href } => {
                let inicio = buffer.end_iter().offset();
                insert_tagged(buffer, text, "link");
                let fim = buffer.end_iter().offset();
                if fim > inicio {
                    links.push((inicio, fim, href.clone()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidato_em_bin_sobe_para_share() {
        let c = candidatos_do_executavel(Path::new("/usr/bin"));
        assert_eq!(c[0], PathBuf::from("/usr/bin/docs/tutoriais"));
        assert_eq!(c[1], PathBuf::from("/usr/share/expressa/docs/tutoriais"));
        assert_eq!(c[2], PathBuf::from("/usr/docs/tutoriais"));
    }

    #[test]
    fn destino_separa_livro_endereco_e_arquivo() {
        assert!(matches!(
            destino_do_link("basico.md", 1),
            Destino::Livro {
                pagina: 0,
                ancora: None
            }
        ));
        assert!(matches!(
            destino_do_link("avancado.md#fim", 0),
            Destino::Livro {
                pagina: 1,
                ancora: Some("fim")
            }
        ));
        assert!(matches!(
            destino_do_link("https://exemplo.test/a?q=1", 0),
            Destino::Endereco("https://exemplo.test/a")
        ));
        assert!(matches!(
            destino_do_link("../manual.md", 0),
            Destino::Livro {
                pagina: PAGINA_MANUAL,
                ancora: None
            }
        ));
        assert!(matches!(
            destino_do_link("tutoriais/basico.md", PAGINA_MANUAL),
            Destino::Livro {
                pagina: 0,
                ancora: None
            }
        ));
        assert!(matches!(
            destino_do_link("#erros", PAGINA_MANUAL),
            Destino::Livro {
                pagina: PAGINA_MANUAL,
                ancora: Some("erros")
            }
        ));
        assert!(matches!(
            destino_do_link("pasta/basico.md", 0),
            Destino::Arquivo("pasta/basico.md")
        ));
    }
}

fn install_css() {
    let css = CssProvider::new();
    css.load_from_data(
        r#"
window {
    background: #fafafa;
    color: #222;
}
textview.tutorial-body,
textview.tutorial-body text {
    font-size: 12pt;
    background: #fafafa;
    color: #222;
}
        "#,
    );
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
