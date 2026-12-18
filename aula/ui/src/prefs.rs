//! Font family, size (zoom for projectors) and light/dark theme, saved in
//! `~/.config/expressa-aula/prefs`.

use std::path::{Path, PathBuf};

pub const DEFAULT_FONT: u32 = 11;
pub(crate) const MIN_FONT: u32 = 7;
pub(crate) const MAX_FONT: u32 = 40;

/// How many recent projects are kept.
const RECENTES_MAXIMO: usize = 10;

/// A project opened before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recente {
    /// A folder on this computer.
    Local(String),
    /// A student's project on a server.
    Servidor {
        url: String,
        aluno: String,
        projeto: String,
    },
}

impl Recente {
    /// One prefs line: fields separated by tabs (no field has one).
    fn texto(&self) -> String {
        match self {
            Recente::Local(p) => format!("local\t{p}"),
            Recente::Servidor {
                url,
                aluno,
                projeto,
            } => format!("servidor\t{url}\t{aluno}\t{projeto}"),
        }
    }

    fn de_texto(s: &str) -> Option<Self> {
        let partes: Vec<&str> = s.split('\t').collect();
        match partes.as_slice() {
            ["local", p] if !p.is_empty() => Some(Recente::Local(p.to_string())),
            ["servidor", url, aluno, projeto] => Some(Recente::Servidor {
                url: url.to_string(),
                aluno: aluno.to_string(),
                projeto: projeto.to_string(),
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefs {
    pub config_path: Option<PathBuf>,
    pub font_family: String,
    pub font_size: u32,
    pub dark: bool,
    /// The one-time invitation to install examples has already been shown.
    pub exemplos_perguntados: bool,
    /// Visibility of the auxiliary panels, restored when opening the IDE.
    pub mostrar_argumentos: bool,
    pub mostrar_painel: bool,
    pub mostrar_inferior: bool,
    /// Last local project folder. The chooser starts there.
    pub pasta: String,
    /// Last remote server URL.
    pub servidor: String,
    /// Last project opened on the server; the project list selects it.
    pub projeto: String,
    /// Local projects and server/student pairs, most recent first.
    pub recentes: Vec<Recente>,
    /// Last file opened in the project (relative path).
    pub arquivo: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            config_path: None,
            font_family: String::new(),
            font_size: DEFAULT_FONT,
            dark: false,
            exemplos_perguntados: false,
            mostrar_argumentos: true,
            mostrar_painel: true,
            mostrar_inferior: true,
            pasta: String::new(),
            servidor: "http://127.0.0.1:50051".to_string(),
            projeto: String::new(),
            recentes: Vec::new(),
            arquivo: String::new(),
        }
    }
}

fn path() -> PathBuf {
    gtk::glib::user_config_dir()
        .join("expressa-aula")
        .join("prefs")
}

impl Prefs {
    pub fn parse(text: &str) -> Self {
        let mut p = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "familia_fonte" => p.font_family = v.trim().to_string(),
                "fonte" => {
                    if let Ok(n) = v.trim().parse::<u32>() {
                        p.font_size = n.clamp(MIN_FONT, MAX_FONT);
                    }
                }
                "tema" => p.dark = v.trim() == "escuro",
                "exemplos_perguntados" => p.exemplos_perguntados = v.trim() == "true",
                "mostrar_argumentos" | "mostrar_painel" | "mostrar_inferior" => {
                    if let Ok(visible) = v.trim().parse::<bool>() {
                        match k.trim() {
                            "mostrar_argumentos" => p.mostrar_argumentos = visible,
                            "mostrar_painel" => p.mostrar_painel = visible,
                            _ => p.mostrar_inferior = visible,
                        }
                    }
                }
                "pasta" => p.pasta = v.trim().to_string(),
                "servidor" => p.servidor = v.trim().to_string(),
                "projeto" => p.projeto = v.trim().to_string(),
                "recente" => p.recentes.extend(Recente::de_texto(v.trim())),
                "arquivo" => p.arquivo = v.trim().to_string(),
                _ => {}
            }
        }
        p.organizar_recentes();
        p
    }

    pub fn to_text(&self) -> String {
        let mut t = format!(
            "familia_fonte={}\nfonte={}\ntema={}\npasta={}\nservidor={}\nprojeto={}\narquivo={}\n\
             mostrar_argumentos={}\nmostrar_painel={}\nmostrar_inferior={}\nexemplos_perguntados={}\n",
            self.font_family,
            self.font_size,
            if self.dark { "escuro" } else { "claro" },
            self.pasta,
            self.servidor,
            self.projeto,
            self.arquivo,
            self.mostrar_argumentos,
            self.mostrar_painel,
            self.mostrar_inferior,
            self.exemplos_perguntados,
        );
        for r in &self.recentes {
            t.push_str(&format!("recente={}\n", r.texto()));
        }
        t
    }

    /// `r` was just opened: first in the list, without repeating it.
    pub fn lembrar_recente(&mut self, r: Recente) {
        self.recentes.insert(0, r);
        self.organizar_recentes();
    }

    fn organizar_recentes(&mut self) {
        let mut locais = std::collections::HashSet::new();
        let mut servidores = std::collections::HashSet::new();
        self.recentes.retain(|r| match r {
            Recente::Local(p) => locais.len() < RECENTES_MAXIMO && locais.insert(p.clone()),
            Recente::Servidor { url, aluno, .. } => {
                let key = (crate::normalize_url(url), aluno.clone());
                servidores.len() < RECENTES_MAXIMO && servidores.insert(key)
            }
        });
    }

    pub fn load() -> Self {
        let target = path();
        let mut prefs = std::fs::read_to_string(&target)
            .map(|t| Self::parse(&t))
            .unwrap_or_default();
        prefs.config_path = Some(target);
        prefs
    }

    pub fn save(&self) {
        let Some(p) = self.config_path.clone() else {
            return;
        };
        let text = self.to_text();
        if let Err(e) = crate::background::persistence().dispatch(move || {
            expressa_aula_storage::write_replacing(&p, text.as_bytes()).map_err(|e| e.to_string())
        }) {
            eprintln!("preferências: {e}");
        }
    }

    /// Ctrl+= / Ctrl+- ; 0 resets.
    pub fn zoom(&mut self, step: i32) {
        self.font_size = if step == 0 {
            DEFAULT_FONT
        } else {
            (self.font_size as i32 + step).clamp(MIN_FONT as i32, MAX_FONT as i32) as u32
        };
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// `~` and `~/…` become the user home directory. `~nome` is left as-is.
pub fn expand_tilde(path: &str) -> PathBuf {
    expand_tilde_with_home(path, home_dir())
}

fn expand_tilde_with_home(path: &str, home: Option<PathBuf>) -> PathBuf {
    if path == "~" {
        return home.unwrap_or_else(|| PathBuf::from("~"));
    }
    let rest = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"));
    if let Some(rest) = rest
        && let Some(home) = home
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

/// `/home/ana/proj` → `~/proj` when the prefix is this user’s home.
pub fn path_for_display(path: &Path) -> String {
    path_for_display_with_home(path, home_dir())
}

fn path_for_display_with_home(path: &Path, home: Option<PathBuf>) -> String {
    let shown = path.display().to_string();
    let Some(home) = home else {
        return shown;
    };
    let home_s = home.display().to_string();
    if shown == home_s {
        return "~".to_string();
    }
    let sep = std::path::MAIN_SEPARATOR;
    let prefix = format!("{home_s}{sep}");
    if let Some(rest) = shown.strip_prefix(&prefix) {
        return format!("~{sep}{rest}");
    }
    shown
}

/// Applies the font family and size to every widget with the `aula-code` class (the
/// editors and the output pane).
pub struct FontCss(gtk::CssProvider);

impl FontCss {
    pub fn install() -> Self {
        let css = gtk::CssProvider::new();
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }
        Self(css)
    }

    pub fn apply(&self, prefs: &Prefs) {
        let pt = prefs.font_size;
        let family = if prefs.font_family.is_empty() {
            String::new()
        } else {
            let name = prefs.font_family.replace('\\', "\\\\").replace('"', "\\\"");
            format!("font-family: \"{name}\", monospace;")
        };
        self.0.load_from_data(&format!(
            "textview.aula-code {{ {family} font-size: {pt}pt; }}"
        ));
    }
}

/// A complete GTK base theme plus Aula's colors. Recoloring the desktop's
/// theme alone leaves light-only widget details in dark mode (and vice versa).
/// Load GTK's bundled Adwaita variant directly instead of changing settings:
/// this also avoids broken external dark-theme resources, notably on Yaru.
pub struct ThemeCss {
    base: gtk::CssProvider,
    colors: gtk::CssProvider,
    display: Option<gtk::gdk::Display>,
}

impl ThemeCss {
    pub fn install() -> Self {
        let base = gtk::CssProvider::new();
        let colors = gtk::CssProvider::new();
        let display = gtk::gdk::Display::default();
        if let Some(display) = &display {
            gtk::style_context_add_provider_for_display(
                display,
                &base,
                // Override both theme- and settings-level desktop styles.
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION - 1,
            );
            gtk::style_context_add_provider_for_display(
                display,
                &colors,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        Self {
            base,
            colors,
            display,
        }
    }

    pub fn apply(&self, dark: bool) {
        // Available with GTK 4.10, the oldest version supported by Aula.
        self.base.load_named("Adwaita", dark.then_some("dark"));
        self.colors
            .load_from_data(if dark { DARK_CSS } else { LIGHT_CSS });
        set_provider_color_scheme(&self.base, dark);
        set_provider_color_scheme(&self.colors, dark);
    }
}

fn set_provider_color_scheme(provider: &gtk::CssProvider, dark: bool) {
    use gtk::glib::prelude::*;
    // GTK 4.20+ also uses this preference for CSS media queries, even when a
    // named variant was loaded. Discover it at runtime to retain GTK 4.10 support.
    if let Some(property) = provider.find_property("prefers-color-scheme") {
        let enum_class = gtk::glib::EnumClass::with_type(property.value_type())
            .expect("CSS color scheme is an enum");
        let value = enum_class
            .to_value_by_nick(if dark { "dark" } else { "light" })
            .expect("GTK provides dark and light color schemes");
        provider.set_property_from_value("prefers-color-scheme", &value);
    }
}

impl Drop for ThemeCss {
    fn drop(&mut self) {
        if let Some(display) = &self.display {
            gtk::style_context_remove_provider_for_display(display, &self.colors);
            gtk::style_context_remove_provider_for_display(display, &self.base);
        }
    }
}

const LIGHT_CSS: &str = r#"
@define-color aula_bg #f6f5f4;
@define-color aula_fg #3d3846;
@define-color aula_view #fcfcfc;
@define-color aula_view_fg #3d3846;
@define-color aula_btn #e9e7e4;
@define-color aula_hover #ddd9d4;
@define-color aula_sel #c5e1a5;
@define-color aula_border #d3cfc8;
@define-color aula_accent #0e8420;
@define-color window_bg_color @aula_bg;
@define-color window_fg_color @aula_fg;
@define-color view_bg_color @aula_view;
@define-color view_fg_color @aula_view_fg;
@define-color headerbar_bg_color @aula_bg;
@define-color headerbar_fg_color @aula_fg;
@define-color popover_bg_color @aula_view;
@define-color popover_fg_color @aula_fg;
@define-color sidebar_bg_color @aula_bg;
@define-color sidebar_fg_color @aula_fg;
@define-color card_bg_color @aula_view;
@define-color card_fg_color @aula_fg;
@define-color dialog_bg_color @aula_bg;
@define-color dialog_fg_color @aula_fg;
@define-color theme_bg_color @aula_bg;
@define-color theme_fg_color @aula_fg;
@define-color theme_base_color @aula_view;
@define-color theme_text_color @aula_view_fg;
@define-color theme_selected_bg_color #c5e1a5;
@define-color theme_selected_fg_color #1a1a1a;
window, dialog, messagedialog, .background {
  background-color: @aula_bg;
  color: @aula_fg;
}
box, paned, notebook, stack, scrolledwindow, viewport, frame, grid, revealer {
  color: inherit;
}
textview, textview > text, treeview, treeview.view, listview, list {
  background-color: @aula_view;
  color: @aula_view_fg;
}
/* Application priority beats the theme's :selected rule, so the row
   highlight has to be set here or a click looks like it did nothing. */
treeview.view:selected,
treeview.view:selected:focus,
treeview.view:selected:hover {
  background-color: @aula_sel;
  color: #1a1a1a;
}
entry, spinbutton {
  background-color: @aula_view;
  color: @aula_view_fg;
  caret-color: @aula_view_fg;
}
button {
  background-image: none;
  background-color: @aula_btn;
  color: @aula_fg;
  border-color: @aula_border;
}
button:hover { background-color: @aula_hover; }
button:checked, togglebutton:checked { background-color: @aula_sel; }
button:disabled, button:disabled:hover {
  background-image: none;
  background-color: alpha(@aula_fg, 0.08);
  color: alpha(@aula_fg, 0.40);
  border-color: alpha(@aula_fg, 0.12);
}
button:disabled label { color: inherit; }
menubar {
  background-color: @aula_bg;
  color: @aula_fg;
  box-shadow: none;
  border: none;
}
menubar button {
  background-image: none;
  background-color: transparent;
  border: none;
  box-shadow: none;
  color: @aula_fg;
}
menubar button:hover, menubar button:checked { background-color: @aula_hover; }
popover.background {
  background-color: transparent;
  background-image: none;
  border: none;
  box-shadow: none;
  padding: 0;
  min-width: 0;
}
popover > contents {
  background-color: @aula_view;
  color: @aula_fg;
  border: 1px solid @aula_border;
  border-radius: 12px;
  box-shadow: 0 2px 8px alpha(black, 0.16);
  padding: 4px;
  min-width: 0;
}
popover > arrow {
  background-color: transparent;
  border: none;
}
modelbutton {
  background: none;
  border: none;
  box-shadow: none;
  color: @aula_fg;
  min-width: 0;
  padding: 4px 8px;
}
modelbutton:hover, modelbutton:selected { background-color: @aula_hover; }
modelbutton > box { min-width: 0; }
modelbutton image { min-width: 0; padding: 0; }
popover.menu scrolledwindow { min-width: 0; min-height: 0; }
tooltip {
  background-color: @aula_view;
  color: @aula_fg;
}
notebook > header { background-color: @aula_bg; }
notebook > header tabs tab {
  background-color: @aula_btn;
  color: @aula_fg;
}
notebook > header tabs tab:checked { background-color: @aula_view; }
scrollbar slider { background-color: @aula_border; }
label { color: inherit; }
selection { background-color: @aula_sel; color: #1a1a1a; }
"#;

const DARK_CSS: &str = r#"
@define-color aula_bg #24242c;
@define-color aula_fg #e4e2ea;
@define-color aula_view #1e1e24;
@define-color aula_view_fg #e4e2ea;
@define-color aula_btn #2e2e38;
@define-color aula_hover #3a3a46;
@define-color aula_sel #3d4f74;
@define-color aula_border #3a3a44;
@define-color aula_accent #7ee08a;
@define-color window_bg_color @aula_bg;
@define-color window_fg_color @aula_fg;
@define-color view_bg_color @aula_view;
@define-color view_fg_color @aula_view_fg;
@define-color headerbar_bg_color @aula_bg;
@define-color headerbar_fg_color @aula_fg;
@define-color popover_bg_color #2a2a32;
@define-color popover_fg_color @aula_fg;
@define-color sidebar_bg_color @aula_bg;
@define-color sidebar_fg_color @aula_fg;
@define-color card_bg_color #2a2a32;
@define-color card_fg_color @aula_fg;
@define-color dialog_bg_color @aula_bg;
@define-color dialog_fg_color @aula_fg;
@define-color theme_bg_color @aula_bg;
@define-color theme_fg_color @aula_fg;
@define-color theme_base_color @aula_view;
@define-color theme_text_color @aula_view_fg;
@define-color theme_selected_bg_color #3d4f74;
@define-color theme_selected_fg_color #ffffff;
window, dialog, messagedialog, .background {
  background-color: @aula_bg;
  color: @aula_fg;
}
box, paned, notebook, stack, scrolledwindow, viewport, frame, grid, revealer {
  color: inherit;
}
textview, textview > text, treeview, treeview.view, listview, list {
  background-color: @aula_view;
  color: @aula_view_fg;
}
/* Application priority beats the theme's :selected rule, so the row
   highlight has to be set here or a click looks like it did nothing. */
treeview.view:selected,
treeview.view:selected:focus,
treeview.view:selected:hover {
  background-color: @aula_sel;
  color: #ffffff;
}
entry, spinbutton {
  background-color: @aula_view;
  color: @aula_view_fg;
  caret-color: @aula_view_fg;
}
button {
  background-image: none;
  background-color: @aula_btn;
  color: @aula_fg;
  border-color: @aula_border;
}
button:hover { background-color: @aula_hover; }
button:checked, togglebutton:checked { background-color: @aula_sel; }
button:disabled, button:disabled:hover {
  background-image: none;
  background-color: alpha(@aula_fg, 0.08);
  color: alpha(@aula_fg, 0.40);
  border-color: alpha(@aula_fg, 0.12);
}
button:disabled label { color: inherit; }
menubar {
  background-color: @aula_bg;
  color: @aula_fg;
  box-shadow: none;
  border: none;
}
menubar button {
  background-image: none;
  background-color: transparent;
  border: none;
  box-shadow: none;
  color: @aula_fg;
}
menubar button:hover, menubar button:checked { background-color: @aula_hover; }
popover.background {
  background-color: transparent;
  background-image: none;
  border: none;
  box-shadow: none;
  padding: 0;
  min-width: 0;
}
popover > contents {
  background-color: #2a2a32;
  color: @aula_fg;
  border: 1px solid @aula_border;
  border-radius: 12px;
  box-shadow: 0 2px 8px alpha(black, 0.35);
  padding: 4px;
  min-width: 0;
}
popover > arrow {
  background-color: transparent;
  border: none;
}
modelbutton {
  background: none;
  border: none;
  box-shadow: none;
  color: @aula_fg;
  min-width: 0;
  padding: 4px 8px;
}
modelbutton:hover, modelbutton:selected { background-color: @aula_hover; }
modelbutton > box { min-width: 0; }
modelbutton image { min-width: 0; padding: 0; }
popover.menu scrolledwindow { min-width: 0; min-height: 0; }
tooltip {
  background-color: #2a2a32;
  color: @aula_fg;
}
notebook > header { background-color: @aula_bg; }
notebook > header tabs tab {
  background-color: @aula_btn;
  color: @aula_fg;
}
notebook > header tabs tab:checked { background-color: @aula_view; }
scrollbar slider { background-color: @aula_border; }
label { color: inherit; }
selection { background-color: @aula_sel; color: #ffffff; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_theme_controls_unstyled_widgets_over_light_and_dark_desktop_themes() {
        crate::gtk_test::run(|| {
            use gtk::prelude::*;
            let display = gtk::gdk::Display::default().unwrap();
            let desktop = gtk::CssProvider::new();
            gtk::style_context_add_provider_for_display(
                &display,
                &desktop,
                // Override the real session's settings provider so both
                // simulated desktop variants are actually exercised.
                gtk::STYLE_PROVIDER_PRIORITY_SETTINGS + 1,
            );
            let theme = ThemeCss::install();
            let errors = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            for provider in [&theme.base, &theme.colors] {
                let errors = errors.clone();
                provider.connect_parsing_error(move |_, _, error| {
                    errors.borrow_mut().push(error.to_string());
                });
            }
            let settings = gtk::Settings::default().unwrap();
            let original_theme = settings.gtk_theme_name();
            let original_dark = settings.is_gtk_application_prefer_dark_theme();
            for desktop_dark in [false, true] {
                desktop.load_named("Adwaita", desktop_dark.then_some("dark"));
                set_provider_color_scheme(&desktop, desktop_dark);
                for app_dark in [true, false, true] {
                    theme.apply(app_dark);
                    let check = gtk::CheckButton::with_label("Check button");
                    let window = gtk::Window::new();
                    window.set_child(Some(&check));
                    // Aula's color overrides do not define this color. It must
                    // come from the selected GTK base, not the desktop variant.
                    let background = check
                        .style_context()
                        .lookup_color("insensitive_bg_color")
                        .unwrap();
                    let brightness =
                        (background.red() + background.green() + background.blue()) / 3.0;
                    assert_eq!(
                        brightness < 0.5,
                        app_dark,
                        "desktop dark={desktop_dark}, app dark={app_dark}: {background}"
                    );
                    window.destroy();
                }
            }
            assert!(errors.borrow().is_empty(), "{:?}", errors.borrow());
            assert_eq!(settings.gtk_theme_name(), original_theme);
            assert_eq!(
                settings.is_gtk_application_prefer_dark_theme(),
                original_dark
            );
            drop(theme);
            gtk::style_context_remove_provider_for_display(&display, &desktop);
        });
    }

    #[test]
    fn panel_visibility_round_trips_and_old_preferences_keep_panels_visible() {
        let old = Prefs::parse("fonte=14\ntema=escuro\n");
        assert!(old.mostrar_argumentos && old.mostrar_painel && old.mostrar_inferior);
        for (args, debug, bottom) in [
            (false, true, false),
            (true, false, true),
            (false, false, false),
        ] {
            let p = Prefs {
                mostrar_argumentos: args,
                mostrar_painel: debug,
                mostrar_inferior: bottom,
                ..old.clone()
            };
            assert_eq!(Prefs::parse(&p.to_text()), p);
        }
        let invalid =
            Prefs::parse("mostrar_argumentos=lixo\nmostrar_painel=\nmostrar_inferior=0\n");
        assert!(invalid.mostrar_argumentos && invalid.mostrar_painel && invalid.mostrar_inferior);
    }

    #[test]
    fn examples_invitation_is_remembered() {
        let mut prefs = Prefs::parse("fonte=14\n");
        assert!(!prefs.exemplos_perguntados);
        prefs.exemplos_perguntados = true;
        assert_eq!(Prefs::parse(&prefs.to_text()), prefs);
    }

    #[test]
    fn parse_and_print() {
        let p = Prefs::parse(
            "familia_fonte=JetBrains Mono\nfonte=18\ntema=escuro\nprojeto=aula-2\n\
             recente=servidor\thttp://s:1\tana\taula-2\nrecente=local\t/home/ana/x\n\
             recente=lixo\n",
        );
        let expect = Prefs {
            font_family: "JetBrains Mono".into(),
            font_size: 18,
            dark: true,
            projeto: "aula-2".into(),
            recentes: vec![
                Recente::Servidor {
                    url: "http://s:1".into(),
                    aluno: "ana".into(),
                    projeto: "aula-2".into(),
                },
                Recente::Local("/home/ana/x".into()),
            ],
            ..Prefs::default()
        };
        assert_eq!(p, expect);
        assert_eq!(Prefs::parse(&p.to_text()), p);
        assert_eq!(Prefs::parse("fonte=999\nlixo\n").font_size, MAX_FONT);
        assert_eq!(Prefs::parse(""), Prefs::default());
    }

    #[test]
    fn legacy_history_groups_servers_and_preserves_latest_project() {
        let p = Prefs::parse(
            "recente=servidor\thttp://SERVER:80/\tana\tlatest\nrecente=local\t/a/project\nrecente=servidor\tserver\tana\told\nrecente=servidor\thttp://server\tbia\tother\nrecente=local\t/a/project\nrecente=local\t/b/project\n",
        );
        assert_eq!(p.recentes.len(), 4);
        assert!(matches!(&p.recentes[0], Recente::Servidor { projeto, .. } if projeto == "latest"));
        assert_eq!(p.recentes[1], Recente::Local("/a/project".into()));
        assert_eq!(p.recentes[3], Recente::Local("/b/project".into()));
        assert_eq!(Prefs::parse(&p.to_text()), p);
    }

    #[test]
    fn retention_is_independent_and_latest_server_use_replaces_project() {
        let mut p = Prefs::default();
        for i in 0..12 {
            p.lembrar_recente(Recente::Local(format!("/p{i}")));
            p.lembrar_recente(Recente::Servidor {
                url: format!("http://s{i}"),
                aluno: "ana".into(),
                projeto: "old".into(),
            });
        }
        assert_eq!(p.recentes.len(), 20);
        p.lembrar_recente(Recente::Servidor {
            url: "http://S11:80/".into(),
            aluno: "ana".into(),
            projeto: "new".into(),
        });
        assert_eq!(p.recentes.len(), 20);
        assert!(matches!(&p.recentes[0], Recente::Servidor { projeto, .. } if projeto == "new"));
        assert_eq!(
            p.recentes
                .iter()
                .filter(|r| matches!(r, Recente::Local(_)))
                .count(),
            10
        );
    }

    #[test]
    fn zoom_steps_and_limits() {
        let mut p = Prefs::parse("familia_fonte=Menlo\n");
        p.zoom(2);
        assert_eq!(p.font_size, DEFAULT_FONT + 2);
        p.zoom(0);
        assert_eq!(p.font_size, DEFAULT_FONT);
        assert_eq!(p.font_family, "Menlo");
        for _ in 0..50 {
            p.zoom(-1);
        }
        assert_eq!(p.font_size, MIN_FONT);
    }

    #[test]
    fn palettes_cover_window_and_editor() {
        assert!(LIGHT_CSS.contains("#fcfcfc"));
        assert!(DARK_CSS.contains("#1e1e24"));
        assert!(LIGHT_CSS.contains("window, dialog"));
        assert!(DARK_CSS.contains("window, dialog"));
        assert!(LIGHT_CSS.contains("button:disabled"));
        assert!(DARK_CSS.contains("button:disabled"));
    }

    #[test]
    fn tilde_becomes_home() {
        let home = std::env::temp_dir().join("expressa-aula-tilde-home");
        let expand = |path| expand_tilde_with_home(path, Some(home.clone()));
        assert_eq!(expand("~"), home);
        assert_eq!(expand("~/proj/a"), home.join("proj/a"));
        assert_eq!(expand("/abs"), PathBuf::from("/abs"));
        assert_eq!(expand("~nao"), PathBuf::from("~nao"));
        let proj = home.join("proj");
        assert_eq!(
            path_for_display_with_home(&proj, Some(home)),
            format!("~{}proj", std::path::MAIN_SEPARATOR)
        );
        assert_eq!(expand_tilde_with_home("~", None), PathBuf::from("~"));
    }

    #[test]
    fn recentes_sem_repetir_e_no_maximo_dez() {
        let mut p = Prefs::default();
        for i in 0..12 {
            p.lembrar_recente(Recente::Local(format!("/p{i}")));
        }
        p.lembrar_recente(Recente::Local("/p5".into()));
        assert_eq!(p.recentes.len(), RECENTES_MAXIMO);
        assert_eq!(p.recentes[0], Recente::Local("/p5".into()));
        assert_eq!(
            p.recentes
                .iter()
                .filter(|r| **r == Recente::Local("/p5".into()))
                .count(),
            1
        );
    }
}
