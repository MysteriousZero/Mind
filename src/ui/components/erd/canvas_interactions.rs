use super::canvas::{CanvasState, DragMode, ErdCanvas};
use crate::ui::components::erd::renderer::{self, ErdRenderState};
use gtk::prelude::*;
use gtk::{
    Button, EventControllerMotion, EventControllerScroll, EventControllerScrollFlags, GestureClick,
    GestureDrag, gdk, glib,
};
use std::cell::Cell;
use std::rc::Rc;

impl ErdCanvas {
    pub(super) fn wire_draw(&self) {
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

    pub(super) fn wire_toolbar(
        &self,
        zoom_out: &Button,
        zoom_in: &Button,
        fit: &Button,
        reset: &Button,
    ) {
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

    pub(super) fn wire_interactions(&self) {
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
