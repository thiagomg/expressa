use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use crate::{CodeView, LIVROS, Navegacao, rolar_para};

struct Posicao<'a> {
    pagina: usize,
    capitulo: &'a str,
    caractere: i32,
}

impl<'a> Posicao<'a> {
    fn ler(texto: &'a str) -> Option<Self> {
        let mut linhas = texto.lines();
        let caminho = linhas.next()?;
        let pagina = LIVROS
            .iter()
            .position(|(_, arquivo, _)| *arquivo == caminho)?;
        let capitulo = linhas.next()?;
        let caractere = linhas.next()?.parse::<i32>().ok()?.max(0);
        Some(Self {
            pagina,
            capitulo,
            caractere,
        })
    }

    fn texto(&self) -> String {
        format!(
            "{}\n{}\n{}\n",
            LIVROS[self.pagina].1, self.capitulo, self.caractere
        )
    }
}

fn caminho() -> PathBuf {
    glib::user_config_dir()
        .join("expressa-tutorial")
        .join("leitura")
}

pub fn instalar(
    janela: &gtk::ApplicationWindow,
    abas: &gtk::Notebook,
    navegacao: Rc<RefCell<Vec<Navegacao>>>,
) {
    if let Ok(texto) = std::fs::read_to_string(caminho())
        && let Some(posicao) = Posicao::ler(&texto)
    {
        let livros = navegacao.borrow();
        let livro = &livros[posicao.pagina];
        abas.set_current_page(Some(posicao.pagina as u32));

        let capitulo = livro
            .capitulos
            .iter()
            .position(|c| c.ancora() == posicao.capitulo);
        if let Some(indice) = capitulo {
            livro.selecionar_capitulo(indice);
        }
        if (capitulo.is_some() || livro.capitulos.is_empty())
            && let Some(view) = livro.vista.upgrade()
        {
            let caractere = posicao.caractere;
            view.add_tick_callback(move |view, _| {
                if view.height() <= 0 {
                    return glib::ControlFlow::Continue;
                }
                let buffer = view.buffer();
                let iter = buffer.iter_at_offset(caractere.min(buffer.char_count()));
                rolar_para(view, &iter, 0.0);
                glib::ControlFlow::Break
            });
        }
    }

    janela.connect_close_request({
        let abas = abas.downgrade();
        move |_| {
            let livros = navegacao.borrow();
            if let Some(pagina) = abas.upgrade().and_then(|abas| abas.current_page())
                && let Some(livro) = livros.get(pagina as usize)
                && let Some(view) = livro.vista.upgrade()
            {
                salvar(pagina as usize, livro, &view);
            }
            glib::Propagation::Proceed
        }
    });
}

fn salvar(pagina: usize, livro: &Navegacao, view: &CodeView) {
    let capitulo = livro
        .lista
        .upgrade()
        .and_then(|lista| lista.selected_row())
        .and_then(|linha| livro.capitulos.get(linha.index() as usize))
        .map_or_else(String::new, |capitulo| capitulo.ancora());

    // Save the first visible wrapped line so the location survives a window resize.
    let topo = view.visible_rect().y();
    let (mut iter, _) = view.line_at_y(topo);
    let mut proxima = iter;
    while view.forward_display_line(&mut proxima) && view.iter_location(&proxima).y() <= topo {
        iter = proxima;
    }
    let posicao = Posicao {
        pagina,
        capitulo: &capitulo,
        caractere: iter.offset(),
    };
    let caminho = caminho();
    if let Some(pasta) = caminho.parent()
        && std::fs::create_dir_all(pasta).is_ok()
    {
        let _ = glib::file_set_contents(caminho, posicao.texto().as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valida_e_le_a_posicao_por_nome_de_livro() {
        let salvo = Posicao {
            pagina: 1,
            capitulo: "14-chamando-funções",
            caractere: 166,
        };
        let texto = salvo.texto();
        let lido = Posicao::ler(&texto).unwrap();
        assert_eq!(lido.pagina, salvo.pagina);
        assert_eq!(lido.capitulo, salvo.capitulo);
        assert_eq!(lido.caractere, salvo.caractere);
        assert!(Posicao::ler("outro.md\ncapitulo\n166").is_none());
        assert!(Posicao::ler("basico.md\ncapitulo\ninvalido").is_none());
    }
}
