#![cfg_attr(windows, windows_subsystem = "windows")]

mod code_view;
mod destaque;
mod format;
mod leitura;
mod markdown;
mod pesquisa;
#[path = "../../tema.rs"]
mod tema;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::gio::prelude::FileExt;

use gtk::gdk;
use gtk::pango;
use gtk::prelude::*;
use gtk::{
    ApplicationWindow, Box as GtkBox, CssProvider, Label, ListBox, ListBoxRow, Orientation, Paned,
    PolicyType, ScrolledWindow, SelectionMode, TextBuffer, TextTag, TextTagTable, TextView,
};

use code_view::{CODE_BLOCK_TAG, CodeView, TABLE_SOURCE_TAG};
use destaque::Destaque;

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
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &adw::Application) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn expressa_icone_tutorial(png: *const u8, len: usize);
        }
        let logo = include_bytes!("../../../res/expressa-2.png");
        // SAFETY: GTK activates on the AppKit main thread and the PNG is static.
        unsafe { expressa_icone_tutorial(logo.as_ptr(), logo.len()) };
    }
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
    let tabela = TextTagTable::new();
    install_tags(&tabela);
    let destaque = Rc::new(Destaque::new(tabela));
    acompanhar_tema(app, destaque.clone(), tema::caminho());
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
        let (page, indice) = book_page(&src, abrir, Rc::clone(&destaque));
        page.set_hexpand(true);
        page.set_vexpand(true);
        let lab = Label::new(Some(title));
        tabs.append_page(&page, Some(&lab));
        navegacao.borrow_mut().push(indice);
    }
    pesquisa::instalar(&win, &outer, &tabs, Rc::clone(&navegacao));
    outer.append(&tabs);
    win.set_child(Some(&outer));
    leitura::instalar(&win, &tabs, navegacao);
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
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let raiz = raiz.canonicalize().unwrap_or(raiz);
    let dev = raiz.join("docs/tutoriais");
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for cand in candidatos_do_executavel(dir) {
            if cand.join("basico.md").is_file() {
                return Some(cand);
            }
        }
        if dir.starts_with(&raiz) && dev.join("basico.md").is_file() {
            return Some(dev);
        }
    }
    let share = PathBuf::from("/usr/share/expressa/docs/tutoriais");
    if share.join("basico.md").is_file() {
        return Some(share);
    }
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
    vista: gtk::glib::WeakRef<CodeView>,
    capitulos: Rc<Vec<markdown::Chapter>>,
    blocos: Rc<Vec<markdown::Block>>,
}

impl Navegacao {
    fn selecionar(&self, ancora: &str) {
        let Some(indice) = self.capitulos.iter().position(|c| c.ancora() == ancora) else {
            return;
        };
        self.selecionar_capitulo(indice);
    }

    fn selecionar_capitulo(&self, indice: usize) {
        if let Some(lista) = self.lista.upgrade()
            && let Some(linha) = lista.row_at_index(indice as i32)
        {
            lista.select_row(Some(&linha));
            let linha = linha.downgrade();
            lista.add_tick_callback(move |lista, _| {
                use gtk::glib::ControlFlow::{Break, Continue};
                let Some(linha) = linha.upgrade() else {
                    return Break;
                };
                if lista.selected_row().as_ref() != Some(&linha) {
                    return Break;
                }
                if linha.height() <= 0 {
                    return Continue;
                }
                if let (Some(ajuste), Some(area)) =
                    (lista.adjustment(), linha.compute_bounds(lista))
                {
                    ajuste.clamp_page(f64::from(area.y()), f64::from(area.y() + area.height()));
                }
                Break
            });
        }
    }

    fn blocos_do_capitulo(&self, indice: usize) -> &[markdown::Block] {
        let faixa = markdown::chapter_span(&self.capitulos, indice, self.blocos.len());
        &self.blocos[faixa]
    }
}

fn book_page(
    src: &str,
    abrir: Rc<dyn Fn(&str, &gtk::Widget)>,
    destaque: Rc<Destaque>,
) -> (Paned, Navegacao) {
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
    list.set_adjustment(Some(&list_scroll.vadjustment()));

    let buffer = TextBuffer::new(Some(&destaque.tabela));
    buffer.create_mark(Some("posicao-leitura"), &buffer.start_iter(), true);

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
    let links = Rc::new(RefCell::new(Vec::<format::Link>::new()));
    let mostrado = Rc::new(Cell::new(None));
    let show = {
        let buffer = buffer.clone();
        let blocks = Rc::clone(&blocks);
        let chapters = Rc::clone(&chapters);
        let links = Rc::clone(&links);
        let mostrado = Rc::clone(&mostrado);
        let view = view.downgrade();
        let abrir = Rc::clone(&abrir);
        move |i: usize| {
            if mostrado.get() == Some(i) {
                return;
            }
            mostrado.set(Some(i));
            let span = markdown::chapter_span(&chapters, i, blocks.len());
            let texto = format::capitulo(&blocks[span]);
            buffer.set_text(&texto.texto);
            for (tag, intervalo) in texto.estilos {
                buffer.apply_tag_by_name(
                    tag,
                    &buffer.iter_at_offset(intervalo.start),
                    &buffer.iter_at_offset(intervalo.end),
                );
            }
            destaque.aplicar(&buffer, &texto.codigo_expressa);
            *links.borrow_mut() = texto.links;
            if let Some(view) = view.upgrade() {
                view.exibir_tabelas(texto.linhas_tabela, &abrir);
                view.rolar_para(&buffer.start_iter(), 0.0);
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
                .find(|link| link.intervalo.contains(&off))
                .map(|link| link.destino.clone());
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
            vista: view.downgrade(),
            capitulos: chapters,
            blocos: blocks,
        },
    )
}

fn install_tags(tabela: &TextTagTable) {
    let tag = |name: &str, apply: fn(&TextTag)| {
        let t = TextTag::new(Some(name));
        apply(&t);
        tabela.add(&t);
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
    });
    tag(CODE_BLOCK_TAG, |t| {
        t.set_family(Some("monospace"));
        t.set_scale(0.95);
        t.set_left_margin(30);
        t.set_right_margin(30);
    });
    tag("bold", |t| t.set_weight(700));
    tag("italic", |t| t.set_style(pango::Style::Italic));
    tag("list", |t| {
        t.set_left_margin(48);
        t.set_indent(-28);
        let mut tabs = pango::TabArray::new(1, true);
        tabs.set_tab(0, pango::TabAlign::Left, 28);
        t.set_tabs(Some(&tabs));
    });
    tag(TABLE_SOURCE_TAG, |t| t.set_invisible(true));
    tag("quote", |t| {
        t.set_style(pango::Style::Italic);
        t.set_left_margin(18);
        t.set_pixels_above_lines(6);
        t.set_pixels_below_lines(6);
    });
    tag("link", |t| {
        t.set_underline(pango::Underline::Single);
    });
    tag("hr", |t| {
        t.set_pixels_above_lines(8);
        t.set_pixels_below_lines(8);
    });
}

fn acompanhar_tema(app: &adw::Application, destaque: Rc<Destaque>, caminho: PathBuf) {
    use gtk::gio;
    let pasta = caminho.parent().unwrap().to_owned();
    let arquivo = gio::File::for_path(&caminho);
    let atual = Cell::new(None);
    let atualizar = move || {
        let escuro = match std::fs::read_to_string(&caminho) {
            Ok(texto) => tema::escuro(&texto),
            Err(_) if atual.get().is_some() => return,
            Err(_) => false,
        };
        if atual.replace(Some(escuro)) == Some(escuro) {
            return;
        }
        tema::aplicar(escuro);
        if let Some(tag) = destaque.tabela.lookup("code") {
            tag.set_background(Some(if escuro { "#414147" } else { "#ececec" }));
        }
        if let Some(tag) = destaque.tabela.lookup("link") {
            tag.set_foreground(Some(if escuro { "#99c1f1" } else { "#1a5fb4" }));
        }
        destaque.tema(escuro);
    };
    // A IDE substitui o arquivo ao salvar. Observe a pasta para acompanhar as trocas.
    let _ = std::fs::create_dir_all(&pasta);
    let monitor = gio::File::for_path(pasta)
        .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE);
    atualizar();
    if let Ok(monitor) = monitor {
        monitor.connect_changed(move |_, origem, destino, _| {
            if origem.equal(&arquivo) || destino.is_some_and(|d| d.equal(&arquivo)) {
                atualizar();
            }
        });
        app.connect_shutdown(move |_| {
            monitor.cancel();
        });
    }
}

fn install_css() {
    let css = CssProvider::new();
    css.load_from_data(
        r#"
textview.tutorial-body,
textview.tutorial-body text {
    font-size: 12pt;
    background: @view_bg_color;
    color: @view_fg_color;
}
.tutorial-table-row {
    border-left: 1px solid alpha(@view_fg_color, 0.2);
}
.tutorial-table-header {
    border-top: 1px solid alpha(@view_fg_color, 0.2);
}
.tutorial-table-cell {
    padding: 5px 8px;
    border-right: 1px solid alpha(@view_fg_color, 0.2);
    border-bottom: 1px solid alpha(@view_fg_color, 0.2);
    background: @view_bg_color;
}
.tutorial-table-even > .tutorial-table-cell {
    background: alpha(@view_fg_color, 0.04);
}
.tutorial-table-header > .tutorial-table-cell {
    background: alpha(@view_fg_color, 0.10);
    font-weight: bold;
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

#[cfg(test)]
mod tests {
    #[test]
    fn acompanha_substituicoes_de_tema() {
        if adw::init().is_err() {
            return;
        }
        let app = adw::Application::builder().build();
        let pasta = std::env::temp_dir().join(format!("expressa-tema-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let prefs = pasta.join("prefs");
        std::fs::write(&prefs, "tema=claro").unwrap();
        let tabela = TextTagTable::new();
        install_tags(&tabela);
        let destaque = Rc::new(Destaque::new(tabela.clone()));
        acompanhar_tema(&app, destaque.clone(), prefs.clone());
        let buffer = TextBuffer::new(Some(&tabela));
        buffer.set_text("\"texto\"");
        destaque.aplicar(&buffer, &[0..7]);
        let cor = || {
            buffer
                .iter_at_offset(1)
                .tags()
                .into_iter()
                .find(TextTagExt::is_foreground_set)
                .unwrap()
                .foreground_rgba()
        };
        let claro = cor();
        let manager = adw::StyleManager::default();
        assert!(!manager.is_dark());
        let bloco = tabela.lookup(CODE_BLOCK_TAG).unwrap();
        let esquemas = sourceview5::StyleSchemeManager::new();
        esquemas.prepend_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/res/styles"));
        let fundo_editor = |id: &str| {
            let texto = esquemas.scheme(id).unwrap().style("text").unwrap();
            gdk::RGBA::parse(texto.background().unwrap()).unwrap()
        };
        let fundo_claro = fundo_editor("expressa-aula");
        let fundo_escuro = fundo_editor("expressa-aula-dark");
        assert_ne!(fundo_claro, fundo_escuro);
        assert_eq!(bloco.background_rgba(), Some(fundo_claro));
        for (valor, escuro) in [("escuro", true), ("claro", false)] {
            let novo = pasta.join("novo");
            std::fs::write(&novo, format!("tema={valor}")).unwrap();
            std::fs::rename(novo, &prefs).unwrap();
            let inicio = std::time::Instant::now();
            while manager.is_dark() != escuro && inicio.elapsed().as_secs() < 3 {
                gtk::glib::MainContext::default().iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(manager.is_dark(), escuro);
            assert_eq!(cor() != claro, escuro);
            let esperado = if escuro { fundo_escuro } else { fundo_claro };
            assert_eq!(bloco.background_rgba(), Some(esperado));
        }
        std::fs::remove_file(prefs).unwrap();
        std::fs::remove_dir(pasta).unwrap();
    }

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
