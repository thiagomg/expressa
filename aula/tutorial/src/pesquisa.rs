use std::cell::{OnceCell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gtk::gdk;

use gtk::glib;
use gtk::prelude::*;
use gtk::{
    ApplicationWindow, Box as GtkBox, Label, ListBox, Notebook, Orientation, PackType, PolicyType,
    ScrolledWindow, SearchBar, SearchEntry, TextBuffer, TextSearchFlags, ToggleButton,
};

use crate::{LIVROS, Navegacao, format};

const MOD_BUSCA: gdk::ModifierType = if cfg!(target_os = "macos") {
    gdk::ModifierType::META_MASK
} else {
    gdk::ModifierType::CONTROL_MASK
};

const LIMITE: usize = 80;

struct Secao {
    pagina: usize,
    capitulo: usize,
    intervalo: Range<i32>,
}

struct Resultado {
    pagina: usize,
    capitulo: usize,
    intervalo: Range<i32>,
    resumo: String,
}

struct Indice {
    texto: TextBuffer,
    secoes: Vec<Secao>,
}

impl Indice {
    fn novo(navegacao: &[Navegacao]) -> Self {
        let mut texto = String::new();
        let mut posicao = 0;
        let mut secoes = Vec::new();
        for (pagina, livro) in navegacao.iter().enumerate() {
            for capitulo in 0..livro.capitulos.len().max(1) {
                let trecho = format::capitulo(livro.blocos_do_capitulo(capitulo)).texto;
                let fim = posicao + trecho.chars().count() as i32;
                secoes.push(Secao {
                    pagina,
                    capitulo,
                    intervalo: posicao..fim,
                });
                texto.push_str(&trecho);
                posicao = fim;
            }
        }
        let buffer = TextBuffer::new(None);
        buffer.set_text(&texto);
        Self {
            texto: buffer,
            secoes,
        }
    }

    fn buscar(&self, consulta: &str) -> Vec<Resultado> {
        let mut resultados = Vec::new();
        for secao in &self.secoes {
            let opcoes = TextSearchFlags::CASE_INSENSITIVE | TextSearchFlags::TEXT_ONLY;
            let mut cursor = self.texto.iter_at_offset(secao.intervalo.start);
            let limite = self.texto.iter_at_offset(secao.intervalo.end);
            while let Some((inicio, fim)) = cursor.forward_search(consulta, opcoes, Some(&limite)) {
                let origem = secao.intervalo.start;
                resultados.push(Resultado {
                    pagina: secao.pagina,
                    capitulo: secao.capitulo,
                    intervalo: inicio.offset() - origem..fim.offset() - origem,
                    resumo: self.resumo(&secao.intervalo, inicio.offset(), fim.offset()),
                });
                if resultados.len() > LIMITE {
                    return resultados;
                }
                cursor = fim;
            }
        }
        resultados
    }

    fn resumo(&self, secao: &Range<i32>, inicio: i32, fim: i32) -> String {
        let mut comeco = self.texto.iter_at_offset(inicio);
        comeco.set_line_offset(0);
        let mut final_da_linha = self.texto.iter_at_offset(fim);
        if !final_da_linha.ends_line() {
            final_da_linha.forward_to_line_end();
        }

        let primeiro = comeco.offset().max(secao.start);
        let ultimo = final_da_linha.offset().min(secao.end);
        let de = (inicio - 32).max(primeiro);
        let ate = (de + 120).min(ultimo);
        let texto = self.texto.text(
            &self.texto.iter_at_offset(de),
            &self.texto.iter_at_offset(ate),
            false,
        );
        let trecho = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        let prefixo = if de > primeiro { "…" } else { "" };
        let sufixo = if ate < ultimo { "…" } else { "" };
        format!("{prefixo}{trecho}{sufixo}")
    }
}

pub fn instalar(
    janela: &ApplicationWindow,
    janela_conteudo: &GtkBox,
    abas: &Notebook,
    navegacao: Rc<RefCell<Vec<Navegacao>>>,
) {
    let botao = ToggleButton::builder()
        .icon_name("system-search-symbolic")
        .tooltip_text(format!(
            "Buscar ({})",
            gtk::accelerator_get_label(gdk::Key::f, MOD_BUSCA)
        ))
        .build();
    abas.set_action_widget(&botao, PackType::End);

    let campo = SearchEntry::builder()
        .placeholder_text("Buscar nos tutoriais e no manual")
        .hexpand(true)
        .build();
    let barra = SearchBar::builder()
        .child(&campo)
        .show_close_button(true)
        .build();
    barra.connect_entry(&campo);
    barra
        .bind_property("search-mode-enabled", &botao, "active")
        .bidirectional()
        .sync_create()
        .build();
    janela_conteudo.append(&barra);

    let lista = ListBox::new();
    lista.add_css_class("boxed-list");
    let rolagem = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .max_content_height(192)
        .propagate_natural_height(true)
        .child(&lista)
        .visible(false)
        .build();
    let aviso = Label::builder()
        .margin_top(6)
        .margin_bottom(6)
        .visible(false)
        .build();
    let painel = GtkBox::new(Orientation::Vertical, 0);
    painel.append(&aviso);
    painel.append(&rolagem);
    barra
        .bind_property("search-mode-enabled", &painel, "visible")
        .sync_create()
        .build();
    janela_conteudo.append(&painel);

    let resultados = Rc::new(RefCell::new(Vec::<Resultado>::new()));
    campo.connect_search_changed({
        let navegacao = Rc::clone(&navegacao);
        let resultados = Rc::clone(&resultados);
        let lista = lista.clone();
        let indice = OnceCell::new();
        let consulta_atual = RefCell::new(String::new());
        move |campo| {
            let consulta = campo.text();
            let consulta = consulta.trim();
            if consulta_atual.borrow().as_str() == consulta {
                return;
            }
            consulta_atual.replace(consulta.to_string());
            let mut dados = resultados.borrow_mut();
            dados.clear();
            while let Some(linha) = lista.first_child() {
                lista.remove(&linha);
            }
            if !consulta.is_empty() {
                let livros = navegacao.borrow();
                *dados = indice
                    .get_or_init(|| Indice::novo(&livros))
                    .buscar(consulta);
                let mais = dados.len() > LIMITE;
                dados.truncate(LIMITE);
                for resultado in dados.iter() {
                    let titulo = LIVROS[resultado.pagina].0;
                    let cabecalho = livros[resultado.pagina]
                        .capitulos
                        .get(resultado.capitulo)
                        .map_or_else(|| titulo.to_string(), |c| format!("{titulo} · {}", c.title));
                    lista.append(&linha_resultado(&cabecalho, &resultado.resumo));
                }
                aviso.set_label(if mais {
                    "Mostrando os primeiros 80 resultados. Refine a busca para ver outros."
                } else {
                    "Nenhum resultado."
                });
                aviso.set_visible(mais || dados.is_empty());
            } else {
                aviso.set_visible(false);
            }
            rolagem.set_visible(!dados.is_empty());
            rolagem.vadjustment().set_value(0.0);
        }
    });

    lista.connect_row_activated({
        let abas = abas.downgrade();
        move |lista, linha| {
            let Some(abas) = abas.upgrade() else {
                return;
            };
            let destino = resultados
                .borrow()
                .get(linha.index() as usize)
                .map(|r| (r.pagina, r.capitulo, r.intervalo.clone()));
            let Some((pagina, capitulo, intervalo)) = destino else {
                return;
            };
            let livros = navegacao.borrow();
            let livro = &livros[pagina];
            let Some(view) = livro.vista.upgrade() else {
                return;
            };
            lista.select_row(Some(linha));
            abas.set_current_page(Some(pagina as u32));
            livro.selecionar_capitulo(capitulo);
            let inicio = view.selecionar_resultado(intervalo);
            view.rolar_para(&inicio, 0.35);
        }
    });

    campo.connect_activate({
        let lista = lista.downgrade();
        move |campo| {
            // Enter can arrive before GtkSearchEntry's delayed search-changed signal.
            campo.emit_by_name::<()>("search-changed", &[]);
            if let Some(lista) = lista.upgrade()
                && let Some(linha) = lista.selected_row().or_else(|| lista.row_at_index(0))
            {
                lista.emit_by_name::<()>("row-activated", &[&linha]);
            }
        }
    });

    let teclas = gtk::EventControllerKey::new();
    teclas.set_propagation_phase(gtk::PropagationPhase::Capture);
    teclas.connect_key_pressed({
        let barra = barra.downgrade();
        let campo = campo.downgrade();
        move |_, tecla, _, modificadores| {
            let modificadores = modificadores & gtk::accelerator_get_default_mod_mask();
            if tecla == gdk::Key::Escape
                && modificadores.is_empty()
                && let Some(barra) = barra.upgrade()
                && barra.is_search_mode()
            {
                barra.set_search_mode(false);
                return glib::Propagation::Stop;
            }
            if tecla == gdk::Key::f
                && modificadores == MOD_BUSCA
                && let (Some(barra), Some(campo)) = (barra.upgrade(), campo.upgrade())
            {
                barra.set_search_mode(true);
                campo.grab_focus();
                campo.select_region(0, -1);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    });
    janela.add_controller(teclas);
}

fn linha_resultado(titulo: &str, resumo: &str) -> GtkBox {
    let caixa = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .margin_start(12)
        .margin_end(12)
        .margin_top(5)
        .margin_bottom(5)
        .build();
    for (texto, classe) in [(titulo, "heading"), (resumo, "dim-label")] {
        let rotulo = Label::builder()
            .label(texto)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes([classe])
            .build();
        caixa.append(&rotulo);
    }
    caixa
}
