use super::canvas::{ErdCanvas, MAX_ZOOM, MIN_ZOOM};
use crate::services::erd::layout;
use gtk::StringList;
use gtk::prelude::*;

impl ErdCanvas {
    pub(super) fn wire_filter_controls(&self) {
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

    pub(super) fn sync_filter_controls(&self) {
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

    pub(super) fn rebuild_filtered_layout(&self, refit: bool) {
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

    pub(super) fn zoom_at(&self, factor: f64, anchor_x: f64, anchor_y: f64) {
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
}
