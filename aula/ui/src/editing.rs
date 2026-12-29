//! Line commands: comment/uncomment (Ctrl+/), duplicate (Ctrl+D) and move
//! (Alt+↑/↓). Each one is a single undo step.

use std::cell::Cell;

use gtk::prelude::*;
use gtk::{glib, subclass::prelude::*};
use sourceview5::Buffer as SourceBuffer;
use sourceview5::subclass::prelude::ViewImpl;

const CURSOR_MARGIN_LINES: i32 = 3;

fn line_text(buffer: &SourceBuffer, line: i32) -> String {
    let Some(start) = buffer.iter_at_line(line) else {
        return String::new();
    };
    let mut end = start;
    if !end.ends_line() {
        end.forward_to_line_end();
    }
    buffer.text(&start, &end, false).to_string()
}

/// Lines covered by the selection, or the cursor line. A selection that ends
/// at column 0 does not include that line.
fn target_lines(buffer: &SourceBuffer) -> (i32, i32) {
    match buffer.selection_bounds() {
        Some((a, b)) => {
            let last = if b.starts_line() && b.line() > a.line() {
                b.line() - 1
            } else {
                b.line()
            };
            (a.line(), last)
        }
        None => {
            let l = buffer.iter_at_mark(&buffer.get_insert()).line();
            (l, l)
        }
    }
}

fn select_lines(buffer: &SourceBuffer, first: i32, last: i32) {
    let Some(start) = buffer.iter_at_line(first) else {
        return;
    };
    let end = buffer
        .iter_at_line(last + 1)
        .unwrap_or_else(|| buffer.end_iter());
    buffer.select_range(&end, &start);
}

fn leading_ws(s: &str) -> usize {
    s.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}

/// Ctrl+/: comment the lines with `// ` at their common indentation, or
/// uncomment them when every non-blank line already starts with `//`.
pub fn toggle_comment(buffer: &SourceBuffer) {
    let (first, last) = target_lines(buffer);
    let had_selection = buffer.has_selection();
    let lines: Vec<(i32, String)> = (first..=last).map(|l| (l, line_text(buffer, l))).collect();
    let code: Vec<&(i32, String)> = lines.iter().filter(|(_, t)| !t.trim().is_empty()).collect();
    let targets: Vec<&(i32, String)> = if code.is_empty() {
        lines.iter().collect()
    } else {
        code
    };
    let uncomment = !targets.is_empty()
        && targets
            .iter()
            .all(|(_, t)| t.trim_start().starts_with("//"));
    buffer.begin_user_action();
    if uncomment {
        for (l, t) in &targets {
            let col = leading_ws(t) as i32;
            let drop = if t.trim_start().starts_with("// ") {
                3
            } else {
                2
            };
            if let (Some(mut a), Some(mut b)) = (
                buffer.iter_at_line_offset(*l, col),
                buffer.iter_at_line_offset(*l, col + drop),
            ) {
                buffer.delete(&mut a, &mut b);
            }
        }
    } else {
        let col = targets
            .iter()
            .map(|(_, t)| leading_ws(t))
            .min()
            .unwrap_or(0) as i32;
        for (l, _) in &targets {
            if let Some(mut at) = buffer.iter_at_line_offset(*l, col) {
                buffer.insert(&mut at, "// ");
            }
        }
    }
    if had_selection {
        select_lines(buffer, first, last);
    }
    buffer.end_user_action();
}

/// Ctrl+D: copy the lines below themselves; the cursor (or selection) moves
/// to the copy.
pub fn duplicate_lines(buffer: &SourceBuffer) {
    let (first, last) = target_lines(buffer);
    let had_selection = buffer.has_selection();
    let cursor = buffer.iter_at_mark(&buffer.get_insert());
    let (cur_line, cur_col) = (cursor.line(), cursor.line_offset());
    let block: Vec<String> = (first..=last).map(|l| line_text(buffer, l)).collect();
    let count = block.len() as i32;
    buffer.begin_user_action();
    let mut end = buffer.iter_at_line(last).unwrap();
    if !end.ends_line() {
        end.forward_to_line_end();
    }
    buffer.insert(&mut end, &format!("\n{}", block.join("\n")));
    if had_selection {
        select_lines(buffer, first + count, last + count);
    } else if let Some(it) = buffer.iter_at_line_offset(cur_line + count, cur_col) {
        buffer.place_cursor(&it);
    }
    buffer.end_user_action();
}

/// Alt+↑ / Alt+↓: swap the lines with the one above or below.
pub fn move_lines(buffer: &SourceBuffer, up: bool) {
    let (first, last) = target_lines(buffer);
    let n = buffer.line_count();
    // The empty line after a final newline is not a line to move past.
    let real_last = if line_text(buffer, n - 1).is_empty() && n > 1 {
        n - 2
    } else {
        n - 1
    };
    if (up && first == 0) || (!up && last >= real_last) {
        return;
    }
    let had_selection = buffer.has_selection();
    let cursor = buffer.iter_at_mark(&buffer.get_insert());
    let (cur_line, cur_col) = (cursor.line(), cursor.line_offset());
    let (lo, hi) = if up {
        (first - 1, last)
    } else {
        (first, last + 1)
    };
    let mut lines: Vec<String> = (lo..=hi).map(|l| line_text(buffer, l)).collect();
    if up {
        lines.rotate_left(1);
    } else {
        lines.rotate_right(1);
    }
    let delta = if up { -1 } else { 1 };
    buffer.begin_user_action();
    let mut a = buffer.iter_at_line(lo).unwrap();
    let mut b = buffer.iter_at_line(hi).unwrap();
    if !b.ends_line() {
        b.forward_to_line_end();
    }
    buffer.delete(&mut a, &mut b);
    let mut at = buffer.iter_at_line(lo).unwrap();
    buffer.insert(&mut at, &lines.join("\n"));
    if had_selection {
        select_lines(buffer, first + delta, last + delta);
    } else if let Some(it) = buffer.iter_at_line_offset(cur_line + delta, cur_col) {
        buffer.place_cursor(&it);
    }
    buffer.end_user_action();
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct EditorView {
        pub(super) cursor_scroll_pending: Cell<bool>,
        initial_layout_done: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for EditorView {
        const NAME: &'static str = "ExpressaEditorView";
        type Type = super::EditorView;
        type ParentType = sourceview5::View;
    }

    impl ObjectImpl for EditorView {}
    impl WidgetImpl for EditorView {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let view = self.obj();
            let (_, line_height) = view.create_pango_layout(None).pixel_size();
            let padding = CURSOR_MARGIN_LINES * line_height;
            if view.bottom_margin() != padding {
                view.set_bottom_margin(padding);
            }
            self.parent_size_allocate(width, height, baseline);
            // Hidden tabs can receive navigation requests before they have a
            // viewport. Use the latest cursor once GTK has a real scroll range.
            if height > 0
                && !self.initial_layout_done.get()
                && let Some(a) = view.vadjustment()
                && a.page_size() > 0.0
            {
                self.initial_layout_done.set(true);
                if view.buffer().cursor_position() == 0 {
                    a.set_value(a.lower());
                } else {
                    reveal_cursor(view.upcast_ref());
                }
            }
        }
    }
    impl ViewImpl for EditorView {}

    impl TextViewImpl for EditorView {
        fn move_cursor(&self, step: gtk::MovementStep, count: i32, extend_selection: bool) {
            self.parent_move_cursor(step, count, extend_selection);
            self.obj().queue_cursor_scroll();
        }

        fn paste_clipboard(&self) {
            // Paste a single plain-text insert so electric indent doesn't
            // interrupt a paste split into tagged runs. Overriding the class
            // handler lets GtkSourceView unblock completion after the signal.
            let view = self.obj();
            if !view.is_editable() {
                return;
            }
            let buffer = view.buffer();
            let view = view.clone();
            view.clipboard()
                .read_text_async(gtk::gio::Cancellable::NONE, move |res| {
                    let Ok(Some(text)) = res else {
                        return;
                    };
                    if !view.is_editable() {
                        return;
                    }
                    buffer.begin_user_action();
                    buffer.delete_selection(true, true);
                    buffer.insert_at_cursor(&text);
                    buffer.end_user_action();
                });
        }
    }
}

glib::wrapper! {
    pub struct EditorView(ObjectSubclass<imp::EditorView>)
        @extends sourceview5::View, gtk::TextView, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

// The extra three lines are editing space. They shouldn't push the first
// line off screen when the entire buffer fits in the viewport.
fn text_fits(view: &sourceview5::View, a: &gtk::Adjustment) -> bool {
    a.page_size() > 0.0 && a.upper() - a.lower() <= a.page_size() + f64::from(view.bottom_margin())
}

pub(crate) fn reveal_cursor(view: &sourceview5::View) {
    // The first allocation handles requests made while restoring hidden tabs.
    if view.height() <= 0 {
        return;
    }
    // Let GTK validate line heights before choosing the alignment.
    let view = view.downgrade();
    glib::idle_add_local_full(glib::Priority::LOW, move || {
        if let Some(view) = view.upgrade()
            && let Some(a) = view.vadjustment()
        {
            let align = !text_fits(&view, &a);
            if !align {
                a.set_value(a.lower());
            }
            view.scroll_to_mark(&view.buffer().get_insert(), 0.0, align, 0.0, 0.25);
        }
        glib::ControlFlow::Break
    });
}

impl EditorView {
    pub(crate) fn follow_edits(&self, buffer: &SourceBuffer) {
        let view = self.downgrade();
        buffer.connect_end_user_action(move |_| {
            if let Some(view) = view.upgrade() {
                view.queue_cursor_scroll();
            }
        });
    }

    fn queue_cursor_scroll(&self) {
        if !self.has_focus() || self.imp().cursor_scroll_pending.replace(true) {
            return;
        }
        let view = self.downgrade();
        // Read the cursor after paired delimiters and GTK's line layout have settled.
        glib::idle_add_local_once(move || {
            let Some(view) = view.upgrade() else { return };
            view.imp().cursor_scroll_pending.set(false);
            if view.has_focus() && view.is_mapped() && view.is_cursor_visible() {
                view.scroll_with_cursor_margin();
            }
        });
    }

    fn scroll_with_cursor_margin(&self) {
        let Some(adjustment) = self.vadjustment() else {
            return;
        };
        if text_fits(self.upcast_ref(), &adjustment) {
            adjustment.set_value(adjustment.lower());
            return;
        }
        let buffer = self.buffer();
        let cursor = buffer.iter_at_mark(&buffer.get_insert());
        let (line_top, line_height) = self.line_yrange(&cursor);
        let visible = self.visible_rect();
        // Keep the cursor line fully visible even in a very short editor pane.
        let margin = self
            .bottom_margin()
            .min((visible.height() - line_height).max(0) / 2);
        let top_delta = line_top - margin - visible.y();
        let bottom_delta = line_top + line_height + margin - (visible.y() + visible.height());
        let delta = if top_delta < 0 {
            top_delta
        } else {
            bottom_delta.max(0)
        };
        if delta != 0 {
            adjustment.set_value(adjustment.value() + f64::from(delta));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn buf(text: &str) -> Option<SourceBuffer> {
        if !gtk::is_initialized() && gtk::init().is_err() {
            return None; // no display
        }
        let b = SourceBuffer::new(None::<&gtk::TextTagTable>);
        b.begin_irreversible_action();
        b.set_text(text);
        b.end_irreversible_action();
        Some(b)
    }

    fn text(b: &SourceBuffer) -> String {
        let (s, e) = b.bounds();
        b.text(&s, &e, false).to_string()
    }

    fn cursor(b: &SourceBuffer) -> (i32, i32) {
        let it = b.iter_at_mark(&b.get_insert());
        (it.line(), it.line_offset())
    }

    fn put(b: &SourceBuffer, line: i32, col: i32) {
        b.place_cursor(&b.iter_at_line_offset(line, col).unwrap());
    }

    fn select(b: &SourceBuffer, l1: i32, c1: i32, l2: i32, c2: i32) {
        b.select_range(
            &b.iter_at_line_offset(l2, c2).unwrap(),
            &b.iter_at_line_offset(l1, c1).unwrap(),
        );
    }

    #[test]
    fn scroll_margin_keeps_the_closing_brace_visible_after_enter() {
        crate::gtk_test::run(|| {
            let prefix = "a = 1\n".repeat(60);
            let doc = crate::docs::Doc::new(
                None,
                "sem-titulo.lep".into(),
                &format!("{prefix}se a == 1 {{}}"),
                &sourceview5::LanguageManager::new(),
                &sourceview5::SearchSettings::new(),
            );
            let window = gtk::Window::builder()
                .default_width(360)
                .default_height(200)
                .child(&doc.page)
                .build();
            let view = &doc.view;
            let b = &doc.buffer;
            let adjustment = view.vadjustment().unwrap();
            let wait_for = |stage: &str, ready: &dyn Fn() -> bool| {
                let deadline = Instant::now() + Duration::from_secs(5);
                while !ready() {
                    assert!(
                        Instant::now() < deadline,
                        "editor layout or scroll timed out: {stage}"
                    );
                    glib::MainContext::default().iteration(false);
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            let visible_bottom = || {
                let rect = view.visible_rect();
                rect.y() + rect.height()
            };
            window.present();
            view.grab_focus();

            let mut closing = b.end_iter();
            closing.backward_char();
            wait_for("initial layout", &|| {
                view.has_focus()
                    && view.line_yrange(&closing).1 > 0
                    && adjustment.upper() > adjustment.page_size()
            });
            assert_eq!(view.top_margin(), 8);
            b.place_cursor(&closing);
            let (line_top, line_height) = view.line_yrange(&closing);
            let padding = view.bottom_margin();
            assert!((padding - 3 * line_height).abs() <= 3);
            // The adjustment includes the top margin, unlike buffer coordinates.
            adjustment.set_value(
                adjustment.value() + f64::from(line_top + line_height - visible_bottom()),
            );
            assert_eq!(visible_bottom(), line_top + line_height);

            view.emit_by_name::<()>("insert-at-cursor", &[&"\n"]);
            assert_eq!(text(b), format!("{prefix}se a == 1 {{\n    \n}}"));
            assert_eq!(cursor(b), (61, 4));
            wait_for("opening the block", &|| {
                let (cursor_top, cursor_height) =
                    view.line_yrange(&b.iter_at_mark(&b.get_insert()));
                let (closing_top, closing_height) = view.line_yrange(&b.end_iter());
                closing_height > 0
                    && visible_bottom() >= closing_top + closing_height
                    && visible_bottom() >= cursor_top + cursor_height + padding
            });

            view.emit_by_name::<()>(
                "move-cursor",
                &[&gtk::MovementStep::DisplayLines, &1i32, &false],
            );
            assert_eq!(cursor(b).0, 62);
            wait_for("moving to the closing brace", &|| {
                let (closing_top, closing_height) = view.line_yrange(&b.end_iter());
                visible_bottom() >= closing_top + closing_height + padding
            });

            let css = gtk::CssProvider::new();
            css.load_from_data("textview.scroll-margin-test { font-size: 30pt; }");
            let display = view.display();
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
            );
            view.add_css_class("scroll-margin-test");
            wait_for("resizing the font", &|| {
                let (_, zoomed_height) = view.line_yrange(&b.end_iter());
                zoomed_height > line_height
                    && view.bottom_margin() > padding
                    && (view.bottom_margin() - 3 * zoomed_height).abs() <= 3
            });
            gtk::style_context_remove_provider_for_display(&display, &css);
            window.destroy();
        });
    }

    // One test: GTK objects must stay on the thread that initialized GTK.
    #[test]
    fn line_commands() {
        crate::gtk_test::run(|| {
            let Some(b) = buf("se a {\n    x = 1\n\n    y = 2\n}\n") else {
                return;
            };

            // Comment a block at its common indentation, skipping the blank line.
            select(&b, 1, 0, 4, 0);
            toggle_comment(&b);
            assert_eq!(text(&b), "se a {\n    // x = 1\n\n    // y = 2\n}\n");
            // Again: uncomment.
            toggle_comment(&b);
            assert_eq!(text(&b), "se a {\n    x = 1\n\n    y = 2\n}\n");
            // One undo step each.
            b.undo();
            assert_eq!(text(&b), "se a {\n    // x = 1\n\n    // y = 2\n}\n");
            b.undo();
            assert_eq!(text(&b), "se a {\n    x = 1\n\n    y = 2\n}\n");

            // Cursor line only; `//x` (no space) also uncomments.
            b.set_text("a\n//b\n");
            put(&b, 0, 1);
            toggle_comment(&b);
            assert_eq!(text(&b), "// a\n//b\n");
            put(&b, 1, 0);
            toggle_comment(&b);
            assert_eq!(text(&b), "// a\nb\n");

            // Duplicate the cursor line; the cursor goes to the copy.
            b.set_text("um\ndois\n");
            put(&b, 0, 1);
            duplicate_lines(&b);
            assert_eq!(text(&b), "um\num\ndois\n");
            assert_eq!(cursor(&b), (1, 1));
            b.undo();
            assert_eq!(text(&b), "um\ndois\n");
            // Duplicate a selected block, last line without a newline.
            b.set_text("a\nb");
            select(&b, 0, 0, 1, 1);
            duplicate_lines(&b);
            assert_eq!(text(&b), "a\nb\na\nb");

            // Move down and up, keeping the column.
            b.set_text("1\n22\n3\n");
            put(&b, 1, 1);
            move_lines(&b, false);
            assert_eq!(text(&b), "1\n3\n22\n");
            assert_eq!(cursor(&b), (2, 1));
            // Already the last real line: nothing happens.
            move_lines(&b, false);
            assert_eq!(text(&b), "1\n3\n22\n");
            move_lines(&b, true);
            move_lines(&b, true);
            assert_eq!(text(&b), "22\n1\n3\n");
            move_lines(&b, true);
            assert_eq!(text(&b), "22\n1\n3\n");
            b.undo();
            assert_eq!(text(&b), "1\n22\n3\n");
            // A selected block moves as one.
            select(&b, 0, 0, 2, 0);
            move_lines(&b, false);
            assert_eq!(text(&b), "3\n1\n22\n");
            let (s, e) = b.selection_bounds().unwrap();
            assert_eq!((s.line(), e.line()), (1, 3));
        });
    }
}
