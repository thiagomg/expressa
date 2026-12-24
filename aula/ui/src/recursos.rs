//! One bundle shared by application windows and isolated GTK tests.
use gtk::gio;
use std::sync::Once;

pub(crate) fn registrar() {
    static REGISTRO: Once = Once::new();
    REGISTRO.call_once(|| {
        gio::resources_register_include!("aula.gresource")
            .expect("não foi possível registrar os recursos do Aula");
    });
}

pub(crate) fn interface(nome: &str) -> gtk::Builder {
    registrar();
    let builder = gtk::Builder::new();
    builder
        .add_from_resource(&format!("/dev/expressa/aula/ui/{nome}"))
        .unwrap_or_else(|erro| panic!("erro ao carregar {nome}: {erro}"));
    builder
}

#[cfg(test)]
pub(crate) fn texto(nome: &str) -> String {
    registrar();
    let dados = gio::resources_lookup_data(
        &format!("/dev/expressa/aula/{nome}"),
        gio::ResourceLookupFlags::NONE,
    )
    .unwrap_or_else(|erro| panic!("recurso {nome}: {erro}"));
    std::str::from_utf8(&dados).unwrap().to_owned()
}

#[test]
fn editor_resources_load_without_system_copies() {
    crate::gtk_test::run(|| {
        registrar();
        let languages = sourceview5::LanguageManager::new();
        languages.set_search_path(&["resource:///dev/expressa/aula/language-specs"]);
        assert!(languages.language("expressa").is_some());
        let schemes = crate::style_scheme_manager();
        for id in ["expressa-aula", "expressa-aula-dark"] {
            let scheme = schemes.scheme(id).unwrap_or_else(|| panic!("esquema {id}"));
            let path = scheme.filename().unwrap();
            if sourceview5::minor_version() >= 16 {
                assert!(
                    path.starts_with("resource:///dev/expressa/aula/styles/"),
                    "{path}"
                );
            } else {
                assert!(std::path::Path::new(&path).is_file());
            }
        }
    });
}
