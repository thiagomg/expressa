use std::time::Duration;

use gtk::{Box as GtkBox, Button, LinkButton, gio, glib, prelude::*};
use semver::Version;

const ENDPOINT: &str = "https://expressa.blogaro.com.br/updates/latest/";
const LIMITE_RESPOSTA: usize = 4096;

pub(crate) fn verificar(layout: &crate::Principal) {
    let endpoint = std::env::var("EXPRESSA_UPDATE_URL").unwrap_or_else(|_| ENDPOINT.into());
    verificar_em(layout, endpoint);
}

fn verificar_em(layout: &crate::Principal, endpoint: String) {
    let linha: GtkBox = layout.get("aviso_atualizacao");
    let link: LinkButton = layout.get("link_atualizacao");
    let fechar: Button = layout.get("dispensar_atualizacao");
    fechar.connect_clicked(glib::clone!(
        #[weak]
        linha,
        move |_| linha.set_visible(false)
    ));
    let linha = linha.downgrade();
    let link = link.downgrade();
    glib::MainContext::default().spawn_local(async move {
        glib::timeout_future(Duration::from_secs(2)).await;
        if linha.upgrade().is_none() {
            return;
        }
        let Ok(Some(versao)) = gio::spawn_blocking(move || buscar_versao(&endpoint)).await else {
            return;
        };
        if let (Some(linha), Some(link)) = (linha.upgrade(), link.upgrade()) {
            link.set_label(&format!("Expressa {versao} disponível — Baixar"));
            linha.set_visible(true);
        }
    });
}

fn buscar_versao(endpoint: &str) -> Option<Version> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let resultado = runtime.block_on(consultar(endpoint));
    runtime.shutdown_background();
    resultado
}

async fn consultar(endpoint: &str) -> Option<Version> {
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

fn ler_versao(dados: &[u8], instalada: &str) -> Option<Version> {
    #[derive(serde::Deserialize)]
    struct Atualizacao {
        expressa: String,
    }

    let atualizacao: Atualizacao = serde_json::from_slice(dados).ok()?;
    let nova = Version::parse(&atualizacao.expressa).ok()?;
    let instalada = Version::parse(instalada).ok()?;
    (nova.pre.is_empty() && nova.cmp_precedence(&instalada).is_gt()).then_some(nova)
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
                let (mut socket, _) = listener.accept().unwrap();
                let mut headers = BufReader::new(&socket).lines().map(Result::unwrap);
                assert_eq!(headers.next().unwrap(), "GET /updates/latest/ HTTP/1.1");
                for line in headers {
                    if line.is_empty() {
                        break;
                    }
                }
                let body = r#"{"expressa":"999.0.0"}"#;
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
            let layout = crate::Principal::load();
            let linha: GtkBox = layout.get("aviso_atualizacao");
            let link: LinkButton = layout.get("link_atualizacao");
            let fechar: Button = layout.get("dispensar_atualizacao");
            assert!(!linha.get_visible());
            verificar_em(&layout, endpoint);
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
            layout.get::<gtk::ApplicationWindow>("janela").destroy();
            server.join().unwrap();
        });
    }

    #[test]
    fn oferece_so_versao_estavel_mais_nova() {
        let instalada = "0.5.2";
        let resposta = |versao| format!(r#"{{"expressa":"{versao}"}}"#);
        assert_eq!(
            ler_versao(resposta("0.10.0").as_bytes(), instalada),
            Some(Version::new(0, 10, 0))
        );
        for versao in ["0.5.1", "0.5.2", "0.5.2+build", "0.6.0-rc.1", "inválida"] {
            assert_eq!(ler_versao(resposta(versao).as_bytes(), instalada), None);
        }
    }

    #[test]
    fn ignora_resposta_invalida() {
        assert_eq!(ler_versao(b"<html>", "0.5.2"), None);
        assert_eq!(ler_versao(br#"{"version":"0.6.0"}"#, "0.5.2"), None);
    }
}
