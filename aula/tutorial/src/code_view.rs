use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gtk::glib;
use gtk::glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::pango;
use gtk::prelude::*;
use gtk::{Grid, Label, TextIter, Widget};

use crate::format::LinhaTabela;
use crate::markdown::{Alinhamento, Inline};

pub const CODE_BLOCK_TAG: &str = "codeblock";
pub const TABLE_SOURCE_TAG: &str = "table-source";

struct LinhaVisivel {
    intervalo: Range<i32>,
    grade: Grid,
    celulas: Vec<(Range<i32>, Label)>,
}

mod imp {
    use super::*;
    use gtk::subclass::prelude::*;
    use gtk::{Snapshot, TextViewLayer, graphene};

    #[derive(Default)]
    pub struct CodeView {
        pub(super) linhas: RefCell<Vec<LinhaVisivel>>,
        pub(super) selecao: glib::WeakRef<Label>,
        pub(super) versao_rolagem: Cell<u64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CodeView {
        const NAME: &'static str = "ExpressaTutorialCodeView";
        type Type = super::CodeView;
        type ParentType = gtk::TextView;
    }

    impl ObjectImpl for CodeView {}
    impl WidgetImpl for CodeView {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let view = self.obj();
            let largura = view.largura_tabela(width);
            for linha in self.linhas.borrow().iter() {
                if linha.grade.width_request() != largura {
                    linha.grade.set_width_request(largura);
                }
            }
            self.parent_size_allocate(width, height, baseline);
        }
    }

    impl TextViewImpl for CodeView {
        fn copy_clipboard(&self) {
            let view = self.obj();
            let buffer = view.buffer();
            if let Some((inicio, fim)) = buffer.selection_bounds()
                && self.linhas.borrow().iter().any(|linha| {
                    inicio.offset() < linha.intervalo.end && fim.offset() > linha.intervalo.start
                })
            {
                view.clipboard().set_text(&buffer.text(&inicio, &fim, true));
            } else {
                self.parent_copy_clipboard();
            }
        }

        fn snapshot_layer(&self, layer: TextViewLayer, snapshot: Snapshot) {
            self.parent_snapshot_layer(layer, snapshot.clone());
            if layer != TextViewLayer::BelowText {
                return;
            }

            let view = self.obj();
            let Some(tag) = view.buffer().tag_table().lookup(CODE_BLOCK_TAG) else {
                return;
            };
            let visible = view.visible_rect();
            let x = view.left_margin();
            let width = visible.width() - x - view.right_margin();
            if width <= 0 {
                return;
            }
            let padding = 4;
            let Some(cor) = tag.background_rgba() else {
                return;
            };
            let (mut iter, _) = view.line_at_y(visible.y() - padding);

            // One rectangle per fence also covers blank lines without changing the buffer text.
            while iter.has_tag(&tag) || iter.forward_to_tag_toggle(Some(&tag)) {
                let y = view.line_yrange(&iter).0 - padding;
                if y >= visible.y() + visible.height() {
                    break;
                }
                iter.forward_to_tag_toggle(Some(&tag));
                let bottom = view.line_yrange(&iter).0 + padding;
                snapshot.append_color(
                    &cor,
                    &graphene::Rect::new(x as f32, y as f32, width as f32, (bottom - y) as f32),
                );
            }
        }
    }
}

glib::wrapper! {
    pub struct CodeView(ObjectSubclass<imp::CodeView>)
        @extends gtk::TextView, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

impl CodeView {
    fn largura_tabela(&self, largura: i32) -> i32 {
        (largura - self.left_margin() - self.right_margin()).max(1)
    }

    pub fn rolar_para(&self, iter: &TextIter, alinhamento: f64) {
        let imp = self.imp();
        let versao = imp.versao_rolagem.get().wrapping_add(1);
        imp.versao_rolagem.set(versao);
        if imp.linhas.borrow().is_empty() {
            self.rolar_imediatamente(iter, alinhamento);
            return;
        }

        // Anchored rows change height when their labels wrap at the allocated width.
        let posicao = iter.offset();
        let largura = Cell::new(0);
        self.add_tick_callback(move |view, _| {
            if view.imp().versao_rolagem.get() != versao {
                return glib::ControlFlow::Break;
            }
            let atual = view.width();
            if atual <= 0 || atual != largura.replace(atual) {
                return glib::ControlFlow::Continue;
            }
            let iter = view.buffer().iter_at_offset(posicao);
            view.rolar_imediatamente(&iter, alinhamento);
            glib::ControlFlow::Break
        });
    }

    fn rolar_imediatamente(&self, iter: &TextIter, alinhamento: f64) {
        let buffer = self.buffer();
        let mark = buffer.mark("posicao-leitura").expect("marca de rolagem");
        buffer.move_mark(&mark, iter);
        let inicio = iter.is_start();
        if inicio && let Some(ajuste) = self.vadjustment() {
            ajuste.set_value(ajuste.lower());
        }
        self.scroll_to_mark(&mark, 0.0, !inicio, 0.0, alinhamento);
    }

    pub fn exibir_tabelas(&self, linhas: Vec<LinhaTabela<'_>>, abrir: &Rc<dyn Fn(&str, &Widget)>) {
        let buffer = self.buffer();
        let mut visiveis = self.imp().linhas.borrow_mut();
        visiveis.clear();
        for linha in linhas {
            let inicio = linha.intervalo.start;
            let mut de = buffer.iter_at_offset(inicio);
            let mut ate = buffer.iter_at_offset(inicio + 1);
            buffer.delete(&mut de, &mut ate);
            let ancora = buffer.create_child_anchor(&mut de);
            buffer.apply_tag_by_name(
                TABLE_SOURCE_TAG,
                &buffer.iter_at_offset(inicio + 1),
                &buffer.iter_at_offset(linha.intervalo.end),
            );

            let grade = Grid::builder()
                .column_homogeneous(true)
                .width_request(self.largura_tabela(self.width()))
                .build();
            grade.add_css_class("tutorial-table-row");
            if linha.indice == 0 {
                grade.add_css_class("tutorial-table-header");
            } else if linha.indice % 2 == 0 {
                grade.add_css_class("tutorial-table-even");
            }
            let numero_colunas = linha.celulas.len();
            let mut coluna = 0;
            let mut celulas = Vec::with_capacity(numero_colunas);
            for (i, ((trechos, intervalo), &alinhamento)) in linha
                .celulas
                .into_iter()
                .zip(linha.alinhamentos)
                .enumerate()
            {
                let rotulo = celula(trechos, alinhamento);
                if trechos
                    .iter()
                    .any(|trecho| matches!(trecho, Inline::Link { .. }))
                {
                    let abrir = Rc::clone(abrir);
                    rotulo.connect_activate_link(move |rotulo, destino| {
                        abrir(destino, rotulo.upcast_ref());
                        glib::Propagation::Stop
                    });
                }
                let largura = match numero_colunas {
                    2 => [1, 2][i],
                    3 => [2, 3, 4][i],
                    _ => 1,
                };
                grade.attach(&rotulo, coluna, 0, largura, 1);
                coluna += largura;
                celulas.push((intervalo, rotulo));
            }
            self.add_child_at_anchor(&grade, &ancora);
            visiveis.push(LinhaVisivel {
                intervalo: linha.intervalo,
                grade,
                celulas,
            });
        }
    }

    pub fn selecionar_resultado(&self, intervalo: Range<i32>) -> TextIter {
        let imp = self.imp();
        let buffer = self.buffer();
        let selecao = &imp.selecao;
        if let Some(rotulo) = selecao.upgrade() {
            rotulo.select_region(0, 0);
            selecao.set(None);
        }
        for linha in imp.linhas.borrow().iter() {
            if !linha.intervalo.contains(&intervalo.start) {
                continue;
            }
            let ancora = buffer.iter_at_offset(linha.intervalo.start);
            buffer.place_cursor(&ancora);
            if let Some((faixa, rotulo)) = linha
                .celulas
                .iter()
                .find(|(faixa, _)| faixa.start < intervalo.end && intervalo.start < faixa.end)
            {
                let de = intervalo.start.max(faixa.start) - faixa.start;
                let ate = intervalo.end.min(faixa.end) - faixa.start;
                rotulo.select_region(de, ate);
                selecao.set(Some(rotulo));
            }
            return ancora;
        }
        let inicio = buffer.iter_at_offset(intervalo.start);
        let fim = buffer.iter_at_offset(intervalo.end);
        buffer.select_range(&inicio, &fim);
        inicio
    }
}

fn celula(trechos: &[Inline], alinhamento: Alinhamento) -> Label {
    let (x, justificativa) = match alinhamento {
        Alinhamento::Esquerda => (0.0, gtk::Justification::Left),
        Alinhamento::Centro => (0.5, gtk::Justification::Center),
        Alinhamento::Direita => (1.0, gtk::Justification::Right),
    };
    let mut markup = String::new();
    for trecho in trechos {
        let texto = glib::markup_escape_text(trecho.texto());
        match trecho {
            Inline::Text(_) => markup.push_str(&texto),
            Inline::Bold(_) => markup.push_str(&format!("<b>{texto}</b>")),
            Inline::Italic(_) => markup.push_str(&format!("<i>{texto}</i>")),
            Inline::Code(_) => markup.push_str(&format!("<tt>{texto}</tt>")),
            Inline::Link { href, .. } => {
                let href = glib::markup_escape_text(href);
                markup.push_str(&format!("<a href=\"{href}\">{texto}</a>"));
            }
        }
    }
    let rotulo = Label::builder()
        .xalign(x)
        .yalign(0.0)
        .justify(justificativa)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .width_chars(1)
        .max_width_chars(1)
        .selectable(true)
        .css_classes(["tutorial-table-cell"])
        .build();
    rotulo.set_markup(&markup);
    rotulo
}
