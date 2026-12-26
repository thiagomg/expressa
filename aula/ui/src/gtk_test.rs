//! Run GTK assertions on one thread. A display is required.
use crate::{Application, Files, UiRc, build_ui_state, gio, sessao};
use gtk::prelude::*;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

type Job = (Box<dyn FnOnce() + Send>, Sender<std::thread::Result<()>>);

/// Runs `f` on the GTK thread. A display is required: never report an
/// unexecuted GTK assertion as a passing test.
pub fn run(f: impl FnOnce() + Send + 'static) {
    // AppKit keeps the menu for the lifetime of the process. Replacing the
    // GTK application in another test can leave dangling native menu items.
    #[cfg(target_os = "macos")]
    if std::env::var_os("AULA_TEST_ISOLATED_DATA").is_none() {
        return run_isolated(f);
    }
    static JOBS: OnceLock<Sender<Job>> = OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        let worker = move || {
            let initialized = adw::init().is_ok();
            if initialized {
                eprintln!("GTK initialized: executing GUI test assertions");
            }
            for (job, done) in rx {
                let _ = done.send(catch_unwind(AssertUnwindSafe(|| {
                    assert!(initialized, "GTK tests require a working display");
                    job();
                })));
            }
        };
        #[cfg(not(target_os = "macos"))]
        std::thread::spawn(worker);
        #[cfg(target_os = "macos")]
        GTK_MAIN
            .get()
            .expect("run mise exec -- pixi run test-macos")
            .send(Box::new(worker))
            .unwrap();
        tx
    });
    let (done_tx, done_rx) = channel();
    jobs.send((Box::new(f), done_tx)).unwrap();
    if let Err(panic) = done_rx.recv().unwrap() {
        resume_unwind(panic);
    }
}

// AppKit requires the process main thread. The macOS test task uses this
// entry point to run libtest on a worker and reserve the main thread for GTK.
#[cfg(target_os = "macos")]
static GTK_MAIN: OnceLock<Sender<Box<dyn FnOnce() + Send>>> = OnceLock::new();

#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
pub extern "C" fn aula_test_main(argc: libc::c_int, argv: *mut *mut libc::c_char) -> libc::c_int {
    unsafe extern "C" {
        #[link_name = "main"]
        fn libtest_main(argc: libc::c_int, argv: *mut *mut libc::c_char) -> libc::c_int;
    }
    let (tx, rx) = channel();
    GTK_MAIN.set(tx).unwrap();
    let args = argv as usize;
    std::thread::spawn(move || {
        // SAFETY: the original process arguments live until exit. Only this
        // thread calls the compiler-generated test entry point.
        let status = unsafe { libtest_main(argc, args as *mut _) };
        std::process::exit(status);
    });
    rx.recv().unwrap()();
    1
}

/// GTK caches the data directory, so isolate session files and execution journals
/// in a fresh process before initializing the toolkit.
pub(crate) fn run_isolated(f: impl FnOnce() + Send + 'static) {
    if std::env::var_os("AULA_TEST_ISOLATED_DATA").is_none() {
        let data = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .env("AULA_TEST_ISOLATED_DATA", "1")
            .env("XDG_DATA_HOME", data.path())
            .env("XDG_CONFIG_HOME", data.path())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }
    run(f);
}

pub(crate) fn dialog_for(parent: &gtk::ApplicationWindow) -> gtk::Window {
    gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Window>().ok())
        .find(|w| w.transient_for().as_ref() == Some(parent.upcast_ref()))
        .expect("missing transient dialog")
}

pub(crate) fn child(window: &gtk::Window, id: &str) -> gtk::Widget {
    fn find(widget: &gtk::Widget, id: &str) -> Option<gtk::Widget> {
        if widget.buildable_id().as_deref() == Some(id) {
            return Some(widget.clone());
        }
        let mut child = widget.first_child();
        while let Some(w) = child {
            if let Some(found) = find(&w, id) {
                return Some(found);
            }
            child = w.next_sibling();
        }
        None
    }
    find(window.upcast_ref(), id).unwrap_or_else(|| panic!("missing {id}"))
}

pub(crate) fn control<T: IsA<gtk::Widget>>(dialog: &gtk::Window, id: &str) -> T {
    child(dialog, id)
        .downcast()
        .unwrap_or_else(|_| panic!("wrong type for {id}"))
}

pub(crate) fn spin_until(ready: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ready() {
        assert!(
            Instant::now() < end,
            "background UI operation did not finish"
        );
        gtk::glib::MainContext::default().iteration(false);
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(crate) fn ui() -> (UiRc, tempfile::TempDir, Application) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let app = Application::builder()
        .application_id(format!("dev.expressa.aula.tests.local.t{id}"))
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(None::<&gio::Cancellable>).unwrap();
    let ui = build_ui_state(&app, false);
    let dir = tempfile::tempdir().unwrap();
    // Match projeto::open_local_project even when TMPDIR goes through /var -> /private/var.
    ui.borrow_mut().files = Files::Local(dir.path().canonicalize().unwrap());
    ui.borrow_mut().project = "local".into();
    (ui, dir, app)
}

pub(crate) fn dispose(ui: &UiRc) {
    let u = ui.borrow();
    u.closing.set(true);
    u.execucao.operations.cancel_all();
    sessao::stop_copies(ui);
    u.repl.encerrar();
    u.window.destroy();
}

/// Exercise the action attached to the actual window controller, including
/// phase and modifiers. This does not synthesize a platform keyboard event.
pub(crate) fn activate_shortcut(
    window: &gtk::ApplicationWindow,
    key: &str,
    phase: gtk::PropagationPhase,
) {
    let trigger = gtk::ShortcutTrigger::parse_string(key).unwrap();
    let controllers = window.observe_controllers();
    let mut matches = Vec::new();
    for controller in controllers.iter::<gtk::glib::Object>().flatten() {
        let Ok(controller) = controller.downcast::<gtk::ShortcutController>() else {
            continue;
        };
        // F10 also opens GTK's menu bar. Only exercise Aula's binding here.
        if controller.propagation_phase() != phase
            || controller.name().as_deref() == Some("gtk-window-menubar-accel")
        {
            continue;
        }
        for object in controller.iter::<gtk::glib::Object>().flatten() {
            let shortcut = object.downcast::<gtk::Shortcut>().unwrap();
            if shortcut
                .trigger()
                .is_some_and(|t| t.to_str() == trigger.to_str())
            {
                matches.push(shortcut);
            }
        }
    }
    assert_eq!(matches.len(), 1, "expected one {phase:?} binding for {key}");
    let shortcut = matches.pop().unwrap();
    assert!(
        shortcut.action().unwrap().activate(
            gtk::ShortcutActionFlags::empty(),
            window,
            shortcut.arguments().as_ref()
        ),
        "{key}"
    );
}
