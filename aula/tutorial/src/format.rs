use std::ops::Range;

use crate::code_view::CODE_BLOCK_TAG;
use crate::markdown::{self, Alinhamento, Block, Inline};

pub struct Link {
    pub intervalo: Range<i32>,
    pub destino: String,
}

pub struct LinhaTabela<'a> {
    pub intervalo: Range<i32>,
    pub celulas: Vec<(&'a [Inline], Range<i32>)>,
    pub alinhamentos: &'a [Alinhamento],
    pub indice: usize,
}

#[derive(Default)]
pub struct Texto<'a> {
    pub texto: String,
    pub estilos: Vec<(&'static str, Range<i32>)>,
    pub links: Vec<Link>,
    pub codigo_expressa: Vec<Range<i32>>,
    pub linhas_tabela: Vec<LinhaTabela<'a>>,
    posicao: i32,
}

impl<'a> Texto<'a> {
    fn inserir(&mut self, texto: &str) {
        self.texto.push_str(texto);
        self.posicao += texto.chars().count() as i32;
    }

    fn aplicar(&mut self, estilo: &'static str, inicio: i32) {
        self.estilos.push((estilo, inicio..self.posicao));
    }

    fn estilizado(&mut self, estilo: &'static str, texto: &str) {
        let inicio = self.posicao;
        self.inserir(texto);
        self.aplicar(estilo, inicio);
    }

    fn inlines(&mut self, trechos: &[Inline]) {
        for trecho in trechos {
            match trecho {
                Inline::Text(texto) => self.inserir(texto),
                Inline::Bold(texto) => self.estilizado("bold", texto),
                Inline::Italic(texto) => self.estilizado("italic", texto),
                Inline::Code(texto) => self.estilizado("code", texto),
                Inline::Link { text, href } => {
                    let inicio = self.posicao;
                    self.estilizado("link", text);
                    if self.posicao > inicio {
                        self.links.push(Link {
                            intervalo: inicio..self.posicao,
                            destino: href.clone(),
                        });
                    }
                }
            }
        }
    }

    fn tabela(
        &mut self,
        cabecalhos: &'a [Vec<Inline>],
        alinhamentos: &'a [Alinhamento],
        linhas: &'a [Vec<Vec<Inline>>],
    ) {
        let linhas = std::iter::once(cabecalhos).chain(linhas.iter().map(Vec::as_slice));
        for (indice, linha) in linhas.enumerate() {
            let inicio = self.posicao;
            // A tab reserves the character position of the GTK row anchor.
            self.inserir("\t");
            let mut celulas = Vec::with_capacity(linha.len());
            for (i, trechos) in linha.iter().enumerate() {
                if i > 0 {
                    self.inserir("\t");
                }
                let de = self.posicao;
                for trecho in trechos {
                    self.inserir(trecho.texto());
                }
                celulas.push((trechos.as_slice(), de..self.posicao));
            }
            self.linhas_tabela.push(LinhaTabela {
                intervalo: inicio..self.posicao,
                celulas,
                alinhamentos,
                indice,
            });
            self.inserir("\n");
        }
        self.inserir("\n");
    }
}

pub fn capitulo(blocos: &[Block]) -> Texto<'_> {
    let mut saida = Texto::default();
    for bloco in blocos {
        match bloco {
            Block::Heading { level, text } => {
                let estilo = match level {
                    1 => "h1",
                    2 => "h2",
                    _ => "h3",
                };
                let inicio = saida.posicao;
                saida.inlines(&markdown::inlines(text));
                saida.aplicar(estilo, inicio);
                saida.inserir("\n");
            }
            Block::Paragraph(trechos) => {
                saida.inlines(trechos);
                saida.inserir("\n\n");
            }
            Block::Quote(trechos) => {
                let inicio = saida.posicao;
                saida.inlines(trechos);
                saida.aplicar("quote", inicio);
                saida.inserir("\n\n");
            }
            Block::Code { lang, text } => {
                let inicio = saida.posicao;
                saida.inserir(text);
                if matches!(
                    lang.split_ascii_whitespace().next(),
                    Some("expressa" | "lep")
                ) && !text.is_empty()
                {
                    saida.codigo_expressa.push(inicio..saida.posicao);
                }
                saida.inserir("\n");
                saida.aplicar(CODE_BLOCK_TAG, inicio);
                saida.inserir("\n");
            }
            Block::List(itens) => {
                for item in itens {
                    let inicio = saida.posicao;
                    saida.inserir(&item.marcador);
                    saida.inserir("\t");
                    saida.inlines(&item.texto);
                    saida.inserir("\n");
                    saida.aplicar("list", inicio);
                }
                saida.inserir("\n");
            }
            Block::Table {
                headers,
                alinhamentos,
                rows,
            } => saida.tabela(headers, alinhamentos, rows),
            Block::Hr => {
                saida.estilizado("hr", "────────");
                saida.inserir("\n\n");
            }
        }
    }
    saida
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realce_so_em_codigo_expressa_com_posicoes_em_caracteres() {
        let blocos = markdown::parse(
            "# Condições\n\n```text\nexpressa exemplo.lep\n```\n\n\
             ```expressa\nse não { escreva(\"Olá\") }\n```\n\n\
             ```lep\n// ação\n```\n",
        );
        let saida = capitulo(&blocos);
        let faixas: Vec<String> = saida
            .codigo_expressa
            .iter()
            .map(|faixa| {
                saida
                    .texto
                    .chars()
                    .skip(faixa.start as usize)
                    .take(faixa.len())
                    .collect()
            })
            .collect();
        assert_eq!(faixas, ["se não { escreva(\"Olá\") }", "// ação"]);
    }

    #[test]
    fn preserva_numeracao_links_e_posicoes_das_celulas() {
        let blocos = markdown::parse(
            "3. Primeiro\n4. Segundo\n\n| Nome | Função | Exemplo |\n|---|---|---|\n| [Núcleo](#nucleo) | *Ajuda* | `ajuda()` |\n",
        );
        let saida = capitulo(&blocos);
        assert!(saida.texto.starts_with("3.\tPrimeiro\n4.\tSegundo\n"));
        assert!(saida.texto.contains("\tNúcleo\tAjuda\tajuda()\n"));
        let linha = &saida.linhas_tabela[1];
        let (trechos, faixa) = &linha.celulas[0];
        assert!(matches!(
            trechos,
            [Inline::Link { href, .. }] if href == "#nucleo"
        ));
        assert_eq!(
            saida
                .texto
                .chars()
                .skip(faixa.start as usize)
                .take(faixa.len())
                .collect::<String>(),
            "Núcleo"
        );
        assert!(matches!(linha.celulas[1].0, [Inline::Italic(texto)] if texto == "Ajuda"));
    }
}
