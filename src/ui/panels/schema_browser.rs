use gtk::prelude::*;
use gtk::{Box as GtkBox, Label, Orientation};
use std::cell::RefCell;
use std::rc::Rc;

use crate::db::schema::SchemaSnapshot;
use crate::ui::panels::schema_tree::SchemaNodeKind;

type BrowseTableCallback = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;

#[derive(Clone)]
pub struct SchemaBrowserPanel {
    pub root: GtkBox,
    content: GtkBox,
    active_tree: Rc<RefCell<Option<(gtk::TreeListModel, gtk::SingleSelection, gtk::ListView)>>>,
    latest_schema: Rc<RefCell<Option<SchemaSnapshot>>>,
    on_browse_table: BrowseTableCallback,
}

impl SchemaBrowserPanel {
    pub fn set_on_browse_table(&self, handler: impl Fn(&str) + 'static) {
        *self.on_browse_table.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn current_schema(&self) -> Option<SchemaSnapshot> {
        self.latest_schema.borrow().clone()
    }

    pub fn navigate_to_path(&self, target_path: &[String]) -> bool {
        let Some((model, selection, list_view)) = self.active_tree.borrow().clone() else {
            return false;
        };
        let was_visible = self.root.is_visible();
        self.root.set_visible(true);
        let found = super::schema_tree::select_path(&model, &selection, &list_view, target_path);
        if !found {
            self.root.set_visible(was_visible);
        }
        found
    }

    pub fn refresh(&self, snapshot: &SchemaSnapshot) {
        *self.latest_schema.borrow_mut() = Some(snapshot.clone());
        let previous_state = self
            .active_tree
            .borrow()
            .as_ref()
            .map(|(model, selection, _)| super::schema_tree::capture_state(model, selection));

        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }

        let tree_model = super::schema_tree::build_database_tree(snapshot);

        let on_browse_table = self.on_browse_table.clone();
        let (tree_view, selection) =
            super::schema_tree::build_view(tree_model.clone(), move |node| {
                let target_name = match &node.kind {
                    SchemaNodeKind::Table(name) | SchemaNodeKind::View(name) => Some(name.as_str()),
                    _ => None,
                };

                if let Some(name) = target_name
                    && let Some(callback) = on_browse_table.borrow().as_ref()
                {
                    callback(name);
                }
            });

        if let Some(state) = previous_state.as_ref() {
            super::schema_tree::restore_state(&tree_model, &selection, state);
        } else if !snapshot.schemas.is_empty() {
            // Auto-expand Database -> Schemas on first load so PostgreSQL schemas are immediately visible.
            let mut initial_state = super::schema_tree::TreeState::default();
            initial_state
                .expanded_paths
                .insert(vec!["Database".to_string()]);
            initial_state
                .expanded_paths
                .insert(vec!["Database".to_string(), "Schemas".to_string()]);
            super::schema_tree::restore_state(&tree_model, &selection, &initial_state);
        }

        *self.active_tree.borrow_mut() = Some((tree_model, selection, tree_view.clone()));

        let tree_scroll = gtk::ScrolledWindow::new();
        tree_scroll.set_vexpand(true);
        tree_scroll.set_hexpand(true);
        tree_scroll.set_child(Some(&tree_view));

        self.content.append(&tree_scroll);
    }

    pub fn clear(&self) {
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }

        *self.active_tree.borrow_mut() = None;
        *self.latest_schema.borrow_mut() = None;
        self.content.append(&create_placeholder());
    }
}

fn create_placeholder() -> Label {
    let placeholder = Label::new(Some("Connect to a database to explore its objects."));
    placeholder.add_css_class("dim-label");
    placeholder.set_xalign(0.0);
    placeholder.set_wrap(true);
    placeholder.set_margin_start(12);
    placeholder.set_margin_end(12);
    placeholder.set_margin_top(12);
    placeholder
}

pub fn build() -> SchemaBrowserPanel {
    let root = GtkBox::new(Orientation::Vertical, 0);
    root.add_css_class("schema-explorer");

    root.set_width_request(250);
    root.set_hexpand(false);
    root.set_vexpand(true);
    root.set_visible(false);

    let content = GtkBox::new(Orientation::Vertical, 0);
    content.set_vexpand(true);
    content.append(&create_placeholder());

    root.append(&content);

    SchemaBrowserPanel {
        root,
        content,
        active_tree: Rc::new(RefCell::new(None)),
        latest_schema: Rc::new(RefCell::new(None)),
        on_browse_table: Rc::new(RefCell::new(None)),
    }
}
