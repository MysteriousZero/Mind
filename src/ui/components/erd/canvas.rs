use crate::db::schema::SchemaSnapshot;
use crate::services::erd::layout::{self, ErdGraphLayout};
use crate::services::erd::model::{self, ErdModel};
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, DrawingArea, DropDown, Label, Orientation, Separator,
    ToggleButton,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

pub(super) const MIN_ZOOM: f64 = 0.25;
pub(super) const MAX_ZOOM: f64 = 2.50;

#[derive(Clone)]
pub(super) enum DragMode {
    None,
    Pan {
        orig_pan_x: f64,
        orig_pan_y: f64,
    },
    Node {
        table_name: String,
        orig_x: f64,
        orig_y: f64,
    },
}

pub(super) struct CanvasState {
    pub(super) raw_model: ErdModel,
    pub(super) model: ErdModel,
    pub(super) layout: ErdGraphLayout,
    pub(super) saved_positions: HashMap<String, (f64, f64)>,
    pub(super) schema_filter: Option<String>,
    pub(super) show_enums: bool,
    pub(super) pan_x: f64,
    pub(super) pan_y: f64,
    pub(super) zoom: f64,
    pub(super) selected_table: Option<String>,
    pub(super) hovered_table: Option<String>,
    pub(super) drag_mode: DragMode,
    pub(super) cursor_x: f64,
    pub(super) cursor_y: f64,
    pub(super) needs_initial_fit: bool,
}

type SelectTableCallback = Rc<RefCell<Option<Rc<dyn Fn(Option<&str>)>>>>;
type OpenTableCallback = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;

#[derive(Clone)]
pub struct ErdCanvas {
    pub root: GtkBox,
    pub(super) area: DrawingArea,
    summary_label: Label,
    pub(super) schema_dropdown: DropDown,
    pub(super) enums_toggle: ToggleButton,
    pub(super) updating_controls: Rc<Cell<bool>>,
    zoom_label: Label,
    pub(super) state: Rc<RefCell<CanvasState>>,
    pub(super) on_select_table: SelectTableCallback,
    pub(super) on_open_table: OpenTableCallback,
}

impl ErdCanvas {
    pub fn build() -> Self {
        let root = GtkBox::new(Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);

        let toolbar = GtkBox::new(Orientation::Horizontal, 4);
        toolbar.add_css_class("results-subbar");

        let summary_label = Label::new(Some("No tables loaded"));
        summary_label.add_css_class("dim-label");
        summary_label.add_css_class("caption");
        summary_label.set_xalign(0.0);
        summary_label.set_hexpand(true);

        let schema_dropdown = DropDown::from_strings(&["All Schemas"]);
        schema_dropdown.set_tooltip_text(Some("Filter diagram by PostgreSQL schema"));
        schema_dropdown.set_visible(false);

        let enums_toggle = ToggleButton::with_label("Enums");
        enums_toggle.set_active(true);
        enums_toggle.add_css_class("flat");
        enums_toggle.set_tooltip_text(Some("Show or hide PostgreSQL enum type cards"));
        enums_toggle.set_visible(false);

        let zoom_out_btn = toolbar_icon_button("zoom-out", "Zoom out");
        let zoom_label = Label::new(Some("100%"));
        zoom_label.add_css_class("dim-label");
        zoom_label.add_css_class("caption");
        zoom_label.set_width_chars(5);
        zoom_label.set_halign(Align::Center);
        let zoom_in_btn = toolbar_icon_button("zoom-in", "Zoom in");
        let fit_btn = toolbar_icon_button("maximize-2", "Fit diagram to view");
        let reset_layout_btn = toolbar_icon_button("wand-sparkles", "Reset auto layout");

        toolbar.append(&summary_label);
        toolbar.append(&schema_dropdown);
        toolbar.append(&enums_toggle);
        toolbar.append(&zoom_out_btn);
        toolbar.append(&zoom_label);
        toolbar.append(&zoom_in_btn);
        toolbar.append(&fit_btn);
        toolbar.append(&reset_layout_btn);

        let area = DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_has_tooltip(true);

        root.append(&toolbar);
        root.append(&Separator::new(Orientation::Horizontal));
        root.append(&area);

        let state = Rc::new(RefCell::new(CanvasState {
            raw_model: ErdModel::default(),
            model: ErdModel::default(),
            layout: ErdGraphLayout::default(),
            saved_positions: HashMap::new(),
            schema_filter: None,
            show_enums: true,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
            selected_table: None,
            hovered_table: None,
            drag_mode: DragMode::None,
            cursor_x: 0.0,
            cursor_y: 0.0,
            needs_initial_fit: true,
        }));

        let canvas = Self {
            root,
            area: area.clone(),
            summary_label,
            schema_dropdown,
            enums_toggle,
            updating_controls: Rc::new(Cell::new(false)),
            zoom_label,
            state,
            on_select_table: Rc::new(RefCell::new(None)),
            on_open_table: Rc::new(RefCell::new(None)),
        };

        canvas.wire_draw();
        canvas.wire_interactions();
        canvas.wire_toolbar(&zoom_out_btn, &zoom_in_btn, &fit_btn, &reset_layout_btn);
        canvas.wire_filter_controls();
        canvas
    }

    pub fn set_on_select_table(&self, handler: impl Fn(Option<&str>) + 'static) {
        *self.on_select_table.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_open_table(&self, handler: impl Fn(&str) + 'static) {
        *self.on_open_table.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn queue_draw(&self) {
        self.area.queue_draw();
    }

    pub fn set_schema(&self, snapshot: Option<&SchemaSnapshot>) {
        {
            let mut st = self.state.borrow_mut();
            match snapshot {
                Some(snap) => {
                    let raw = model::build_erd_model(snap);
                    let had_nodes = !st.model.tables.is_empty() || !st.model.enums.is_empty();
                    if st
                        .schema_filter
                        .as_deref()
                        .is_some_and(|f| !raw.schemas.iter().any(|s| s == f))
                    {
                        st.schema_filter = None;
                    }
                    let model = raw.filtered(st.schema_filter.as_deref(), st.show_enums);
                    let layout = layout::merge_with_saved_positions(&model, &st.saved_positions);
                    if st
                        .selected_table
                        .as_deref()
                        .is_some_and(|sel| !layout.nodes.contains_key(sel))
                    {
                        st.selected_table = None;
                    }
                    st.hovered_table = None;
                    st.raw_model = raw;
                    st.model = model;
                    st.layout = layout;
                    if !had_nodes {
                        st.needs_initial_fit = true;
                    }
                }
                None => {
                    st.raw_model = ErdModel::default();
                    st.model = ErdModel::default();
                    st.layout = ErdGraphLayout::default();
                    st.saved_positions.clear();
                    st.schema_filter = None;
                    st.selected_table = None;
                    st.hovered_table = None;
                }
            }
        }
        self.sync_filter_controls();
        self.update_summary();
        if self.state.borrow().needs_initial_fit && self.area.width() > 0 {
            self.fit_to_view();
        } else {
            self.area.queue_draw();
        }
    }

    pub fn reset_layout(&self) {
        {
            let mut st = self.state.borrow_mut();
            st.saved_positions.clear();
            st.layout = layout::compute_layout(&st.model);
        }
        self.fit_to_view();
    }

    pub(super) fn update_summary(&self) {
        let st = self.state.borrow();
        let tables = st.model.tables.len();
        let rels = st.model.relationships.len();
        let enums = st.model.enums.len();
        let summary = if enums > 0 {
            format!("{tables} table(s) · {rels} relationship(s) · {enums} enum(s)")
        } else {
            format!("{tables} table(s) · {rels} relationship(s)")
        };
        self.summary_label.set_text(&summary);
        drop(st);
        self.update_zoom_label();
    }

    pub(super) fn update_zoom_label(&self) {
        let zoom = self.state.borrow().zoom;
        self.zoom_label
            .set_text(&format!("{}%", (zoom * 100.0).round() as i32));
    }
}

fn toolbar_icon_button(icon_name: &str, tooltip: &str) -> Button {
    let button = Button::new();
    button.set_child(Some(&icon::sized_image(icon_name, 14)));
    button.set_tooltip_text(Some(tooltip));
    button.add_css_class("flat");
    button
}
