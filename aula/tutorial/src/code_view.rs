use gtk::glib;
use gtk::prelude::*;

pub const CODE_BLOCK_TAG: &str = "codeblock";

mod imp {
    use super::*;
    use gtk::subclass::prelude::*;
    use gtk::{Snapshot, TextViewLayer, gdk, graphene};

    #[derive(Default)]
    pub struct CodeView;

    #[glib::object_subclass]
    impl ObjectSubclass for CodeView {
        const NAME: &'static str = "ExpressaTutorialCodeView";
        type Type = super::CodeView;
        type ParentType = gtk::TextView;
    }

    impl ObjectImpl for CodeView {}
    impl WidgetImpl for CodeView {}

    impl TextViewImpl for CodeView {
        fn snapshot_layer(&self, layer: TextViewLayer, snapshot: Snapshot) {
            self.parent_snapshot_layer(layer, snapshot.clone());
            if layer != TextViewLayer::BelowText {
                return;
            }

            let view = self.obj();
            let Some(tag) = view.buffer().tag_table().lookup(CODE_BLOCK_TAG) else {
                return;
            };
            let visible = view.visible_rect();
            let x = view.left_margin();
            let width = visible.width() - x - view.right_margin();
            if width <= 0 {
                return;
            }
            let padding = 4;
            let cor = gdk::RGBA::new(0.93, 0.93, 0.93, 1.0);
            let (mut iter, _) = view.line_at_y(visible.y() - padding);

            // One rectangle per fence also covers blank lines without changing the buffer text.
            while iter.has_tag(&tag) || iter.forward_to_tag_toggle(Some(&tag)) {
                let y = view.line_yrange(&iter).0 - padding;
                if y >= visible.y() + visible.height() {
                    break;
                }
                iter.forward_to_tag_toggle(Some(&tag));
                let bottom = view.line_yrange(&iter).0 + padding;
                snapshot.append_color(
                    &cor,
                    &graphene::Rect::new(x as f32, y as f32, width as f32, (bottom - y) as f32),
                );
            }
        }
    }
}

glib::wrapper! {
    pub struct CodeView(ObjectSubclass<imp::CodeView>)
        @extends gtk::TextView, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}
