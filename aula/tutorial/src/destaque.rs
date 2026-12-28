use std::ops::Range;
use std::path::{Path, PathBuf};

use gtk::prelude::*;
use gtk::{TextBuffer, TextTag, TextTagTable};
use sourceview5::prelude::*;
use sourceview5::{Buffer, LanguageManager, StyleSchemeManager};

pub struct Destaque {
    pub tabela: TextTagTable,
    fonte: Option<(Buffer, StyleSchemeManager)>,
}

impl Destaque {
    pub fn new(tabela: TextTagTable) -> Self {
        Self {
            fonte: criar_fonte(&tabela),
            tabela,
        }
    }

    pub fn tema(&self, escuro: bool) {
        if let Some((fonte, esquemas)) = &self.fonte {
            let ids = crate::tema::esquemas(escuro);
            let esquema = ids.iter().find_map(|id| esquemas.scheme(id));
            fonte.set_style_scheme(esquema.as_ref());
            if let Some(tag) = self.tabela.lookup(crate::code_view::CODE_BLOCK_TAG) {
                let fundo = esquema
                    .and_then(|s| s.style("text"))
                    .and_then(|texto| texto.background());
                tag.set_background(fundo.as_deref());
            }
        }
    }

    pub fn aplicar(&self, destino: &TextBuffer, blocos: &[Range<i32>]) {
        if blocos.is_empty() {
            return;
        }
        let Some((fonte, _)) = &self.fonte else {
            return;
        };
        for bloco in blocos {
            let texto = destino.text(
                &destino.iter_at_offset(bloco.start),
                &destino.iter_at_offset(bloco.end),
                false,
            );
            fonte.set_text(&texto);
            fonte.ensure_highlight(&fonte.start_iter(), &fonte.end_iter());

            // The buffers share a tag table, so each style keeps its GTK priority.
            let mut inicio = fonte.start_iter();
            while !inicio.is_end() {
                let mut fim = inicio;
                if !fim.forward_to_tag_toggle(None::<&TextTag>) {
                    fim = fonte.end_iter();
                }
                let de = destino.iter_at_offset(bloco.start + inicio.offset());
                let ate = destino.iter_at_offset(bloco.start + fim.offset());
                for tag in inicio
                    .tags()
                    .into_iter()
                    .filter(TextTagExt::is_foreground_set)
                {
                    destino.apply_tag(&tag, &de, &ate);
                }
                inicio = fim;
            }
        }
    }
}

fn criar_fonte(tabela: &TextTagTable) -> Option<(Buffer, StyleSchemeManager)> {
    let idiomas = LanguageManager::new();
    let esquemas = StyleSchemeManager::new();
    for recursos in pastas_de_recursos().iter().rev() {
        if let Some(pasta) = recursos.join("language-specs").to_str() {
            idiomas.prepend_search_path(pasta);
        }
        if let Some(pasta) = recursos.join("styles").to_str() {
            esquemas.prepend_search_path(pasta);
        }
    }
    let expressa = idiomas.language("expressa")?;
    let fonte = Buffer::new(Some(tabela));
    fonte.set_enable_undo(false);
    fonte.set_language(Some(&expressa));
    fonte.set_highlight_syntax(true);
    fonte.set_highlight_matching_brackets(false);
    Some((fonte, esquemas))
}

fn pastas_de_recursos() -> Vec<PathBuf> {
    let mut pastas = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        pastas.push(dir.join("res"));
        pastas.push(dir.join("share/gtksourceview-5"));
    }
    pastas.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/res"));
    pastas.push(PathBuf::from("/usr/share/expressa-aula"));
    pastas.retain(|pasta| pasta.is_dir());
    pastas
}
