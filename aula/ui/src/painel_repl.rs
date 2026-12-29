//! REPL tab of the bottom panel: try an expression without making a file.
//! The interpreter runs on its own thread (`CanalRepl`), so a slow line
//! never freezes the window, and Parar interrupts it.

use gtk::subclass::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use expressa::runtime::{
    CanalRepl, ConteudoRepl, EventoRepl, FimRepl, FluxoRepl, IdSessao, REPL_MAX_CODIGO, TextoRepl,
};
use gtk::glib;
use gtk::prelude::*;
use gtk::{Box as GtkBox, Button, ScrolledWindow, TemplateChild};

use crate::console::Console;

const INTERVALO_CONSULTA: Duration = Duration::from_millis(30);
const TEMPO_POR_QUADRO: Duration = Duration::from_millis(4);
const EVENTOS_POR_QUADRO: usize = 128;
const BYTES_POR_QUADRO: usize = 64 * 1024;
const MAX_CARACTERES_SAIDA: i32 = 256 * 1024;
const MAX_HISTORICO: usize = 100;

type Trechos = Vec<(FluxoRepl, String)>;

fn acrescentar(trechos: &mut Trechos, texto: String, fluxo: FluxoRepl) {
    if texto.is_empty() {
        return;
    }
    if let Some((anterior, conteudo)) = trechos.last_mut()
        && *anterior == fluxo
    {
        conteudo.push_str(&texto);
    } else {
        trechos.push((fluxo, texto));
    }
}

mod imp {
    use super::*;
    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/expressa/aula/ui/repl.ui")]
    pub struct PainelRepl {
        #[template_child]
        pub(super) rolagem: TemplateChild<ScrolledWindow>,
        #[template_child]
        pub(super) limpar: TemplateChild<Button>,
        pub(super) console: Console,
        pub(super) diretorio: RefCell<Option<PathBuf>>,
        pub(super) sessao: RefCell<Option<CanalRepl>>,
        pub(super) consulta: RefCell<Option<glib::SourceId>>,
        pub(super) stdout: RefCell<TextoRepl>,
        pub(super) stderr: RefCell<TextoRepl>,
        #[template_child]
        pub(super) btn_parar: TemplateChild<Button>,
        /// Lines typed so far of code that is not complete yet (`se x {`).
        pub(super) pendente: RefCell<String>,
        pub(super) historico: RefCell<Vec<String>>,
        /// Position while walking the history with ↑/↓ (`len` = new line).
        pub(super) no_historico: Cell<usize>,
        pub(super) rascunho: RefCell<String>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for PainelRepl {
        const NAME: &'static str = "ExpressaPainelRepl";
        type Type = super::PainelRepl;
        type ParentType = GtkBox;
        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_instance_callbacks();
        }
        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }
    impl ObjectImpl for PainelRepl {
        fn constructed(&self) {
            self.parent_constructed();
            let view = &self.console.view;
            view.set_left_margin(6);
            view.set_right_margin(6);
            view.set_top_margin(4);
            view.set_bottom_margin(4);
            view.buffer().set_enable_undo(false);

            self.rolagem.set_child(Some(view));
            self.btn_parar.set_tooltip_text(Some(&format!(
                "Interrompe a avaliação atual ({})",
                crate::atalhos::nome_acelerador("<Control>c")
            )));

            self.limpar.set_tooltip_text(Some(&format!(
                "Limpa o histórico visível ({})",
                crate::atalhos::nome_acelerador(crate::atalhos::LIMPAR_REPL)
            )));

            self.obj().abrir_prompt();
            self.obj().configurar_teclas();
        }
        fn dispose(&self) {
            if let Some(fonte) = self.consulta.borrow_mut().take() {
                fonte.remove();
            }
            self.sessao.borrow_mut().take();
            self.dispose_template();
        }
    }
    impl WidgetImpl for PainelRepl {}
    impl BoxImpl for PainelRepl {}
}
glib::wrapper! {
pub struct PainelRepl(ObjectSubclass<imp::PainelRepl>)
@extends GtkBox, gtk::Widget,
@implements gtk::Accessible,gtk::Buildable,gtk::ConstraintTarget,gtk::Orientable;
}
#[gtk::template_callbacks]
impl PainelRepl {
    pub fn new() -> Self {
        crate::recursos::registrar();
        glib::Object::new()
    }
    #[template_callback]
    fn parar_e_focar(&self) {
        self.parar();
        self.focar();
    }
    #[template_callback]
    fn limpar_e_focar(&self) {
        self.imp().console.clear_scrollback();
        self.focar();
    }
    /// The interpreter and its 30 ms poll start on the first use, not with the window.
    pub fn garantir(&self) {
        if self.imp().sessao.borrow().is_none() {
            self.iniciar();
        }
    }

    pub fn set_dark(&self, dark: bool) {
        self.imp().console.set_dark(dark);
    }

    pub fn focar(&self) {
        self.imp().console.view.grab_focus();
    }

    pub fn definir_diretorio(&self, diretorio: Option<PathBuf>) {
        if *self.imp().diretorio.borrow() == diretorio {
            return;
        }
        self.imp().diretorio.replace(diretorio);
        let tem_sessao = self.imp().sessao.borrow().is_some();
        if tem_sessao {
            self.resetar_sessao("— projeto trocado: as variáveis foram esquecidas —\n");
        }
    }

    fn escrever(&self, texto: &str, fluxo: FluxoRepl) {
        match fluxo {
            FluxoRepl::Stdout => self.imp().console.stdout(texto),
            FluxoRepl::Stderr => self.imp().console.stderr(texto),
        }
        let buffer = self.imp().console.view.buffer();
        self.imp().console.trim_scrollback(MAX_CARACTERES_SAIDA);
        self.imp()
            .console
            .view
            .scroll_to_iter(&mut buffer.end_iter(), 0.0, false, 0.0, 0.0);
    }

    fn ocupado(&self) -> bool {
        self.imp()
            .sessao
            .borrow()
            .as_ref()
            .is_some_and(|s| s.pendentes() > 0)
    }

    fn abrir_prompt(&self) {
        let prompt = if self.imp().pendente.borrow().is_empty() {
            "expressa> "
        } else {
            "       … "
        };
        self.imp().console.begin_command(prompt);
        self.imp().console.trim_scrollback(MAX_CARACTERES_SAIDA);
    }

    fn enviar(&self) {
        let Some(entrada) = self.imp().console.input_text() else {
            return;
        };
        if self.ocupado() {
            if entrada.len() <= REPL_MAX_CODIGO {
                self.imp().console.commit_input();
            } else {
                self.imp().console.view.error_bell();
            }
            return;
        }
        let entrada = entrada.replace("\r\n", "\n").replace('\r', "\n");
        if self.imp().pendente.borrow().len() + entrada.len() + 1 > REPL_MAX_CODIGO {
            self.imp().console.view.error_bell();
            return;
        }
        self.garantir();
        if self.imp().sessao.borrow().is_none() {
            return;
        }
        self.imp().console.commit_input();
        let mut codigo = std::mem::take(&mut *self.imp().pendente.borrow_mut());
        if codigo.is_empty() && matches!(entrada.trim(), "limpe" | "cls" | "limpe_tela") {
            self.imp().console.clear();
            self.resetar_historico();
            self.abrir_prompt();
            return;
        }
        codigo.push_str(&entrada);
        codigo.push('\n');
        if expressa::parser::needs_more_input(&codigo) {
            *self.imp().pendente.borrow_mut() = codigo;
            self.abrir_prompt();
            return;
        }
        if codigo.trim().is_empty() {
            self.resetar_historico();
            self.abrir_prompt();
            return;
        }
        let resultado = self
            .imp()
            .sessao
            .borrow_mut()
            .as_mut()
            .unwrap()
            .enviar(codigo.clone());
        if let Err(erro) = resultado {
            self.escrever(&format!("{erro}\n"), FluxoRepl::Stderr);
            self.abrir_prompt();
            self.imp()
                .console
                .replace_input(codigo.trim_end_matches('\n'));
        } else {
            codigo.pop();
            let mut historico = self.imp().historico.borrow_mut();
            if historico.last() != Some(&codigo) {
                historico.push(codigo);
                if historico.len() > MAX_HISTORICO {
                    historico.remove(0);
                }
            }
        }
        self.resetar_historico();
        self.atualizar_parada();
    }

    fn resetar_historico(&self) {
        self.imp()
            .no_historico
            .set(self.imp().historico.borrow().len());
        self.imp().rascunho.borrow_mut().clear();
    }

    fn iniciar(&self) {
        let sessao = match self.imp().diretorio.borrow().clone() {
            Some(diretorio) => CanalRepl::em_diretorio(diretorio),
            None => CanalRepl::nova(),
        };
        match sessao {
            Ok(sessao) => {
                let id = sessao.id();
                *self.imp().sessao.borrow_mut() = Some(sessao);
                let p = self.downgrade();
                let fonte = glib::timeout_add_local(INTERVALO_CONSULTA, move || {
                    let Some(p) = p.upgrade() else {
                        return glib::ControlFlow::Break;
                    };
                    let continuar = p.drenar(id);
                    if continuar == glib::ControlFlow::Break
                        && p.imp()
                            .sessao
                            .borrow()
                            .as_ref()
                            .is_some_and(|s| s.id() == id)
                    {
                        p.imp().consulta.borrow_mut().take();
                    }
                    continuar
                });
                *self.imp().consulta.borrow_mut() = Some(fonte);
            }
            Err(e) => {
                self.imp().console.cancel_input();
                self.escrever(
                    &format!("não foi possível iniciar o REPL: {e}\n"),
                    FluxoRepl::Stderr,
                );
            }
        }
    }

    fn atualizar_parada(&self) {
        self.imp().btn_parar.set_sensitive(self.ocupado());
    }

    /// One source per session. Work, transfer size and display memory are bounded
    /// independently; even an infinite printer must yield to the GTK main loop.
    fn drenar(&self, id: IdSessao) -> glib::ControlFlow {
        if !self
            .imp()
            .sessao
            .borrow()
            .as_ref()
            .is_some_and(|s| s.id() == id)
        {
            return glib::ControlFlow::Break;
        }
        let inicio = Instant::now();
        let mut bytes = 0;
        let mut trechos = Trechos::new();
        let mut continuar = glib::ControlFlow::Continue;
        let mut terminou_avaliacao = false;
        for _ in 0..EVENTOS_POR_QUADRO {
            if inicio.elapsed() >= TEMPO_POR_QUADRO || bytes >= BYTES_POR_QUADRO {
                break;
            }
            let evento = self.imp().sessao.borrow_mut().as_mut().unwrap().receber();
            match evento {
                Ok(evento) => {
                    bytes += match &evento.conteudo {
                        ConteudoRepl::Saida { bytes, .. } => bytes.len(),
                        ConteudoRepl::Resultado(Ok(Some(s)) | Err(s)) => s.len(),
                        _ => 0,
                    };
                    terminou_avaliacao |= matches!(evento.conteudo, ConteudoRepl::Resultado(_));
                    if self.mostrar(evento, &mut trechos) {
                        continuar = glib::ControlFlow::Break;
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.terminar_texto(&mut trechos);
                    acrescentar(
                        &mut trechos,
                        "a sessão do REPL foi desconectada; aperte Reiniciar\n".into(),
                        FluxoRepl::Stderr,
                    );
                    self.imp().sessao.borrow_mut().as_mut().unwrap().encerrar();
                    self.imp().console.cancel_input();
                    continuar = glib::ControlFlow::Break;
                    break;
                }
            }
        }
        self.escrever_trechos(&mut trechos);
        if terminou_avaliacao && continuar == glib::ControlFlow::Continue {
            self.abrir_prompt();
        }
        self.atualizar_parada();
        continuar
    }

    fn escrever_trechos(&self, trechos: &mut Trechos) {
        for (fluxo, texto) in trechos.drain(..) {
            self.escrever(&texto, fluxo);
        }
    }

    fn terminar_texto(&self, trechos: &mut Trechos) {
        acrescentar(
            trechos,
            self.imp().stdout.borrow_mut().terminar(),
            FluxoRepl::Stdout,
        );
        acrescentar(
            trechos,
            self.imp().stderr.borrow_mut().terminar(),
            FluxoRepl::Stderr,
        );
    }

    /// Returns true on termination. Reject events from an earlier session.
    fn mostrar(&self, evento: EventoRepl, trechos: &mut Trechos) -> bool {
        if !self
            .imp()
            .sessao
            .borrow()
            .as_ref()
            .is_some_and(|s| s.id() == evento.sessao)
        {
            return false;
        }
        match evento.conteudo {
            ConteudoRepl::Saida { fluxo, bytes } => {
                let decoder = match fluxo {
                    FluxoRepl::Stdout => &self.imp().stdout,
                    FluxoRepl::Stderr => &self.imp().stderr,
                };
                acrescentar(trechos, decoder.borrow_mut().decodificar(&bytes), fluxo);
            }
            ConteudoRepl::Entrada { prompt, resposta } => {
                self.terminar_texto(trechos);
                self.escrever_trechos(trechos);
                self.imp().console.begin_input(&prompt, resposta);
                self.imp().console.trim_scrollback(MAX_CARACTERES_SAIDA);
            }
            ConteudoRepl::Resultado(resultado) => {
                self.imp().console.cancel_input();
                self.terminar_texto(trechos);
                match resultado {
                    Ok(Some(valor)) => {
                        acrescentar(trechos, format!("{valor}\n"), FluxoRepl::Stdout)
                    }
                    Ok(None) => {}
                    Err(e) => acrescentar(trechos, format!("{e}\n"), FluxoRepl::Stderr),
                }
            }
            ConteudoRepl::Terminou(fim) => {
                self.terminar_texto(trechos);
                let (texto, fluxo) = match fim {
                    FimRepl::Saida(code) => (
                        format!("sessão encerrada (código {code}); aperte Reiniciar\n"),
                        FluxoRepl::Stdout,
                    ),
                    FimRepl::Encerrada => (
                        "sessão encerrada; aperte Reiniciar\n".into(),
                        FluxoRepl::Stdout,
                    ),
                    FimRepl::Falha(e) => (
                        format!("falha na sessão: {e}; aperte Reiniciar\n"),
                        FluxoRepl::Stderr,
                    ),
                };
                acrescentar(trechos, texto, fluxo);
                self.imp().console.cancel_input();
                return true;
            }
        }
        false
    }

    fn parar(&self) {
        if let Some(sessao) = self.imp().sessao.borrow().as_ref() {
            sessao.parar();
        }
    }

    /// Called only on confirmed window close or panel disposal, not on tab hide.
    pub fn encerrar(&self) {
        if let Some(fonte) = self.imp().consulta.borrow_mut().take() {
            fonte.remove();
        }
        self.imp().sessao.borrow_mut().take();
        self.imp().btn_parar.set_sensitive(false);
        self.imp().console.cancel_input();
    }

    #[template_callback]
    fn reiniciar(&self) {
        self.resetar_sessao("— sessão nova: as variáveis foram esquecidas —\n");
        self.iniciar();
        self.focar();
    }

    fn resetar_sessao(&self, mensagem: &str) {
        self.encerrar();
        self.imp().pendente.borrow_mut().clear();
        *self.imp().stdout.borrow_mut() = TextoRepl::default();
        *self.imp().stderr.borrow_mut() = TextoRepl::default();
        self.resetar_historico();
        self.imp().console.finish_output();
        self.escrever(mensagem, FluxoRepl::Stdout);
        self.abrir_prompt();
    }

    fn configurar_teclas(&self) {
        let teclas = gtk::ShortcutController::new();
        teclas.set_propagation_phase(gtk::PropagationPhase::Capture);
        for tecla in ["Return", "KP_Enter"] {
            let p = self.downgrade();
            crate::add_shortcut_if(&teclas, tecla, move || {
                if let Some(p) = p.upgrade() {
                    p.enviar();
                }
                true
            });
        }
        for (tecla, passo) in [("Up", -1), ("Down", 1)] {
            let p = self.downgrade();
            crate::add_shortcut_if(&teclas, tecla, move || {
                p.upgrade().is_some_and(|p| {
                    if p.ocupado()
                        || !p.imp().pendente.borrow().is_empty()
                        || !p.imp().console.history_key_at_boundary(passo < 0)
                    {
                        return false;
                    }
                    p.andar_no_historico(passo);
                    true
                })
            });
        }
        let p = self.downgrade();
        crate::add_shortcut_if(&teclas, "<Control>c", move || {
            p.upgrade().is_some_and(|p| {
                if !crate::atalhos::MACOS && p.imp().console.view.buffer().has_selection() {
                    return false;
                }
                p.interromper();
                true
            })
        });
        let p = self.downgrade();
        crate::add_shortcut_if(&teclas, crate::atalhos::LIMPAR_REPL, move || {
            if let Some(p) = p.upgrade() {
                p.imp().console.clear_scrollback();
            }
            true
        });
        self.imp().console.view.add_controller(teclas);

        let p = self.downgrade();
        let clique = gtk::GestureClick::new();
        clique.set_button(1);
        clique.connect_released(move |_, _, _, _| {
            if let Some(p) = p.upgrade()
                && !p.imp().console.view.buffer().has_selection()
            {
                p.imp().console.keep_cursor_in_input();
            }
        });
        self.imp().console.view.add_controller(clique);
    }

    fn interromper(&self) {
        if self.ocupado() {
            self.parar();
        } else if self.imp().console.commit_input() {
            self.imp().pendente.borrow_mut().clear();
            self.resetar_historico();
            self.escrever("^C\n", FluxoRepl::Stdout);
            self.abrir_prompt();
        }
    }

    fn andar_no_historico(&self, passo: i32) {
        let historico = self.imp().historico.borrow();
        let atual = self.imp().no_historico.get();
        let novo = atual
            .saturating_add_signed(passo as isize)
            .min(historico.len());
        if novo == atual {
            return;
        }
        if atual == historico.len() {
            *self.imp().rascunho.borrow_mut() = self.imp().console.input_text().unwrap_or_default();
        }
        self.imp().no_historico.set(novo);
        let rascunho = self.imp().rascunho.borrow();
        self.imp()
            .console
            .replace_input(historico.get(novo).unwrap_or(&rascunho));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::{Label, Orientation, TextView};
    use std::rc::Rc;

    /// Runs the GTK loop until `pronto` or a few seconds pass.
    fn girar_ate(pronto: impl Fn() -> bool) {
        let ctx = glib::MainContext::default();
        let fim = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !pronto() && std::time::Instant::now() < fim {
            ctx.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(pronto(), "GTK REPL interaction did not complete");
    }

    fn texto(p: &PainelRepl) -> String {
        let b = p.imp().console.view.buffer();
        b.text(&b.start_iter(), &b.end_iter(), false).to_string()
    }

    fn digitar(p: &PainelRepl, linha: &str) {
        assert!(p.imp().console.is_reading(), "no REPL prompt for {linha}");
        p.imp().console.replace_input(linha);
        p.enviar();
    }

    fn esperando(p: &PainelRepl) -> usize {
        p.imp()
            .sessao
            .borrow()
            .as_ref()
            .map_or(0, CanalRepl::pendentes)
    }

    #[test]
    fn repl_usa_diretorio_do_projeto_local_ao_abrir_trocar_e_reiniciar() {
        crate::gtk_test::run(|| {
            let app = gtk::Application::builder()
                .application_id("dev.expressa.aula.tests.repl.projeto")
                .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
                .build();
            app.register(None::<&gtk::gio::Cancellable>).unwrap();
            let ui = crate::build_ui_state(&app, false);
            let p = ui.borrow().repl.clone();
            let primeiro = tempfile::tempdir().unwrap();
            let segundo = tempfile::tempdir().unwrap();
            let a = primeiro.path().canonicalize().unwrap();
            let b = segundo.path().canonicalize().unwrap();
            std::fs::write(a.join("dados.txt"), "projeto inicial\n").unwrap();
            std::fs::write(b.join("dados.txt"), "outro projeto\n").unwrap();
            std::fs::write(b.join("modulo.lep"), "resposta = 42\n").unwrap();

            crate::apply_local(&ui, a.clone());
            digitar(&p, "importe \"arquivo\"");
            girar_ate(|| esperando(&p) == 0);
            digitar(&p, "escreva(pasta_atual())");
            girar_ate(|| esperando(&p) == 0);
            assert!(
                texto(&p).ends_with(&format!("{}\nexpressa> \n", a.display())),
                "{}",
                texto(&p)
            );
            digitar(&p, "valor = leia_arquivo(\"dados.txt\")[0]");
            girar_ate(|| esperando(&p) == 0);
            digitar(&p, "valor");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).ends_with("\"projeto inicial\"\nexpressa> \n"));

            crate::apply_local(&ui, b.clone());
            digitar(&p, "importe \"arquivo\"");
            girar_ate(|| esperando(&p) == 0);
            digitar(&p, "leia_arquivo(\"dados.txt\")[0]");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).ends_with("\"outro projeto\"\nexpressa> \n"));
            digitar(&p, "valor");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).contains("não definida"));

            p.imp().limpar.emit_clicked();
            assert!(!texto(&p).contains("não definida"));
            let window = ui.borrow().window.clone();
            crate::gtk_test::control::<Button>(window.upcast_ref(), "reiniciar").emit_clicked();
            assert!(texto(&p).contains("sessão nova"));
            digitar(&p, "m = importe \"./modulo\"");
            girar_ate(|| esperando(&p) == 0);
            digitar(&p, "m::resposta");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).ends_with("42\nexpressa> \n"));
            let janela = ui.borrow().window.clone();
            janela.destroy();
        });
    }

    #[test]
    fn printing_streams_live_and_stop_then_next_command_work_under_saturation() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            // Large, newline-free chunks also exercise the character cap.
            let codigo = format!(
                "enquanto verdadeiro {{ escreva(\"{}\") }}",
                "ação".repeat(1024)
            );
            digitar(&p, &codigo);
            let ticks = Rc::new(Cell::new(0));
            let t = ticks.clone();
            let heartbeat = glib::timeout_add_local(Duration::from_millis(1), move || {
                t.set(t.get() + 1);
                glib::ControlFlow::Continue
            });
            girar_ate(|| p.imp().console.view.buffer().char_count() == MAX_CARACTERES_SAIDA);
            assert!(ticks.get() > 2, "output starved the GTK main loop");
            assert_eq!(esperando(&p), 1, "printing loop unexpectedly finished");
            assert!(texto(&p).contains("açãoação"));
            assert!(!texto(&p).contains('�'));
            assert!(p.imp().btn_parar.is_sensitive());
            p.imp().btn_parar.emit_clicked();
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).contains("interrompido"));
            assert!(!p.imp().btn_parar.is_sensitive());
            digitar(&p, "2 + 2");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).ends_with("4\nexpressa> \n"));
            assert!(p.imp().console.view.buffer().char_count() <= MAX_CARACTERES_SAIDA);
            heartbeat.remove();
        });
    }

    #[test]
    fn repeated_restart_rejects_old_callbacks_and_does_not_mix_new_input_or_counts() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            p.garantir();
            for _ in 0..4 {
                let antiga = p.imp().sessao.borrow().as_ref().unwrap().id();
                digitar(&p, "enquanto verdadeiro { escreva(\"ANTIGA\") }");
                girar_ate(|| texto(&p).ends_with("ANTIGA\n"));
                p.reiniciar();
                assert_ne!(p.imp().sessao.borrow().as_ref().unwrap().id(), antiga);
                assert_eq!(esperando(&p), 0);
                digitar(&p, "x = 40");
                girar_ate(|| esperando(&p) == 0);
                digitar(&p, "x + 2");
                assert_eq!(p.drenar(antiga), glib::ControlFlow::Break);
                assert_eq!(
                    esperando(&p),
                    1,
                    "stale callback changed new session counts"
                );
                girar_ate(|| esperando(&p) == 0);
                let texto = texto(&p);
                let nova = texto.rsplit("— sessão nova:").next().unwrap();
                assert!(nova.ends_with("42\nexpressa> \n"), "{nova}");
                assert!(
                    !nova.contains("ANTIGA"),
                    "old output entered the new session"
                );
                assert!(p.imp().consulta.borrow().is_some());
            }
            // An incomplete command and UTF-8 prefix also belong to their session.
            digitar(&p, "se verdadeiro {");
            p.imp().stdout.borrow_mut().decodificar(&[0xc3]);
            p.reiniciar();
            assert!(p.imp().pendente.borrow().is_empty());
            assert!(texto(&p).ends_with("expressa> \n"));
            digitar(&p, "x");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).contains("não definida"));
            assert!(!texto(&p).contains('�'));
        });
    }

    #[test]
    fn scrollback_limits_keep_the_tail_and_stderr_stays_distinct() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            p.imp().console.clear();
            p.escrever(
                &format!("{}fim\n", "antigo\n".repeat(6000)),
                FluxoRepl::Stdout,
            );
            assert!(p.imp().console.view.buffer().line_count() <= 5000);
            assert!(texto(&p).ends_with("fim\n"));
            p.escrever(
                &format!("{}fim", "á".repeat(MAX_CARACTERES_SAIDA as usize)),
                FluxoRepl::Stdout,
            );
            assert_eq!(
                p.imp().console.view.buffer().char_count(),
                MAX_CARACTERES_SAIDA
            );
            assert!(texto(&p).ends_with("fim"));
            p.abrir_prompt();
            digitar(&p, "escreva(\"normal\")");
            girar_ate(|| esperando(&p) == 0);
            digitar(&p, "escreva_erro(\"atenção\")");
            girar_ate(|| esperando(&p) == 0);
            let b = p.imp().console.view.buffer();
            let erro = b.tag_table().lookup("stderr").unwrap();
            let (normal, _) = b
                .start_iter()
                .forward_search("normal\n", gtk::TextSearchFlags::TEXT_ONLY, None)
                .unwrap();
            let (aviso, _) = b
                .start_iter()
                .forward_search("atenção\n", gtk::TextSearchFlags::TEXT_ONLY, None)
                .unwrap();
            assert!(!normal.has_tag(&erro));
            assert!(aviso.has_tag(&erro));
        });
    }

    #[test]
    fn quit_stops_polling_and_restart_accepts_input_again() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            digitar(&p, "saia(7)");
            assert!(!p.imp().console.is_reading());
            girar_ate(|| p.imp().consulta.borrow().is_none());
            assert_eq!(esperando(&p), 0);
            assert!(!p.imp().console.view.is_editable());
            assert!(!p.imp().btn_parar.is_sensitive());
            assert!(texto(&p).contains("código 7"));
            p.reiniciar();
            digitar(&p, "6 * 7");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).ends_with("42\nexpressa> \n"));
            assert!(p.imp().console.view.is_editable());
            p.encerrar();
            assert!(p.imp().consulta.borrow().is_none());
            assert!(p.imp().sessao.borrow().is_none());
            let fraco = p.downgrade();
            drop(p);
            assert!(fraco.upgrade().is_none(), "polling retained the panel");
        });
    }

    #[test]
    fn destroying_the_ide_window_cancels_the_repl_even_when_ui_state_is_retained() {
        crate::gtk_test::run(|| {
            let app = gtk::Application::builder()
                .application_id("dev.expressa.aula.tests.repl")
                .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
                .build();
            app.register(None::<&gtk::gio::Cancellable>).unwrap();
            let ui = crate::build_ui_state(&app, false);
            let p = ui.borrow().repl.clone();
            ui.borrow().window.present();
            girar_ate(|| ui.borrow().window.is_mapped());
            digitar(&p, "enquanto verdadeiro { escreva(\"ativo\") }");
            girar_ate(|| texto(&p).ends_with("ativo\n"));
            ui.borrow().window.destroy();
            assert!(p.imp().sessao.borrow().is_none());
            assert!(p.imp().consulta.borrow().is_none());
            assert!(!p.imp().console.view.is_editable());
        });
    }

    #[test]
    fn dropping_an_active_panel_removes_its_polling_source() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            digitar(&p, "enquanto verdadeiro { escreva(\"ativo\") }");
            girar_ate(|| texto(&p).ends_with("ativo\n"));
            let fonte = glib::MainContext::default()
                .find_source_by_id(p.imp().consulta.borrow().as_ref().unwrap())
                .unwrap();
            let fraco = p.downgrade();
            drop(p);
            assert!(fraco.upgrade().is_none());
            assert!(fonte.is_destroyed());
        });
    }

    #[test]
    fn worker_disconnection_is_visible_and_restart_recovers() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            digitar(&p, "enquanto verdadeiro { escreva(\"ativo\") }");
            girar_ate(|| texto(&p).ends_with("ativo\n"));
            // Simulate a worker disappearing without delivering a terminal event.
            p.imp().sessao.borrow_mut().as_mut().unwrap().encerrar();
            girar_ate(|| p.imp().consulta.borrow().is_none());
            assert!(texto(&p).contains("desconectada; aperte Reiniciar"));
            assert_eq!(esperando(&p), 0);
            assert!(!p.imp().console.view.is_editable());
            p.reiniciar();
            digitar(&p, "42");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).ends_with("42\nexpressa> \n"));
        });
    }

    #[test]
    fn repl_input_stays_above_status_bar_when_bottom_pane_is_collapsed() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            let notebook = gtk::Notebook::new();
            notebook.append_page(&p, Some(&Label::new(Some("REPL"))));
            let editor = ScrolledWindow::builder().child(&TextView::new()).build();
            let pane = crate::editor_panes(&editor, &notebook);
            pane.set_vexpand(true);
            let status = Label::new(Some("status"));
            let root = GtkBox::new(Orientation::Vertical, 6);
            root.append(&pane);
            root.append(&status);
            let window = gtk::Window::builder()
                .default_width(800)
                .default_height(360)
                .child(&root)
                .build();
            window.present();
            girar_ate(|| p.imp().console.view.is_mapped() && pane.height() > 0);
            pane.set_position(i32::MAX);
            // Process a frame after forcing the bottom pane to its smallest size.
            let allocated = Rc::new(Cell::new(false));
            let ready = allocated.clone();
            pane.add_tick_callback(move |_, _| {
                ready.set(true);
                glib::ControlFlow::Break
            });
            girar_ate(|| allocated.get());
            let input = p.imp().console.view.compute_bounds(&window).unwrap();
            let bar = status.compute_bounds(&window).unwrap();
            let min_height = 56;
            let visible = input.y() >= 0.0
                && input.y() + input.height() <= bar.y()
                && input.height() >= min_height as f32;
            window.close();
            assert!(
                visible,
                "REPL input {input:?} (minimum height {min_height}) overlaps status {bar:?}"
            );
        });
    }

    #[test]
    fn repl_no_painel() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            digitar(&p, "x = 20");
            girar_ate(|| esperando(&p) == 0);
            digitar(&p, "se x > 10 {");
            assert!(texto(&p).ends_with("       … \n"));
            digitar(&p, "  escreva(\"grande\")");
            digitar(&p, "}");
            girar_ate(|| esperando(&p) == 0);
            digitar(&p, "x + 1");
            girar_ate(|| texto(&p).contains("21"));
            let t = texto(&p);
            assert!(t.contains("grande\n"), "{t}");
            assert!(t.contains("21\n"), "{t}");

            // An endless line, then Parar: the panel gets the error back.
            digitar(&p, "enquanto verdadeiro { x = 1 }");
            p.parar();
            girar_ate(|| texto(&p).contains("interrompido"));
            assert!(texto(&p).contains("interrompido"), "{}", texto(&p));

            // Reiniciar forgets the names.
            p.reiniciar();
            digitar(&p, "x");
            girar_ate(|| texto(&p).contains("não definida"));
            assert!(texto(&p).contains("não definida"), "{}", texto(&p));
        });
    }

    #[test]
    fn inline_prompt_protects_scrollback_and_recalls_whole_blocks() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            let buffer = p.imp().console.view.buffer();
            let inicial = texto(&p);
            buffer.insert(&mut buffer.start_iter(), "edita");
            assert_eq!(texto(&p), inicial);
            assert!(buffer.insert_interactive_at_cursor("se verdadeiro {", true));
            assert_eq!(
                p.imp().console.input_text().as_deref(),
                Some("se verdadeiro {")
            );
            p.enviar();
            digitar(&p, "  escreva(\"bloco\")");
            digitar(&p, "}");
            girar_ate(|| esperando(&p) == 0);
            let anterior = texto(&p);
            buffer.delete(&mut buffer.start_iter(), &mut buffer.end_iter());
            assert_eq!(texto(&p), anterior);

            p.imp().console.replace_input("rascunho");
            p.andar_no_historico(-1);
            let bloco = "se verdadeiro {\n  escreva(\"bloco\")\n}";
            assert_eq!(p.imp().console.input_text().as_deref(), Some(bloco));
            p.andar_no_historico(1);
            assert_eq!(p.imp().console.input_text().as_deref(), Some("rascunho"));
            p.imp().console.clear_scrollback();
            assert_eq!(texto(&p), "expressa> rascunho\n");
            p.interromper();
            assert!(texto(&p).ends_with("^C\nexpressa> \n"));
            digitar(&p, "se verdadeiro {");
            p.interromper();
            assert!(p.imp().pendente.borrow().is_empty());
        });
    }

    #[test]
    fn leia_reads_at_the_output_cursor_without_adding_answers_to_history() {
        crate::gtk_test::run(|| {
            let p = PainelRepl::new();
            digitar(&p, "nome = leia(\"Nome?\")");
            girar_ate(|| p.imp().console.is_reading());
            assert!(texto(&p).ends_with("Nome? \n"));
            let buffer = p.imp().console.view.buffer();
            assert!(buffer.insert_interactive_at_cursor("João", true));
            p.enviar();
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).contains("Nome? João\n"));
            assert_eq!(
                p.imp().historico.borrow().as_slice(),
                ["nome = leia(\"Nome?\")"]
            );
            digitar(&p, "nome");
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).ends_with("\"João\"\nexpressa> \n"));

            digitar(&p, "leia(\"Cancelar?\")");
            girar_ate(|| p.imp().console.is_reading());
            p.interromper();
            girar_ate(|| esperando(&p) == 0);
            assert!(texto(&p).contains("interrompido"));
            assert!(texto(&p).ends_with("expressa> \n"));
        });
    }
}
