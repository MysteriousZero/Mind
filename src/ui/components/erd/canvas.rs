use crate::db::schema::SchemaSnapshot;
use crate::services::erd::layout::{self, ErdGraphLayout};
use crate::services::erd::model::{self, ErdModel};
use crate::ui::components::erd::renderer::{self, ErdRenderState};
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, DrawingArea, DropDown, EventControllerMotion,
    EventControllerScroll, EventControllerScrollFlags, GestureClick, GestureDrag, Label,
    Orientation, Separator, StringList, ToggleButton, gdk, glib,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

const MIN_ZOOM: f64 = 0.25;
const MAX_ZOOM: f64 = 2.50;

#[derive(Clone)]
enum DragMode {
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

struct CanvasState {
    raw_model: ErdModel,
    model: ErdModel,
    layout: ErdGraphLayout,
    saved_positions: HashMap<String, (f64, f64)>,
    schema_filter: Option<String>,
    show_enums: bool,
    pan_x: f64,
    pan_y: f64,
    zoom: f64,
    selected_table: Option<String>,
    hovered_table: Option<String>,
    drag_mode: DragMode,
    cursor_x: f64,
    cursor_y: f64,
    needs_initial_fit: bool,
}

type SelectTableCallback = Rc<RefCell<Option<Rc<dyn Fn(Option<&str>)>>>>;
type OpenTableCallback = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;

#[derive(Clone)]
pub struct ErdCanvas {
    pub root: GtkBox,
    area: DrawingArea,
    summary_label: Label,
    schema_dropdown: DropDown,
    enums_toggle: ToggleButton,
    updating_controls: Rc<Cell<bool>>,
    zoom_label: Label,
    state: Rc<RefCell<CanvasState>>,
    on_select_table: SelectTableCallback,
    on_open_table: OpenTableCallback,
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

    fn wire_filter_controls(&self) {
        let canvas_for_schema = self.clone();
        self.schema_dropdown
            .connect_selected_notify(move |dropdown| {
                if canvas_for_schema.updating_controls.get() {
                    return;
                }
                let idx = dropdown.selected();
                let selected_schema = if idx == 0 || idx == gtk::INVALID_LIST_POSITION {
                    None
                } else {
                    dropdown
                        .selected_item()
                        .and_then(|item| item.downcast::<gtk::StringObject>().ok())
                        .map(|obj| obj.string().to_string())
                };
                {
                    let mut st = canvas_for_schema.state.borrow_mut();
                    st.schema_filter = selected_schema;
                }
                canvas_for_schema.rebuild_filtered_layout(true);
            });

        let canvas_for_enums = self.clone();
        self.enums_toggle.connect_toggled(move |toggle| {
            if canvas_for_enums.updating_controls.get() {
                return;
            }
            {
                let mut st = canvas_for_enums.state.borrow_mut();
                st.show_enums = toggle.is_active();
            }
            canvas_for_enums.rebuild_filtered_layout(false);
        });
    }

    fn sync_filter_controls(&self) {
        self.updating_controls.set(true);
        let (schemas, active_filter, has_enums, show_enums) = {
            let st = self.state.borrow();
            (
                st.raw_model.schemas.clone(),
                st.schema_filter.clone(),
                !st.raw_model.enums.is_empty(),
                st.show_enums,
            )
        };

        if schemas.is_empty() {
            self.schema_dropdown.set_visible(false);
        } else {
            let mut items = Vec::with_capacity(schemas.len() + 1);
            items.push("All Schemas".to_string());
            items.extend(schemas.iter().cloned());
            let refs: Vec<&str> = items.iter().map(String::as_str).collect();
            self.schema_dropdown
                .set_model(Some(&StringList::new(&refs)));
            let selected_idx = active_filter
                .as_deref()
                .and_then(|f| schemas.iter().position(|s| s == f).map(|i| (i + 1) as u32))
                .unwrap_or(0);
            self.schema_dropdown.set_selected(selected_idx);
            self.schema_dropdown.set_visible(true);
        }

        self.enums_toggle.set_active(show_enums);
        self.enums_toggle.set_visible(has_enums);
        self.updating_controls.set(false);
    }

    fn rebuild_filtered_layout(&self, refit: bool) {
        {
            let mut st = self.state.borrow_mut();
            let filtered = st
                .raw_model
                .filtered(st.schema_filter.as_deref(), st.show_enums);
            let layout = layout::merge_with_saved_positions(&filtered, &st.saved_positions);
            if st
                .selected_table
                .as_deref()
                .is_some_and(|sel| !layout.nodes.contains_key(sel))
            {
                st.selected_table = None;
            }
            st.hovered_table = None;
            st.model = filtered;
            st.layout = layout;
        }
        self.update_summary();
        if refit {
            self.fit_to_view();
        } else {
            self.area.queue_draw();
        }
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

    pub fn fit_to_view(&self) {
        let w = self.area.width() as f64;
        let h = self.area.height() as f64;
        if w <= 20.0 || h <= 20.0 {
            self.state.borrow_mut().needs_initial_fit = true;
            return;
        }

        {
            let mut st = self.state.borrow_mut();
            st.needs_initial_fit = false;
            if st.layout.nodes.is_empty() {
                st.pan_x = 0.0;
                st.pan_y = 0.0;
                st.zoom = 1.0;
            } else {
                let (min_x, min_y, bw, bh) = st.layout.bounds();
                let pad = 36.0;
                let zx = ((w - pad * 2.0) / bw.max(1.0)).max(MIN_ZOOM);
                let zy = ((h - pad * 2.0) / bh.max(1.0)).max(MIN_ZOOM);
                let zoom = zx.min(zy).clamp(MIN_ZOOM, 1.15);
                st.zoom = zoom;
                st.pan_x = (w - bw * zoom) * 0.5 - min_x * zoom;
                st.pan_y = (h - bh * zoom) * 0.5 - min_y * zoom;
            }
        }
        self.update_zoom_label();
        self.area.queue_draw();
    }

    fn zoom_at(&self, factor: f64, anchor_x: f64, anchor_y: f64) {
        {
            let mut st = self.state.borrow_mut();
            let old_zoom = st.zoom;
            let new_zoom = (old_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
            if (new_zoom - old_zoom).abs() < f64::EPSILON {
                return;
            }
            let wx = (anchor_x - st.pan_x) / old_zoom;
            let wy = (anchor_y - st.pan_y) / old_zoom;
            st.zoom = new_zoom;
            st.pan_x = anchor_x - wx * new_zoom;
            st.pan_y = anchor_y - wy * new_zoom;
        }
        self.update_zoom_label();
        self.area.queue_draw();
    }

    fn update_summary(&self) {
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

    fn update_zoom_label(&self) {
        let zoom = self.state.borrow().zoom;
        self.zoom_label
            .set_text(&format!("{}%", (zoom * 100.0).round() as i32));
    }

    fn wire_draw(&self) {
        let state = self.state.clone();
        self.area.set_draw_func(move |_, cr, width, height| {
            let st = state.borrow();
            let render_state = ErdRenderState {
                model: &st.model,
                layout: &st.layout,
                pan_x: st.pan_x,
                pan_y: st.pan_y,
                zoom: st.zoom,
                selected_table: st.selected_table.as_deref(),
                hovered_table: st.hovered_table.as_deref(),
            };
            renderer::draw(cr, width, height, &render_state);
        });

        let canvas = self.clone();
        self.area.connect_resize(move |_, _, _| {
            if canvas.state.borrow().needs_initial_fit {
                canvas.fit_to_view();
            }
        });
    }

    fn wire_toolbar(&self, zoom_out: &Button, zoom_in: &Button, fit: &Button, reset: &Button) {
        {
            let c = self.clone();
            zoom_out.connect_clicked(move |_| {
                let cx = c.area.width() as f64 * 0.5;
                let cy = c.area.height() as f64 * 0.5;
                c.zoom_at(1.0 / 1.15, cx, cy);
            });
        }
        {
            let c = self.clone();
            zoom_in.connect_clicked(move |_| {
                let cx = c.area.width() as f64 * 0.5;
                let cy = c.area.height() as f64 * 0.5;
                c.zoom_at(1.15, cx, cy);
            });
        }
        {
            let c = self.clone();
            fit.connect_clicked(move |_| c.fit_to_view());
        }
        {
            let c = self.clone();
            reset.connect_clicked(move |_| c.reset_layout());
        }
    }

    fn wire_interactions(&self) {
        // Hover & pointer tracking for zoom anchor and card highlight.
        {
            let motion = EventControllerMotion::new();
            let state = self.state.clone();
            let area = self.area.clone();
            motion.connect_motion(move |_, x, y| {
                let mut st = state.borrow_mut();
                st.cursor_x = x;
                st.cursor_y = y;
                let hit = hit_test(&st, x, y);
                if st.hovered_table != hit {
                    st.hovered_table = hit;
                    area.queue_draw();
                }
            });
            let state_leave = self.state.clone();
            let area_leave = self.area.clone();
            motion.connect_leave(move |_| {
                let mut st = state_leave.borrow_mut();
                if st.hovered_table.take().is_some() {
                    area_leave.queue_draw();
                }
            });
            self.area.add_controller(motion);
        }

        // Scroll wheel zoom centered on cursor.
        {
            let scroll = EventControllerScroll::new(EventControllerScrollFlags::VERTICAL);
            let canvas = self.clone();
            scroll.connect_scroll(move |_, _, dy| {
                if dy.abs() < f64::EPSILON {
                    return glib::Propagation::Proceed;
                }
                let factor = if dy < 0.0 { 1.12 } else { 1.0 / 1.12 };
                let (ax, ay) = {
                    let st = canvas.state.borrow();
                    (st.cursor_x, st.cursor_y)
                };
                canvas.zoom_at(factor, ax, ay);
                glib::Propagation::Stop
            });
            self.area.add_controller(scroll);
        }

        // Drag table card or pan canvas.
        {
            let drag = GestureDrag::builder().button(0).build();
            let did_move = Rc::new(Cell::new(false));
            {
                let state = self.state.clone();
                let area = self.area.clone();
                let did_move = did_move.clone();
                drag.connect_drag_begin(move |gesture, x, y| {
                    did_move.set(false);
                    let btn = gesture.current_button();
                    let mut st = state.borrow_mut();
                    st.cursor_x = x;
                    st.cursor_y = y;

                    if btn == gdk::BUTTON_PRIMARY
                        && let Some(tbl) = hit_test(&st, x, y)
                    {
                        if let Some(pos) = st.layout.node_order.iter().position(|n| n == &tbl) {
                            let name = st.layout.node_order.remove(pos);
                            st.layout.node_order.push(name);
                        }
                        let (orig_x, orig_y) = st
                            .layout
                            .nodes
                            .get(&tbl)
                            .map(|n| (n.x, n.y))
                            .unwrap_or((0.0, 0.0));
                        st.selected_table = Some(tbl.clone());
                        st.drag_mode = DragMode::Node {
                            table_name: tbl,
                            orig_x,
                            orig_y,
                        };
                        area.queue_draw();
                    } else if btn == gdk::BUTTON_PRIMARY || btn == gdk::BUTTON_MIDDLE {
                        st.drag_mode = DragMode::Pan {
                            orig_pan_x: st.pan_x,
                            orig_pan_y: st.pan_y,
                        };
                    }
                });
            }
            {
                let state = self.state.clone();
                let area = self.area.clone();
                let did_move = did_move.clone();
                drag.connect_drag_update(move |_, dx, dy| {
                    if dx.abs() > 2.0 || dy.abs() > 2.0 {
                        did_move.set(true);
                    }
                    let mut st = state.borrow_mut();
                    match st.drag_mode.clone() {
                        DragMode::Pan {
                            orig_pan_x,
                            orig_pan_y,
                        } => {
                            st.pan_x = orig_pan_x + dx;
                            st.pan_y = orig_pan_y + dy;
                            area.queue_draw();
                        }
                        DragMode::Node {
                            table_name,
                            orig_x,
                            orig_y,
                        } => {
                            let nx = orig_x + dx / st.zoom;
                            let ny = orig_y + dy / st.zoom;
                            if let Some(node) = st.layout.nodes.get_mut(&table_name) {
                                node.x = nx;
                                node.y = ny;
                            }
                            st.saved_positions.insert(table_name, (nx, ny));
                            area.queue_draw();
                        }
                        DragMode::None => {}
                    }
                });
            }
            {
                let state = self.state.clone();
                drag.connect_drag_end(move |_, _, _| {
                    state.borrow_mut().drag_mode = DragMode::None;
                });
            }
            self.area.add_controller(drag);
        }

        // Click to select / Double-click to open in explorer.
        {
            let click = GestureClick::builder().button(gdk::BUTTON_PRIMARY).build();
            let state = self.state.clone();
            let area = self.area.clone();
            let on_select = self.on_select_table.clone();
            let on_open = self.on_open_table.clone();

            click.connect_pressed(move |_, n_press, x, y| {
                let hit = {
                    let mut st = state.borrow_mut();
                    let hit = hit_test(&st, x, y);
                    st.selected_table = hit.clone();
                    hit
                };
                area.queue_draw();

                if n_press == 2
                    && let Some(node_key) = hit
                {
                    let is_table = state.borrow().model.table(&node_key).is_some();
                    if is_table && let Some(cb) = on_open.borrow().as_ref() {
                        cb(&node_key);
                    }
                } else if let Some(cb) = on_select.borrow().as_ref() {
                    let table_sel = hit
                        .as_deref()
                        .filter(|k| state.borrow().model.table(k).is_some());
                    cb(table_sel);
                }
            });
            self.area.add_controller(click);
        }

        // Tooltip showing table/enum details on hover.
        {
            let state = self.state.clone();
            self.area
                .connect_query_tooltip(move |_, x, y, _, tooltip| {
                    let st = state.borrow();
                    let Some(node_key) = hit_test(&st, x as f64, y as f64) else {
                        return false;
                    };
                    if let Some(tbl) = st.model.table(&node_key) {
                        let rel_count = st
                            .model
                            .relationships
                            .iter()
                            .filter(|r| r.from_table == node_key || r.to_table == node_key)
                            .count();
                        tooltip.set_text(Some(&format!(
                            "{} · {} column(s) · {} relationship(s)\nDouble-click to inspect in explorer",
                            tbl.name,
                            tbl.columns.len(),
                            rel_count
                        )));
                        return true;
                    }
                    if let Some(enum_ty) = st.model.enum_by_node_key(&node_key) {
                        let usage_count = st
                            .model
                            .enum_usages
                            .iter()
                            .filter(|u| u.enum_name == enum_ty.name)
                            .count();
                        tooltip.set_text(Some(&format!(
                            "{} (enum · schema {}) · {} value(s) · used by {} column(s)",
                            enum_ty.name,
                            enum_ty.schema_name,
                            enum_ty.values.len(),
                            usage_count
                        )));
                        return true;
                    }
                    false
                });
        }
    }
}

fn hit_test(st: &CanvasState, sx: f64, sy: f64) -> Option<String> {
    let wx = (sx - st.pan_x) / st.zoom;
    let wy = (sy - st.pan_y) / st.zoom;
    st.layout
        .node_order
        .iter()
        .rev()
        .find(|name| {
            st.layout
                .nodes
                .get(*name)
                .is_some_and(|n| n.contains(wx, wy))
        })
        .cloned()
}

fn toolbar_icon_button(icon_name: &str, tooltip: &str) -> Button {
    let button = Button::new();
    button.set_child(Some(&icon::sized_image(icon_name, 14)));
    button.set_tooltip_text(Some(tooltip));
    button.add_css_class("flat");
    button
}
