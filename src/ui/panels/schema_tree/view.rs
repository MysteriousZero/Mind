use super::{SchemaNodeKind, SchemaTreeNode, TreeState};
use crate::ui::components::icon;
use gtk::glib;
use gtk::prelude::*;
use std::collections::HashSet;

pub fn build_view<A>(
    model: gtk::TreeListModel,
    on_activate: A,
) -> (gtk::ListView, gtk::SingleSelection)
where
    A: Fn(&SchemaTreeNode) + 'static,
{
    let selection = gtk::SingleSelection::new(Some(model));
    selection.set_autoselect(false);
    selection.set_can_unselect(true);

    let factory = gtk::SignalListItemFactory::new();

    // Create the visual structure for each row.
    factory.connect_setup(|_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("Expected ListItem");

        let expander = gtk::TreeExpander::new();

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.set_margin_top(2);
        row.set_margin_bottom(2);

        let icon = gtk::Image::new();
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);

        let detail = gtk::Label::new(None);
        detail.add_css_class("dim-label");
        detail.add_css_class("caption");
        detail.set_xalign(1.0);
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        detail.set_max_width_chars(11);
        detail.set_visible(false);

        let erd_button = gtk::Button::new();
        erd_button.set_child(Some(&icon::sized_image("git-fork", 14)));
        erd_button.set_tooltip_text(Some("Schema Diagram (Ctrl+Shift+D)"));
        erd_button.add_css_class("flat");
        erd_button.add_css_class("schema-row-action");
        erd_button.set_action_name(Some("win.show-erd"));
        erd_button.set_visible(false);

        row.append(&icon);
        row.append(&label);
        row.append(&detail);
        row.append(&erd_button);

        expander.set_child(Some(&row));
        list_item.set_child(Some(&expander));
    });

    // Populate each row with its tree node's data.
    factory.connect_bind(|_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("Expected ListItem");

        let Some(list_row) = list_item
            .item()
            .and_then(|item| item.downcast::<gtk::TreeListRow>().ok())
        else {
            return;
        };

        let Some(object) = list_row
            .item()
            .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        else {
            return;
        };

        let node = object.borrow::<SchemaTreeNode>();

        let Some(expander) = list_item
            .child()
            .and_then(|child| child.downcast::<gtk::TreeExpander>().ok())
        else {
            return;
        };

        expander.set_list_row(Some(&list_row));

        if let Some(row) = expander.child()
            && let Ok(row) = row.downcast::<gtk::Box>()
            && let Some(icon) = row.first_child().and_downcast::<gtk::Image>()
        {
            if node.icon_name.starts_with('/') {
                let svg = icon::from_resource(&node.icon_name);
                icon.set_paintable(Some(&svg));
                icon.set_pixel_size(16);
            } else {
                icon.set_icon_name(Some(&node.icon_name));
            }

            if let Some(label) = icon.next_sibling().and_downcast::<gtk::Label>() {
                label.set_text(&node.label);

                if let Some(detail) = label.next_sibling().and_downcast::<gtk::Label>() {
                    if let Some(detail_text) = node.detail.as_deref() {
                        detail.set_text(detail_text);
                        detail.set_visible(true);
                    } else {
                        detail.set_text("");
                        detail.set_visible(false);
                    }
                    row.set_tooltip_text(node.tooltip.as_deref());

                    if let Some(erd_button) = detail.next_sibling().and_downcast::<gtk::Button>() {
                        erd_button.set_visible(matches!(node.kind, SchemaNodeKind::Database));
                    }
                }
            }
        }
    });

    let list_view = gtk::ListView::new(Some(selection.clone()), Some(factory));
    list_view.add_css_class("schema-tree");

    list_view.connect_activate(move |view, position| {
        let Some(object) = view
            .model()
            .and_then(|model| model.item(position))
            .and_then(|item| item.downcast::<gtk::TreeListRow>().ok())
            .and_then(|list_row| list_row.item())
            .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        else {
            return;
        };

        let node = object.borrow::<SchemaTreeNode>();
        on_activate(&node);
    });

    (list_view, selection)
}

fn row_path(row: &gtk::TreeListRow) -> Vec<String> {
    let mut path = Vec::new();
    let mut current = Some(row.clone());

    while let Some(tree_row) = current {
        if let Some(object) = tree_row
            .item()
            .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        {
            path.push(object.borrow::<SchemaTreeNode>().label.clone());
        }
        current = tree_row.parent();
    }

    path.reverse();
    path
}

pub fn capture_state(model: &gtk::TreeListModel, selection: &gtk::SingleSelection) -> TreeState {
    let mut expanded_paths = HashSet::new();

    for index in 0..model.n_items() {
        if let Some(row) = model.row(index)
            && row.is_expanded()
        {
            expanded_paths.insert(row_path(&row));
        }
    }

    let selected_path = selection
        .selected_item()
        .and_then(|item| item.downcast::<gtk::TreeListRow>().ok())
        .map(|row| row_path(&row));

    TreeState {
        expanded_paths,
        selected_path,
    }
}

pub fn restore_state(
    model: &gtk::TreeListModel,
    selection: &gtk::SingleSelection,
    state: &TreeState,
) {
    let mut index = 0;
    while index < model.n_items() {
        if let Some(row) = model.row(index) {
            let path = row_path(&row);
            if state.expanded_paths.contains(&path) {
                row.set_expanded(true);
            }
        }
        index += 1;
    }

    if let Some(selected_path) = &state.selected_path {
        for index in 0..model.n_items() {
            if let Some(row) = model.row(index)
                && &row_path(&row) == selected_path
            {
                selection.set_selected(index);
                break;
            }
        }
    }
}

pub fn select_path(
    model: &gtk::TreeListModel,
    selection: &gtk::SingleSelection,
    list_view: &gtk::ListView,
    target_path: &[String],
) -> bool {
    if target_path.is_empty() {
        return false;
    }

    for depth in 1..=target_path.len() {
        let prefix = &target_path[..depth];
        let mut matched_idx = None;

        for index in 0..model.n_items() {
            if let Some(row) = model.row(index)
                && row_path(&row) == prefix
            {
                if depth < target_path.len() {
                    row.set_expanded(true);
                }
                matched_idx = Some(index);
                break;
            }
        }

        let Some(index) = matched_idx else {
            return false;
        };

        if depth == target_path.len() {
            selection.set_selected(index);
            list_view.scroll_to(index, gtk::ListScrollFlags::NONE, None);
            return true;
        }
    }

    false
}
