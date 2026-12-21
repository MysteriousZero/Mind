mod builder;
mod tree;
mod view;

pub use tree::build_database_tree;
pub use view::{build_view, capture_state, restore_state, select_path};

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::collections::HashSet;

#[derive(Debug, Default)]
pub struct TreeState {
    pub expanded_paths: HashSet<Vec<String>>,
    pub selected_path: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub enum SchemaNodeKind {
    Database,
    Group,
    Table(String),
    View(String),
    Item,
}

pub struct SchemaTreeNode {
    pub label: String,
    pub detail: Option<String>,
    pub tooltip: Option<String>,
    pub icon_name: String,
    pub kind: SchemaNodeKind,
    pub children: gio::ListStore,
}

impl SchemaTreeNode {
    pub fn new(label: &str, icon_name: &str) -> Self {
        Self::with_kind(label, icon_name, SchemaNodeKind::Group)
    }

    pub fn with_detail_and_kind(
        label: &str,
        detail: Option<&str>,
        icon_name: &str,
        kind: SchemaNodeKind,
    ) -> Self {
        Self {
            label: label.to_string(),
            detail: detail.map(str::to_string),
            tooltip: None,
            icon_name: icon_name.to_string(),
            kind,
            children: gio::ListStore::new::<glib::BoxedAnyObject>(),
        }
    }

    pub fn with_tooltip(mut self, tooltip: Option<String>) -> Self {
        self.tooltip = tooltip;
        self
    }

    pub fn with_kind(label: &str, icon_name: &str, kind: SchemaNodeKind) -> Self {
        Self::with_detail_and_kind(label, None, icon_name, kind)
    }

    pub fn append_child(&self, child: SchemaTreeNode) {
        let child = glib::BoxedAnyObject::new(child);
        self.children.append(&child);
    }

    pub fn into_object(self) -> glib::BoxedAnyObject {
        glib::BoxedAnyObject::new(self)
    }

    pub fn children(&self) -> gio::ListStore {
        self.children.clone()
    }
}

pub fn build_model(root: gio::ListStore) -> gtk::TreeListModel {
    gtk::TreeListModel::new(root, false, false, |item| {
        let object = item.downcast_ref::<glib::BoxedAnyObject>()?;
        let node = object.borrow::<SchemaTreeNode>();

        if node.children().n_items() == 0 {
            None
        } else {
            Some(node.children().upcast())
        }
    })
}
