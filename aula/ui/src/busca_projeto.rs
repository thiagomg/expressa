//! Busca tab of the bottom panel: find (and replace) in every file of the
//! project (Ctrl+Shift+F). Open tabs are searched as they are on screen,
//! saved or not; other files are read off the GTK thread.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{Button, Entry, Label, ListBox, TemplateChild, glib};
use regex::{Regex, RegexBuilder};

use crate::{UiRc, all_docs, em_segundo_plano, goto_file_line, set_status};

/// Stop listing after this many matches.
const ACHADOS_MAXIMO: usize = 2000;
/// Files bigger than this are not searched (data, not code).
const TAMANHO_MAXIMO: usize = 1 << 20;

/// What to look for, already compiled.
#[derive(Clone)]
pub struct Padrao {
    re: Regex,
    /// The replacement is literal unless the search is a regular expression
    /// (then `$1` means the first group).
    expandir: bool,
}

impl Padrao {
    pub fn new(
        consulta: &str,
        maiusculas: bool,
        palavra: bool,
        regex: bool,
    ) -> Result<Self, String> {
        if consulta.is_empty() {
            return Err("digite o que procurar".into());
        }
        let corpo = if regex {
            consulta.to_string()
        } else {
            regex::escape(consulta)
        };
        let corpo = if palavra {
            format!(r"\b(?:{corpo})\b")
        } else {
            corpo
        };
        let re = RegexBuilder::new(&corpo)
            .case_insensitive(!maiusculas)
            .build()
            .map_err(|e| format!("expressão regular inválida: {e}"))?;
        Ok(Self {
            re,
            expandir: regex,
        })
    }
}

/// One match: 1-based line, character columns on that line, and the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Achado {
    pub arquivo: String,
    pub linha: u32,
    pub col_ini: usize,
    pub col_fim: usize,
    pub texto: String,
}

/// Every match of `p` in `texto` (a match never spans lines).
pub fn procurar_em(arquivo: &str, texto: &str, p: &Padrao) -> Vec<Achado> {
    let mut out = Vec::new();
    for (i, linha) in texto.lines().enumerate() {
        for m in p.re.find_iter(linha) {
            if m.start() == m.end() {
                continue;
            }
            out.push(Achado {
                arquivo: arquivo.to_string(),
                linha: i as u32 + 1,
                col_ini: linha[..m.start()].chars().count(),
                col_fim: linha[..m.end()].chars().count(),
                texto: linha.to_string(),
            });
        }
    }
    out
}

/// `texto` with every match replaced, and how many there were.
/// A match stays inside one line, the same rule as [`procurar_em`].
pub fn trocar_em(texto: &str, p: &Padrao, por: &str) -> (String, usize) {
    let mut out = String::with_capacity(texto.len());
    let mut n = 0;
    let mut resto = texto;
    while !resto.is_empty() {
        let (linha, fim, proximo) = partir_linha(resto);
        let (nova, achadas) = trocar_na_linha(linha, p, por);
        n += achadas;
        out.push_str(&nova);
        out.push_str(fim);
        if proximo.is_empty() {
            break;
        }
        resto = proximo;
    }
    (out, n)
}

/// `(conteúdo, terminador, o que vem depois)`, com as mesmas quebras que
/// `str::lines`: só `\n`, e o `\r` de um `\r\n` sai do conteúdo. Um `\r`
/// sozinho continua no meio da linha.
fn partir_linha(texto: &str) -> (&str, &str, &str) {
    let Some(i) = texto.find('\n') else {
        return (texto, "", "");
    };
    if i > 0 && texto.as_bytes()[i - 1] == b'\r' {
        (&texto[..i - 1], &texto[i - 1..i + 1], &texto[i + 1..])
    } else {
        (&texto[..i], &texto[i..i + 1], &texto[i + 1..])
    }
}

fn trocar_na_linha(linha: &str, p: &Padrao, por: &str) -> (String, usize) {
    let mut out = String::with_capacity(linha.len());
    let mut ultimo = 0;
    let mut n = 0;
    for caps in p.re.captures_iter(linha) {
        let Some(m) = caps.get(0) else {
            continue;
        };
        // A busca também ignora casamento vazio. Trocar esses pontos faria
        // `a*` inserir o texto novo entre os caracteres da linha.
        if m.start() == m.end() {
            continue;
        }
        out.push_str(&linha[ultimo..m.start()]);
        if p.expandir {
            caps.expand(por, &mut out);
        } else {
            out.push_str(por);
        }
        ultimo = m.end();
        n += 1;
    }
    if n == 0 {
        return (linha.to_string(), 0);
    }
    out.push_str(&linha[ultimo..]);
    (out, n)
}

/// The search that Trocar is allowed to apply. A later edit of the query
/// does not change this copy.
#[derive(Clone)]
struct BuscaFeita {
    padrao: Padrao,
    consulta: String,
    maiusculas: bool,
    palavra: bool,
    regex: bool,
    arquivos: std::collections::BTreeSet<String>,
    cortado: bool,
}

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/expressa/aula/ui/busca-projeto.ui")]
    pub struct PainelBusca {
        #[template_child]
        pub(super) consulta: TemplateChild<Entry>,
        #[template_child]
        pub(super) troca: TemplateChild<Entry>,
        #[template_child]
        pub(super) maiusculas: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) palavra: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) regex: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) lista: TemplateChild<ListBox>,
        #[template_child]
        pub(super) resumo: TemplateChild<Label>,
        #[template_child]
        pub(super) trocar: TemplateChild<Button>,
        pub(super) achados: RefCell<Vec<Achado>>,
        pub(super) busca: RefCell<Option<BuscaFeita>>,
        pub(super) ui: std::cell::OnceCell<std::rc::Weak<RefCell<crate::Ui>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PainelBusca {
        const NAME: &'static str = "ExpressaPainelBusca";
        type Type = super::PainelBusca;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_instance_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PainelBusca {
        fn dispose(&self) {
            self.dispose_template();
        }
    }

    impl WidgetImpl for PainelBusca {}
    impl BoxImpl for PainelBusca {}
}

glib::wrapper! {
    pub struct PainelBusca(ObjectSubclass<imp::PainelBusca>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

#[gtk::template_callbacks]
impl PainelBusca {
    pub(crate) fn new(ui: &UiRc) -> Self {
        crate::recursos::registrar();
        let painel: Self = glib::Object::new();
        painel.imp().ui.set(Rc::downgrade(ui)).unwrap();
        painel
    }

    fn ui(&self) -> Option<UiRc> {
        self.imp().ui.get()?.upgrade()
    }

    #[template_callback]
    fn buscar(&self) {
        if let Some(ui) = self.ui() {
            buscar_no_projeto(&ui, self);
        }
    }

    #[template_callback]
    fn trocar_no_projeto(&self) {
        if let Some(ui) = self.ui() {
            trocar_no_projeto(&ui, self);
        }
    }

    #[template_callback]
    fn abrir_resultado(&self, row: &gtk::ListBoxRow) {
        if let Some(ui) = self.ui() {
            self.abrir(&ui, row.index() as usize);
        }
    }

    fn consulta_atual(&self) -> (String, bool, bool, bool) {
        (
            self.imp().consulta.text().to_string(),
            self.imp().maiusculas.is_active(),
            self.imp().palavra.is_active(),
            self.imp().regex.is_active(),
        )
    }

    fn registrar(
        &self,
        padrao: Padrao,
        consulta: String,
        maiusculas: bool,
        palavra: bool,
        regex: bool,
        achados: Vec<Achado>,
        arquivos: usize,
        cortado: bool,
    ) {
        let nomes = achados.iter().map(|a| a.arquivo.clone()).collect();
        *self.imp().busca.borrow_mut() = Some(BuscaFeita {
            padrao,
            consulta,
            maiusculas,
            palavra,
            regex,
            arquivos: nomes,
            cortado,
        });
        self.mostrar(achados, arquivos, cortado);
        self.atualizar_troca();
    }

    #[template_callback]
    fn atualizar_troca(&self) {
        self.imp().trocar.set_sensitive(self.pode_trocar());
    }

    fn pode_trocar(&self) -> bool {
        let guard = self.imp().busca.borrow();
        let Some(busca) = guard.as_ref() else {
            return false;
        };
        if busca.cortado || busca.arquivos.is_empty() {
            return false;
        }
        let (consulta, maiusculas, palavra, regex) = self.consulta_atual();
        busca.consulta == consulta
            && busca.maiusculas == maiusculas
            && busca.palavra == palavra
            && busca.regex == regex
    }

    /// The pattern and files from the last search, when Trocar is still valid.
    fn busca_para_troca(&self) -> Result<BuscaFeita, &'static str> {
        let Some(busca) = self.imp().busca.borrow().clone() else {
            return Err("busque antes de trocar");
        };
        if busca.cortado {
            return Err("resultado cortado; refine a busca antes de trocar");
        }
        let (consulta, maiusculas, palavra, regex) = self.consulta_atual();
        let mesma = busca.consulta == consulta
            && busca.maiusculas == maiusculas
            && busca.palavra == palavra
            && busca.regex == regex;
        if !mesma {
            return Err("a busca mudou; busque de novo antes de trocar");
        }
        if busca.arquivos.is_empty() {
            return Err("busque antes de trocar");
        }
        Ok(busca)
    }

    /// Ctrl+Shift+F: focus the search, starting from the selected text.
    pub fn focar(&self, selecionado: Option<String>) {
        if let Some(s) = selecionado.filter(|s| !s.contains('\n') && !s.is_empty()) {
            self.imp().consulta.set_text(&s);
        }
        self.imp().consulta.grab_focus();
    }

    fn mostrar(&self, achados: Vec<Achado>, arquivos: usize, cortado: bool) {
        while let Some(row) = self.imp().lista.first_child() {
            self.imp().lista.remove(&row);
        }
        for a in &achados {
            let linha = a.texto.trim();
            let curta: String = linha.chars().take(160).collect();
            let rotulo = Label::new(Some(&format!("{}:{}  {curta}", a.arquivo, a.linha)));
            rotulo.set_xalign(0.0);
            rotulo.add_css_class("monospace");
            rotulo.set_ellipsize(gtk::pango::EllipsizeMode::End);
            self.imp().lista.append(&rotulo);
        }
        let n = achados.len();
        self.imp().resumo.set_text(&match n {
            0 => "nada encontrado".to_string(),
            _ if cortado => format!("primeiros {n} resultados (há mais; refine a busca)"),
            _ => format!("{n} resultado(s) em {arquivos} arquivo(s)"),
        });
        *self.imp().achados.borrow_mut() = achados;
    }

    fn abrir(&self, ui: &UiRc, i: usize) {
        let Some(a) = self.imp().achados.borrow().get(i).cloned() else {
            return;
        };
        goto_file_line(ui, &a.arquivo, a.linha);
        let Some(doc) = crate::doc_by_name(ui, &a.arquivo) else {
            return;
        };
        let linha = a.linha as i32 - 1;
        if let (Some(ini), Some(fim)) = (
            doc.buffer.iter_at_line_offset(linha, a.col_ini as i32),
            doc.buffer.iter_at_line_offset(linha, a.col_fim as i32),
        ) {
            doc.buffer.select_range(&ini, &fim);
        }
    }
}

/// What the worker needs: the texts of open tabs, and the files to read.
fn juntar(
    ui: &UiRc,
) -> (
    Vec<(String, String)>,
    Vec<String>,
    crate::store::Files,
    String,
) {
    let abertos: Vec<(String, String)> = all_docs(ui)
        .iter()
        .filter(|d| !d.is_untitled())
        .map(|d| (d.name(), d.text()))
        .collect();
    let u = ui.borrow();
    let outros = u
        .project_files
        .iter()
        .filter(|f| !abertos.iter().any(|(n, _)| n == *f))
        .cloned()
        .collect();
    (abertos, outros, u.files.clone(), u.project.clone())
}

fn buscar_no_projeto(ui: &UiRc, painel: &PainelBusca) {
    let (consulta, maiusculas, palavra, regex) = painel.consulta_atual();
    let padrao = match Padrao::new(&consulta, maiusculas, palavra, regex) {
        Ok(p) => p,
        Err(e) => {
            painel.imp().resumo.set_text(&e);
            return;
        }
    };
    let (abertos, outros, files, projeto) = juntar(ui);
    painel.imp().busca.replace(None);
    painel.imp().trocar.set_sensitive(false);
    painel.imp().resumo.set_text("procurando…");
    let painel = painel.clone();
    let padrao_ui = padrao.clone();
    em_segundo_plano(
        ui,
        move || {
            let mut achados = Vec::new();
            let mut arquivos = 0;
            let textos = abertos.into_iter().map(Ok).chain(
                outros
                    .into_iter()
                    .map(|f| files.read_file(&projeto, &f).map(|t| (f, t))),
            );
            // Binary or unreadable files are skipped.
            for (nome, texto) in textos.flatten() {
                if texto.len() > TAMANHO_MAXIMO {
                    continue;
                }
                let novos = procurar_em(&nome, &texto, &padrao);
                if !novos.is_empty() {
                    arquivos += 1;
                }
                achados.extend(novos);
                if achados.len() > ACHADOS_MAXIMO {
                    achados.truncate(ACHADOS_MAXIMO);
                    return (achados, arquivos, true);
                }
            }
            (achados, arquivos, false)
        },
        move |_, (achados, arquivos_n, cortado)| {
            painel.registrar(
                padrao_ui, consulta, maiusculas, palavra, regex, achados, arquivos_n, cortado,
            );
        },
    );
}

fn trocar_no_projeto(ui: &UiRc, painel: &PainelBusca) {
    let busca = match painel.busca_para_troca() {
        Ok(b) => b,
        Err(e) => {
            painel.imp().resumo.set_text(e);
            return;
        }
    };
    let por = painel.imp().troca.text().to_string();
    let quantos = painel.imp().achados.borrow().len();
    let n_arquivos = busca.arquivos.len();
    let dialogo = gtk::AlertDialog::builder()
        .modal(true)
        .message(format!(
            "Trocar {quantos} ocorrência(s) em {n_arquivos} arquivo(s)?",
        ))
        .detail(crate::atalhos::rotulo(
            "Os arquivos fechados são gravados agora. Os abertos mudam no editor \
             e ficam para você salvar (Ctrl+Z desfaz).",
        ))
        .buttons(["Cancelar", "Trocar"])
        .cancel_button(0)
        .default_button(1)
        .build();
    let window = ui.borrow().window.clone();
    let ui = Rc::clone(ui);
    let painel = painel.clone();
    dialogo.choose(Some(&window), None::<&gtk::gio::Cancellable>, move |r| {
        if r == Ok(1) {
            aplicar_troca(&ui, &painel, busca, por);
        }
    });
}

fn aplicar_troca(ui: &UiRc, painel: &PainelBusca, busca: BuscaFeita, por: String) {
    // Open tabs that the search listed: one undo step each, not saved yet.
    // The path stays out of the disk write even when this buffer no longer
    // matches, or grew past the search limit, so the tab is not overwritten.
    let mut nos_abertos = 0;
    let mut abertos = std::collections::BTreeSet::new();
    for d in all_docs(ui) {
        let Some(caminho) = d.path.borrow().clone() else {
            continue;
        };
        if !busca.arquivos.contains(&caminho) {
            continue;
        }
        abertos.insert(caminho);
        let texto = d.text();
        if texto.len() > TAMANHO_MAXIMO {
            continue;
        }
        let (novo, n) = trocar_em(&texto, &busca.padrao, &por);
        if n == 0 {
            continue;
        }
        nos_abertos += n;
        let linha = d.cursor().line();
        d.buffer.begin_user_action();
        // set_text starts an irreversible action, incompatible with this undo group.
        let (mut inicio, mut fim) = d.buffer.bounds();
        d.buffer.delete(&mut inicio, &mut fim);
        d.buffer.insert(&mut inicio, &novo);
        d.buffer.end_user_action();
        if let Some(it) = d.buffer.iter_at_line(linha) {
            d.buffer.place_cursor(&it);
        }
    }
    let fechados: Vec<String> = busca
        .arquivos
        .iter()
        .filter(|f| !abertos.contains(*f))
        .cloned()
        .collect();
    let (_, _, files, projeto) = juntar(ui);
    let p = busca.padrao;
    let painel = painel.clone();
    em_segundo_plano(
        ui,
        move || {
            let mut trocas = 0;
            let mut erros = Vec::new();
            let mut avisos = Vec::new();
            for f in fechados {
                let snapshot = match files.current_text(&projeto, &f) {
                    Ok(Some(snapshot)) => snapshot,
                    Ok(None) => continue,
                    Err(e) if erro_de_utf8(&e) => continue,
                    Err(e) => {
                        erros.push(format!("{f}: {e}"));
                        continue;
                    }
                };
                if snapshot.text.len() > TAMANHO_MAXIMO {
                    continue;
                }
                let (novo, n) = trocar_em(&snapshot.text, &p, &por);
                if n == 0 {
                    continue;
                }
                let expected = snapshot
                    .revision
                    .map(crate::store::Expected::Revision)
                    .unwrap_or(crate::store::Expected::Unversioned);
                match files.write_file(&projeto, &f, &novo, &expected) {
                    Ok(saved) => {
                        trocas += n;
                        if let Some(warning) = saved.warning {
                            avisos.push(format!("{f}: {warning}"));
                        }
                    }
                    Err(e) => erros.push(format!("{f}: {e}")),
                }
            }
            (trocas, erros, avisos)
        },
        move |ui, (trocas, erros, avisos)| {
            let mut msg = format!("trocou {} ocorrência(s)", trocas + nos_abertos);
            if nos_abertos > 0 {
                msg.push_str(" — salve as abas alteradas");
            }
            if !erros.is_empty() {
                msg.push_str(&format!("; não gravou: {}", erros.join(", ")));
            }
            if !avisos.is_empty() {
                msg.push_str(&format!("; avisos: {}", avisos.join(", ")));
            }
            set_status(ui, &msg);
            ui.borrow().file_cache.borrow_mut().clear();
            buscar_no_projeto(ui, &painel);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painel_busca_navega_e_troca_em_abas_e_arquivos() {
        use crate::gtk_test;
        gtk_test::run(|| {
            let (ui, dir, _app) = gtk_test::ui();
            let win = ui.borrow().window.clone();
            win.present();
            let fechado = dir.path().join("b.lep");
            std::fs::write(&fechado, "soma").unwrap();
            let doc = crate::open_doc(&ui, Some("a.lep".into()), "soma SOMA");
            ui.borrow_mut().project_files = vec!["a.lep".into(), "b.lep".into()];
            doc.buffer
                .select_range(&doc.buffer.start_iter(), &doc.buffer.iter_at_offset(4));
            gtk_test::activate_shortcut(
                &win,
                &crate::atalhos::acelerador("<Primary><Shift>f"),
                gtk::PropagationPhase::Bubble,
            );
            let painel = ui.borrow().busca.clone().unwrap();
            let p = painel.imp();
            assert_eq!(p.consulta.text(), "soma");
            assert!(!p.trocar.is_sensitive());
            p.consulta.emit_activate();
            gtk_test::spin_until(|| p.trocar.is_sensitive());
            assert_eq!(p.resumo.text(), "3 resultado(s) em 2 arquivo(s)");
            for opcao in [&p.maiusculas, &p.palavra, &p.regex] {
                opcao.set_active(true);
                assert!(!p.trocar.is_sensitive());
                opcao.set_active(false);
                assert!(p.trocar.is_sensitive());
            }
            let row = p.lista.row_at_index(1).unwrap();
            p.lista.emit_by_name::<()>("row-activated", &[&row]);
            let (a, b) = doc.buffer.selection_bounds().unwrap();
            assert_eq!(doc.buffer.text(&a, &b, false), "SOMA");
            p.consulta.set_text("SOMA");
            assert!(!p.trocar.is_sensitive());
            gtk_test::control::<Button>(win.upcast_ref(), "buscar_projeto").emit_clicked();
            gtk_test::spin_until(|| p.trocar.is_sensitive());
            p.troca.set_text("total");
            p.trocar.emit_clicked();
            let dialog = gtk_test::dialog_for(&win)
                .downcast::<gtk::Dialog>()
                .unwrap();
            dialog.response(gtk::ResponseType::Other(1));
            gtk_test::spin_until(|| p.resumo.text() == "nada encontrado");
            assert_eq!(std::fs::read_to_string(fechado).unwrap(), "total");
            assert_eq!(doc.text(), "total total");
            doc.buffer.undo();
            assert_eq!(doc.text(), "soma SOMA");
            gtk_test::dispose(&ui);
        });
    }

    #[test]
    fn sinais_do_template_nao_retem_painel() {
        crate::gtk_test::run(|| {
            let (ui, _dir, _app) = crate::gtk_test::ui();
            let painel = PainelBusca::new(&ui);
            let consulta = painel.imp().consulta.downgrade();
            let weak = painel.downgrade();
            drop(painel);
            assert!(weak.upgrade().is_none());
            assert!(consulta.upgrade().is_none());
            crate::gtk_test::dispose(&ui);
        });
    }

    fn p(q: &str, aa: bool, palavra: bool, re: bool) -> Padrao {
        Padrao::new(q, aa, palavra, re).unwrap()
    }

    #[test]
    fn acha_com_linha_e_colunas_em_caracteres() {
        let t = "nota = 1\nescreva(\"média\", nota)\n";
        let a = procurar_em("a.lep", t, &p("nota", false, false, false));
        assert_eq!(a.len(), 2);
        assert_eq!((a[1].linha, a[1].col_ini, a[1].col_fim), (2, 17, 21));
    }

    #[test]
    fn opcoes_maiusculas_palavra_e_regex() {
        let t = "Soma = soma + somatorio\n";
        assert_eq!(
            procurar_em("a", t, &p("soma", false, false, false)).len(),
            3
        );
        assert_eq!(procurar_em("a", t, &p("soma", true, false, false)).len(), 2);
        assert_eq!(procurar_em("a", t, &p("soma", false, true, false)).len(), 2);
        assert_eq!(
            procurar_em("a", t, &p("som[a-z]+", false, false, true)).len(),
            3
        );
        // Without regex, special characters are literal.
        assert_eq!(
            procurar_em("a", "x.y xzy", &p(".", false, false, false)).len(),
            1
        );
        assert!(Padrao::new("(", false, false, true).is_err());
        assert!(Padrao::new("", false, false, false).is_err());
    }

    #[test]
    fn troca_literal_ou_com_grupos() {
        let (t, n) = trocar_em("a = $1 + a", &p("a", true, true, false), "b$1");
        assert_eq!((t.as_str(), n), ("b$1 = $1 + b$1", 2));
        let (t, n) = trocar_em("nota1 nota2", &p(r"nota(\d)", true, false, true), "n$1");
        assert_eq!((t.as_str(), n), ("n1 n2", 2));
        let (t, n) = trocar_em("nada", &p("x", true, false, false), "y");
        assert_eq!((t.as_str(), n), ("nada", 0));
    }

    #[test]
    fn troca_respeita_as_linhas_como_a_busca() {
        let texto = "x\nx\n";
        let ancora = p("^x", true, false, true);
        assert_eq!(procurar_em("a.lep", texto, &ancora).len(), 2);
        let (t, n) = trocar_em(texto, &ancora, "y");
        assert_eq!((t.as_str(), n), ("y\ny\n", 2));

        let texto = "a \n b";
        let espacos = p(r"\s+", true, false, true);
        assert_eq!(procurar_em("a.lep", texto, &espacos).len(), 2);
        let (t, n) = trocar_em(texto, &espacos, "_");
        assert_eq!((t.as_str(), n), ("a_\n_b", 2));

        let (t, n) = trocar_em("a\r\nb\r\n", &p("^.", true, false, true), "z");
        assert_eq!((t.as_str(), n), ("z\r\nz\r\n", 2));

        let texto = "b\rb";
        let ancora = p("^b", true, false, true);
        assert_eq!(procurar_em("a.lep", texto, &ancora).len(), 1);
        let (t, n) = trocar_em(texto, &ancora, "Q");
        assert_eq!((t.as_str(), n), ("Q\rb", 1));

        let texto = "a\rb";
        let cr = p("\r", true, false, true);
        assert_eq!(procurar_em("a.lep", texto, &cr).len(), 1);
        let (t, n) = trocar_em(texto, &cr, "_");
        assert_eq!((t.as_str(), n), ("a_b", 1));
    }

    #[test]
    fn troca_ignora_casamento_vazio() {
        let estrela = p("a*", true, false, true);
        assert_eq!(procurar_em("a.lep", "ab", &estrela).len(), 1);
        let (t, n) = trocar_em("ab", &estrela, "Q");
        assert_eq!((t.as_str(), n), ("Qb", 1));
        let vazio = p("x*", true, false, true);
        assert!(procurar_em("a.lep", "ab", &vazio).is_empty());
        let (t, n) = trocar_em("ab", &vazio, "Q");
        assert_eq!((t.as_str(), n), ("ab", 0));
    }
}

fn erro_de_utf8(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("utf-8") || m.contains("utf8")
}
