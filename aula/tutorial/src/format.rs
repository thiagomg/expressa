use std::ops::Range;

use crate::code_view::CODE_BLOCK_TAG;
use crate::markdown::{self, Block, Inline};

pub struct Link {
    pub intervalo: Range<i32>,
    pub destino: String,
}

#[derive(Default)]
pub struct Texto {
    pub texto: String,
    pub estilos: Vec<(&'static str, Range<i32>)>,
    pub links: Vec<Link>,
    pub codigo_expressa: Vec<Range<i32>>,
    posicao: i32,
}

impl Texto {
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

    fn tabela(&mut self, cabecalhos: &[Vec<Inline>], linhas: &[Vec<Vec<Inline>>]) {
        let inicio = self.posicao;
        for (i, celula) in cabecalhos.iter().enumerate() {
            if i > 0 {
                self.inserir("  /  ");
            }
            self.inlines(celula);
        }
        self.inserir("\n");
        self.aplicar("table-heading", inicio);

        for linha in linhas {
            let Some((rotulo, valores)) = linha.split_first() else {
                continue;
            };
            let inicio = self.posicao;
            self.inlines(rotulo);
            self.inserir("\n");
            self.aplicar("table-lead", inicio);

            for (i, celula) in valores.iter().enumerate() {
                let inicio = self.posicao;
                if cabecalhos.len() > 2
                    && let Some(rotulo) = cabecalhos.get(i + 1)
                    && !rotulo.is_empty()
                {
                    self.inlines(rotulo);
                    self.inserir(": ");
                }
                self.inlines(celula);
                self.inserir("\n");
                self.aplicar("table-value", inicio);
            }
        }
        self.inserir("\n");
    }
}

pub fn capitulo(blocos: &[Block]) -> Texto {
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
            Block::Table { headers, rows } => saida.tabela(headers, rows),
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
    fn preserva_numeracao_links_e_colunas_na_disposicao_empilhada() {
        let blocos = markdown::parse(
            "3. Primeiro\n4. Segundo\n\n| Nome | Função | Exemplo |\n|---|---|---|\n| [Núcleo](#nucleo) | *Ajuda* | `ajuda()` |\n",
        );
        let saida = capitulo(&blocos);
        assert!(saida.texto.starts_with("3.\tPrimeiro\n4.\tSegundo\n"));
        assert!(
            saida
                .texto
                .contains("Núcleo\nFunção: Ajuda\nExemplo: ajuda()")
        );
        let link = &saida.links[0];
        assert_eq!(link.destino, "#nucleo");
        assert_eq!(
            saida
                .texto
                .chars()
                .skip(link.intervalo.start as usize)
                .take(link.intervalo.len())
                .collect::<String>(),
            "Núcleo"
        );
        assert!(saida.estilos.iter().any(|(estilo, _)| *estilo == "italic"));
    }
}
