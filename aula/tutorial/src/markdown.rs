//! Markdown used by the Expressa tutorials and manual.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    Link { text: String, href: String },
}

impl Inline {
    pub fn texto(&self) -> &str {
        match self {
            Self::Text(texto)
            | Self::Bold(texto)
            | Self::Italic(texto)
            | Self::Code(texto)
            | Self::Link { text: texto, .. } => texto,
        }
    }
}

type TableRow = Vec<Vec<Inline>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alinhamento {
    Esquerda,
    Centro,
    Direita,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub marcador: String,
    pub texto: Vec<Inline>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u32,
        text: String,
    },
    Paragraph(Vec<Inline>),
    Code {
        lang: String,
        text: String,
    },
    Quote(Vec<Inline>),
    List(Vec<ListItem>),
    Table {
        headers: TableRow,
        alinhamentos: Vec<Alinhamento>,
        rows: Vec<TableRow>,
    },
    Hr,
}

#[derive(Debug, Clone)]
pub struct Chapter {
    pub title: String,
    pub index: usize,
}

impl Chapter {
    pub fn ancora(&self) -> String {
        self.title
            .chars()
            .flat_map(char::to_lowercase)
            .filter_map(|c| match c {
                ' ' => Some('-'),
                '-' | '_' => Some(c),
                c if c.is_alphanumeric() => Some(c),
                _ => None,
            })
            .collect()
    }
}

pub fn chapters(blocks: &[Block]) -> Vec<Chapter> {
    blocks
        .iter()
        .enumerate()
        .filter_map(|(index, b)| match b {
            Block::Heading { level, text } if *level <= 2 => Some(Chapter {
                title: text.replace("**", "").replace('`', ""),
                index,
            }),
            _ => None,
        })
        .collect()
}

/// Blocks of chapter `i`, until the next chapter (or the end).
pub fn chapter_span(chapters: &[Chapter], i: usize, nblocks: usize) -> std::ops::Range<usize> {
    let start = if i == 0 {
        0
    } else {
        chapters.get(i).map_or(nblocks, |c| c.index)
    };
    let end = chapters.get(i + 1).map(|c| c.index).unwrap_or(nblocks);
    start.min(nblocks)..end.min(nblocks)
}

pub fn parse(src: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed == "---" || trimmed == "***" {
            out.push(Block::Hr);
            i += 1;
            continue;
        }
        if let Some(lang) = trimmed.strip_prefix("```") {
            let lang = lang.trim().to_string();
            i += 1;
            let start = i;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                i += 1;
            }
            let text = lines[start..i].join("\n");
            if i < lines.len() {
                i += 1;
            }
            out.push(Block::Code { lang, text });
            continue;
        }
        if let Some(rest) = heading(trimmed) {
            out.push(Block::Heading {
                level: rest.0,
                text: rest.1,
            });
            i += 1;
            continue;
        }
        if trimmed.starts_with("> ") || trimmed == ">" {
            let mut text = String::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(r) = t.strip_prefix("> ") {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(r);
                    i += 1;
                } else if t == ">" {
                    i += 1;
                    break;
                } else {
                    break;
                }
            }
            out.push(Block::Quote(inlines(&text)));
            continue;
        }
        if let Some((headers, alinhamentos)) = table_header(&lines, i) {
            i += 2;
            let mut rows = Vec::new();
            while let Some(celulas) = lines.get(i).and_then(|linha| table_body(linha.trim())) {
                let mut row: TableRow = celulas
                    .iter()
                    .take(headers.len())
                    .map(|celula| inlines(celula.trim()))
                    .collect();
                row.resize_with(headers.len(), Vec::new);
                rows.push(row);
                i += 1;
            }
            out.push(Block::Table {
                headers,
                alinhamentos,
                rows,
            });
            continue;
        }
        if list_item(trimmed).is_some() {
            let mut items = Vec::new();
            while let Some((marcador, texto)) = lines.get(i).and_then(|s| list_item(s.trim())) {
                items.push(ListItem {
                    marcador: marcador.to_string(),
                    texto: inlines(texto),
                });
                i += 1;
            }
            out.push(Block::List(items));
            continue;
        }
        let inicio = i;
        let mut para = String::new();
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || t.starts_with('#')
                || t.starts_with("```")
                || t.starts_with("> ")
                || t == "---"
                || list_item(t).is_some()
                || table_header(&lines, i).is_some()
            {
                break;
            }
            if !para.is_empty() {
                para.push(' ');
            }
            para.push_str(t);
            i += 1;
        }
        if para.is_empty() {
            // Um marcador isolado pode parecer o início de outro bloco.
            out.push(Block::Paragraph(inlines(lines[inicio].trim())));
            i = inicio + 1;
        } else {
            out.push(Block::Paragraph(inlines(&para)));
        }
    }
    out
}

fn heading(line: &str) -> Option<(u32, String)> {
    if !line.starts_with('#') {
        return None;
    }
    let mut n = 0u32;
    let bytes = line.as_bytes();
    while n < 6 && (n as usize) < bytes.len() && bytes[n as usize] == b'#' {
        n += 1;
    }
    let rest = line.get(n as usize..)?.trim();
    if rest.is_empty() || n == 0 {
        return None;
    }
    Some((n, rest.to_string()))
}

fn list_item(line: &str) -> Option<(&str, &str)> {
    let (marcador, texto) = line.split_once(' ')?;
    match marcador {
        "-" | "*" | "+" => Some(("•", texto.trim_start())),
        _ => {
            let numero = marcador.strip_suffix(['.', ')'])?;
            (!numero.is_empty() && numero.len() <= 9 && numero.bytes().all(|b| b.is_ascii_digit()))
                .then(|| (marcador, texto.trim_start()))
        }
    }
}

fn table_header(linhas: &[&str], i: usize) -> Option<(TableRow, Vec<Alinhamento>)> {
    let linha = linhas.get(i)?.trim();
    let separador = linhas.get(i + 1)?.trim();
    if !linha.contains('|') || !separador.contains('-') {
        return None;
    }
    let colunas = split_cells(linha)?;
    let alinhamentos = split_cells(separador)?
        .iter()
        .map(|celula| table_alignment(celula.trim()))
        .collect::<Option<Vec<_>>>()?;
    (colunas.len() == alinhamentos.len()).then(|| {
        (
            colunas
                .iter()
                .map(|celula| inlines(celula.trim()))
                .collect(),
            alinhamentos,
        )
    })
}

fn table_alignment(celula: &str) -> Option<Alinhamento> {
    let esquerda = celula.starts_with(':');
    let direita = celula.ends_with(':');
    let tracos = celula.strip_prefix(':').unwrap_or(celula);
    let tracos = tracos.strip_suffix(':').unwrap_or(tracos);
    if tracos.is_empty() || !tracos.bytes().all(|b| b == b'-') {
        return None;
    }
    Some(match (esquerda, direita) {
        (true, true) => Alinhamento::Centro,
        (false, true) => Alinhamento::Direita,
        _ => Alinhamento::Esquerda,
    })
}

fn table_body(linha: &str) -> Option<Vec<String>> {
    if linha.starts_with("> ")
        || linha.starts_with('#')
        || linha.starts_with("```")
        || list_item(linha).is_some()
    {
        return None;
    }
    split_cells(linha)
}

fn split_cells(linha: &str) -> Option<Vec<String>> {
    let sem_borda = linha.strip_prefix('|');
    let mut tem_barra = sem_borda.is_some();
    let mut chars = sem_borda.unwrap_or(linha).chars().peekable();
    let mut celulas = Vec::new();
    let mut celula = String::new();
    let mut borda_final = false;
    while let Some(c) = chars.next() {
        borda_final = c == '|';
        if borda_final {
            tem_barra = true;
            celulas.push(std::mem::take(&mut celula));
        } else if c == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            celula.push('|');
        } else {
            celula.push(c);
            if c == '\\' && chars.peek() == Some(&'\\') {
                celula.push(chars.next().expect("barra invertida"));
            }
        }
    }
    if !borda_final {
        celulas.push(celula);
    }
    tem_barra.then_some(celulas)
}

pub fn inlines(s: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut buf = String::new();
    let push_buf = |buf: &mut String, out: &mut Vec<Inline>| {
        if !buf.is_empty() {
            out.push(Inline::Text(std::mem::take(buf)));
        }
    };
    while i < chars.len() {
        if chars[i] == '`' {
            push_buf(&mut buf, &mut out);
            i += 1;
            let mut code = String::new();
            while i < chars.len() && chars[i] != '`' {
                code.push(chars[i]);
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            out.push(Inline::Code(code));
        } else if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            push_buf(&mut buf, &mut out);
            i += 2;
            let mut bold = String::new();
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '*') {
                bold.push(chars[i]);
                i += 1;
            }
            if i + 1 < chars.len() {
                i += 2;
            }
            out.push(Inline::Bold(bold));
        } else if chars[i] == '*'
            && let Some(fim) = chars[i + 1..].iter().position(|&c| c == '*')
            && fim > 0
            && !chars[i + 1].is_whitespace()
            && !chars[i + fim].is_whitespace()
        {
            push_buf(&mut buf, &mut out);
            out.push(Inline::Italic(chars[i + 1..i + fim + 1].iter().collect()));
            i += fim + 2;
        } else if chars[i] == '[' {
            if let Some((text, href, next)) = parse_link(&chars, i) {
                push_buf(&mut buf, &mut out);
                out.push(Inline::Link { text, href });
                i = next;
            } else {
                buf.push(chars[i]);
                i += 1;
            }
        } else {
            buf.push(chars[i]);
            i += 1;
        }
    }
    push_buf(&mut buf, &mut out);
    out
}

fn parse_link(chars: &[char], start: usize) -> Option<(String, String, usize)> {
    let mut i = start + 1;
    let mut text = String::new();
    while i < chars.len() && chars[i] != ']' {
        text.push(chars[i]);
        i += 1;
    }
    if i + 1 >= chars.len() || chars[i] != ']' || chars[i + 1] != '(' {
        return None;
    }
    i += 2;
    let mut href = String::new();
    while i < chars.len() && chars[i] != ')' {
        href.push(chars[i]);
        i += 1;
    }
    if i >= chars.len() || chars[i] != ')' {
        return None;
    }
    Some((text, href, i + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_and_code() {
        let b = parse("# Olá\n\n```text\n\n    escreva(1)\n\n```\n");
        assert!(matches!(&b[0], Block::Heading { level: 1, text } if text == "Olá"));
        assert!(matches!(&b[1], Block::Code { text, .. } if text == "\n    escreva(1)\n"));
    }

    #[test]
    fn inlines_bold_and_code() {
        let v = inlines("use **F5** and `escreva`");
        assert_eq!(v[1], Inline::Bold("F5".into()));
        assert_eq!(v[3], Inline::Code("escreva".into()));
    }

    #[test]
    fn parses_shipped_tutorials() {
        let basico = include_str!("../../../docs/tutoriais/basico.md");
        let avancado = include_str!("../../../docs/tutoriais/avancado.md");
        let a = parse(basico);
        let b = parse(avancado);
        assert!(chapters(&a).len() >= 8);
        assert!(chapters(&b).len() >= 8);
        assert!(a.iter().any(|x| matches!(x, Block::Code { .. })));
    }

    #[test]
    fn manual_preserva_links_da_tabela_e_ancoras() {
        let blocks = parse(include_str!("../../../docs/manual.md"));
        let rows = blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => Some(rows),
                _ => None,
            })
            .expect("tabela de materiais");
        assert!(rows.iter().flatten().flatten().any(|inline| matches!(
            inline, Inline::Link { href, .. } if href == "tutoriais/basico.md"
        )));
        let chapters = chapters(&blocks);
        for ancora in ["erros", "importe-matriz"] {
            assert!(chapters.iter().any(|c| c.ancora() == ancora));
        }
    }

    #[test]
    fn tabela_preserva_celulas_vazias_barras_escapadas_e_alinhamento() {
        let blocos = parse(
            "Nome | Expressão | Valor\n:--- | :---: | ---:\n| | `a \\| b` | 2 |\nOutro |\n## Depois | seção",
        );
        let [
            Block::Table {
                alinhamentos, rows, ..
            },
            Block::Heading { .. },
        ] = blocos.as_slice()
        else {
            panic!("tabela esperada");
        };
        assert_eq!(
            alinhamentos,
            &[
                Alinhamento::Esquerda,
                Alinhamento::Centro,
                Alinhamento::Direita
            ]
        );
        assert!(rows[0][0].is_empty());
        assert_eq!(rows[0][1], [Inline::Code("a | b".into())]);
        assert!(rows[1][1].is_empty() && rows[1][2].is_empty());
    }

    #[test]
    fn cerquilha_sozinha_e_linha_de_tabela_sem_separador_nao_travam() {
        let so = parse("#\n\ntexto\n");
        assert!(matches!(&so[0], Block::Paragraph(_)));
        assert!(
            matches!(&so[1], Block::Paragraph(v) if v.iter().any(|i| matches!(i, Inline::Text(t) if t == "texto")))
        );
        let tabela = parse("| a | b |\n\ndepois\n");
        assert!(tabela.len() >= 2);
        assert!(matches!(&tabela[0], Block::Paragraph(_)));
    }

    #[test]
    fn chapter_span_cuts_at_next_heading() {
        let b = parse("# A\n\ntexto\n\n## B\n\nmais\n");
        let ch = chapters(&b);
        assert_eq!(ch.len(), 2);
        let a = chapter_span(&ch, 0, b.len());
        let c = chapter_span(&ch, 1, b.len());
        assert!(a.end <= c.start);
        assert!(matches!(&b[a.start], Block::Heading { text, .. } if text == "A"));
        assert!(matches!(&b[c.start], Block::Heading { text, .. } if text == "B"));
        assert!(!c.is_empty());
    }
}
