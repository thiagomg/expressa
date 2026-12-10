//! Confirmation for operations that would discard unsaved edits.

use gtk::prelude::*;

use crate::documentos::UnsavedChoice;

pub(crate) fn escolher(
    janela: &gtk::ApplicationWindow,
    titulo: &str,
    detalhe: &str,
    salvar: &str,
    salvar_por_padrao: bool,
    responder: impl FnOnce(UnsavedChoice) + 'static,
) {
    #[cfg(target_os = "macos")]
    if let Some(window) = macos::native_window(janela) {
        macos::show(
            window,
            titulo,
            detalhe,
            salvar,
            salvar_por_padrao,
            responder,
        );
        return;
    }
    let dialogo = gtk::AlertDialog::builder()
        .modal(true)
        .message(titulo)
        .detail(detalhe)
        .buttons(["Cancelar", "Descartar", salvar])
        .cancel_button(0)
        .default_button(if salvar_por_padrao { 2 } else { 0 })
        .build();
    dialogo.choose(Some(janela), gtk::gio::Cancellable::NONE, move |escolha| {
        responder(match escolha {
            Ok(2) => UnsavedChoice::Save,
            Ok(1) => UnsavedChoice::Discard,
            _ => UnsavedChoice::Cancel,
        });
    });
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use gtk::glib::{self, translate::*};
    use std::ffi::{c_char, c_int, c_void};

    unsafe extern "C" {
        fn gdk_macos_surface_get_type() -> glib::ffi::GType;
        fn gdk_macos_surface_get_native_window(
            surface: *mut gtk::gdk::ffi::GdkSurface,
        ) -> *mut c_void;
        fn expressa_confirmar(
            window: *mut c_void,
            title: *const c_char,
            detail: *const c_char,
            save: *const c_char,
            default_save: c_int,
            callback: extern "C" fn(*mut c_void, c_int),
            context: *mut c_void,
        );
    }

    pub(super) fn native_window(janela: &gtk::ApplicationWindow) -> Option<*mut c_void> {
        let surface = janela.surface()?;
        // SAFETY: This runs on the GTK main thread. Check the surface's backend
        // before calling the macOS accessor.
        unsafe {
            let macos_type = glib::Type::from_glib(gdk_macos_surface_get_type());
            if !surface.type_().is_a(macos_type) {
                return None;
            }
            let window = gdk_macos_surface_get_native_window(surface.as_ptr());
            (!window.is_null()).then_some(window)
        }
    }

    pub(super) fn show(
        window: *mut c_void,
        title: &str,
        detail: &str,
        save: &str,
        default_save: bool,
        respond: impl FnOnce(UnsavedChoice) + 'static,
    ) {
        type Response = Box<dyn FnOnce(UnsavedChoice)>;

        extern "C" fn complete(context: *mut c_void, choice: c_int) {
            // SAFETY: The native sheet returns ownership exactly once.
            let respond = unsafe { Box::from_raw(context.cast::<Response>()) };
            let choice = match choice {
                2 => UnsavedChoice::Save,
                1 => UnsavedChoice::Discard,
                _ => UnsavedChoice::Cancel,
            };
            glib::idle_add_local_once(move || respond(choice));
        }

        let respond: Response = Box::new(respond);
        let context = Box::into_raw(Box::new(respond)).cast();
        // SAFETY: The window came from a realized GDK surface on the main
        // thread. AppKit copies the strings before this call returns.
        unsafe {
            expressa_confirmar(
                window,
                title.to_glib_none().0,
                detail.to_glib_none().0,
                save.to_glib_none().0,
                default_save.into(),
                complete,
                context,
            );
        }
    }
}
