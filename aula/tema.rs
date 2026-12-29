pub fn aplicar(escuro: bool) {
    adw::StyleManager::default().set_color_scheme(if escuro {
        adw::ColorScheme::ForceDark
    } else {
        adw::ColorScheme::ForceLight
    });
}

pub fn esquemas(escuro: bool) -> [&'static str; 3] {
    if escuro {
        ["expressa-aula-dark", "Adwaita-dark", "classic-dark"]
    } else {
        ["expressa-aula", "Adwaita", "classic"]
    }
}

pub fn caminho() -> std::path::PathBuf {
    gtk::glib::user_config_dir()
        .join("expressa-aula")
        .join("prefs")
}

pub fn escuro(texto: &str) -> bool {
    texto
        .lines()
        .rev()
        .filter_map(|linha| linha.split_once('='))
        .find(|(chave, _)| chave.trim() == "tema")
        .is_some_and(|(_, valor)| valor.trim() == "escuro")
}
