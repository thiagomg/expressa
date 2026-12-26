use std::{cell::Cell, rc::Rc, time::Duration};

use gtk::{Box as GtkBox, Button, LinkButton, gio, glib, prelude::*};
use semver::Version;

const ENDPOINT: &str = "https://expressa.blogaro.com.br/updates/latest/";
const LIMITE_RESPOSTA: usize = 4096;

#[derive(Debug, PartialEq)]
enum Resultado {
    Atual,
    Disponivel(Version),
}

pub(crate) fn instalar(layout: &crate::Principal, startup: bool) {
    let endpoint = std::env::var("EXPRESSA_UPDATE_URL").unwrap_or_else(|_| ENDPOINT.into());
    instalar_em(layout, startup, endpoint);
}

fn instalar_em(layout: &crate::Principal, startup: bool, endpoint: String) {
    let janela: gtk::ApplicationWindow = layout.get("janela");
    let linha: GtkBox = layout.get("aviso_atualizacao");
    let link: LinkButton = layout.get("link_atualizacao");
    let mensagem: gtk::Label = layout.get("mensagem_atualizacao");
    let fechar: Button = layout.get("dispensar_atualizacao");
    fechar.connect_clicked(glib::clone!(
        #[weak]
        linha,
        move |_| linha.set_visible(false)
    ));

    // A consulta manual pode antecipar a automática ou aproveitar a que já está em curso.
    #[derive(Clone, Copy, PartialEq)]
    enum Estado {
        Inicial,
        Consultando,
        Concluida,
    }
    let estado = Rc::new(Cell::new(Estado::Inicial));
    let verificar = Rc::new(move |manual: bool| {
        if !manual && estado.get() != Estado::Inicial {
            return;
        }
        if manual {
            link.set_visible(false);
            mensagem.set_text("Verificando atualizações…");
            mensagem.set_visible(true);
            linha.set_visible(true);
        }
        if estado.replace(Estado::Consultando) == Estado::Consultando {
            return;
        }
        let estado = estado.clone();
        let endpoint = endpoint.clone();
        let linha = linha.downgrade();
        let mensagem = mensagem.downgrade();
        let link = link.downgrade();
        glib::MainContext::default().spawn_local(async move {
            let resultado = gio::spawn_blocking(move || buscar_versao(&endpoint)).await;
            estado.set(Estado::Concluida);
            let (Some(linha), Some(mensagem), Some(link)) =
                (linha.upgrade(), mensagem.upgrade(), link.upgrade())
            else {
                return;
            };
            match resultado {
                Ok(Some(Resultado::Disponivel(versao))) => {
                    // Respeite o fechamento do aviso durante a consulta manual.
                    if !mensagem.get_visible() {
                        linha.set_visible(true);
                    }
                    mensagem.set_visible(false);
                    link.set_label(&format!("Expressa {versao} disponível — Baixar"));
                    link.set_visible(true);
                }
                Ok(Some(Resultado::Atual)) => mensagem.set_text("A Expressa está atualizada."),
                _ => mensagem.set_text("Não foi possível verificar atualizações."),
            }
        });
    });
    if startup {
        let verificar = Rc::downgrade(&verificar);
        glib::timeout_add_local_once(Duration::from_secs(2), move || {
            if let Some(verificar) = verificar.upgrade() {
                verificar(false);
            }
        });
    }
    let acao = gio::SimpleAction::new("verificar-atualizacoes", None);
    acao.connect_activate(move |_, _| {
        verificar(true);
    });
    janela.add_action(&acao);
}

fn buscar_versao(endpoint: &str) -> Option<Resultado> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let resultado = runtime.block_on(consultar(endpoint));
    runtime.shutdown_background();
    resultado
}

async fn consultar(endpoint: &str) -> Option<Resultado> {
    let mut resposta = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?
        .get(endpoint)
        .send()
        .await
        .ok()?;
    if !resposta.status().is_success() {
        return None;
    }
    let mut dados = Vec::new();
    while let Some(parte) = resposta.chunk().await.ok()? {
        if parte.len() > LIMITE_RESPOSTA - dados.len() {
            return None;
        }
        dados.extend_from_slice(&parte);
    }
    ler_versao(&dados, env!("CARGO_PKG_VERSION"))
}

fn ler_versao(dados: &[u8], instalada: &str) -> Option<Resultado> {
    #[derive(serde::Deserialize)]
    struct Atualizacao {
        expressa: String,
    }

    let atualizacao: Atualizacao = serde_json::from_slice(dados).ok()?;
    let nova = Version::parse(&atualizacao.expressa).ok()?;
    let instalada = Version::parse(instalada).ok()?;
    Some(
        if nova.pre.is_empty() && nova.cmp_precedence(&instalada).is_gt() {
            Resultado::Disponivel(nova)
        } else {
            Resultado::Atual
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn janela_oferece_download_e_permite_dispensar() {
        use std::io::{BufRead, BufReader, Write};
        crate::gtk_test::run(|| {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let endpoint = format!("http://{}/updates/latest/", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                for body in [
                    r#"{"expressa":"999.0.0"}"#,
                    r#"{"expressa":"999.0.0"}"#,
                    r#"{"expressa":"0.0.1"}"#,
                    "inválido",
                    r#"{"expressa":"999.0.0"}"#,
                ] {
                    let (mut socket, _) = listener.accept().unwrap();
                    let mut headers = BufReader::new(&socket).lines().map(Result::unwrap);
                    assert_eq!(headers.next().unwrap(), "GET /updates/latest/ HTTP/1.1");
                    for line in headers {
                        if line.is_empty() {
                            break;
                        }
                    }
                    write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                }
            });
            let layout = crate::Principal::load();
            let linha: GtkBox = layout.get("aviso_atualizacao");
            let link: LinkButton = layout.get("link_atualizacao");
            let fechar: Button = layout.get("dispensar_atualizacao");
            assert!(!linha.get_visible());
            let janela: gtk::ApplicationWindow = layout.get("janela");
            let mensagem: gtk::Label = layout.get("mensagem_atualizacao");
            instalar_em(&layout, true, endpoint);
            crate::gtk_test::spin_until(|| linha.get_visible());
            assert_eq!(
                link.label().as_deref(),
                Some("Expressa 999.0.0 disponível — Baixar")
            );
            assert_eq!(
                link.uri(),
                "https://expressa.blogaro.com.br/page/downloads/"
            );
            fechar.emit_clicked();
            assert!(!linha.get_visible());
            let verificar = || crate::trigger_win_action(&janela, "verificar-atualizacoes");
            verificar();
            assert!(linha.get_visible() && mensagem.get_visible() && !link.get_visible());
            crate::gtk_test::spin_until(|| link.get_visible());
            assert!(!mensagem.get_visible());
            fechar.emit_clicked();
            verificar();
            crate::gtk_test::spin_until(|| mensagem.text() == "A Expressa está atualizada.");
            assert!(linha.get_visible() && mensagem.get_visible() && !link.get_visible());
            verificar();
            crate::gtk_test::spin_until(|| {
                mensagem.text() == "Não foi possível verificar atualizações."
            });
            assert!(linha.get_visible() && mensagem.get_visible() && !link.get_visible());
            verificar();
            verificar();
            fechar.emit_clicked();
            crate::gtk_test::spin_until(|| link.get_visible());
            assert!(!linha.get_visible());
            janela.destroy();
            server.join().unwrap();
        });
    }

    #[test]
    fn oferece_so_versao_estavel_mais_nova() {
        let instalada = "0.5.2";
        let resposta = |versao| format!(r#"{{"expressa":"{versao}"}}"#);
        assert_eq!(
            ler_versao(resposta("0.10.0").as_bytes(), instalada),
            Some(Resultado::Disponivel(Version::new(0, 10, 0)))
        );
        for versao in ["0.5.1", "0.5.2", "0.5.2+build", "0.6.0-rc.1"] {
            assert_eq!(
                ler_versao(resposta(versao).as_bytes(), instalada),
                Some(Resultado::Atual)
            );
        }
    }

    #[test]
    fn ignora_resposta_invalida() {
        assert_eq!(ler_versao(br#"{"expressa":"invalida"}"#, "0.5.2"), None);
        assert_eq!(ler_versao(b"<html>", "0.5.2"), None);
        assert_eq!(ler_versao(br#"{"version":"0.6.0"}"#, "0.5.2"), None);
    }
}
