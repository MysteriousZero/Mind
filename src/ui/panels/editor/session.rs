use super::EditorPanel;
use crate::db::editor_session::SavedTabSnapshot;
use gtk::ScrolledWindow;
use gtk::prelude::*;
use sourceview5::Buffer;

pub fn compute_is_dirty(sql_text: &str, saved_baseline: &str) -> bool {
    !(saved_baseline.is_empty() && sql_text.trim().is_empty()) && sql_text != saved_baseline
}

impl EditorPanel {
    pub(super) fn emit_session_dirty(&self) {
        if self.suppress_session_dirty.get() {
            return;
        }
        if let Some(callback) = self.on_session_dirty.borrow().as_ref() {
            callback();
        }
    }

    pub fn mark_buffer_saved(&self, buffer: &Buffer, new_title: Option<&str>) {
        let updated = {
            let mut tabs = self.tabs.borrow_mut();
            if let Some(tab) = tabs.iter_mut().find(|t| &t.buffer == buffer) {
                let text = buffer
                    .text(&buffer.start_iter(), &buffer.end_iter(), false)
                    .to_string();
                *tab.saved_baseline.borrow_mut() = text;
                if let Some(title) = new_title.map(str::trim).filter(|t| !t.is_empty()) {
                    tab.title = title.to_string();
                    tab.tab_label.set_text(title);
                }
                tab.sync_dirty();
                true
            } else {
                false
            }
        };
        if updated {
            self.emit_session_dirty();
        }
    }

    pub fn snapshot_tabs(&self) -> Vec<SavedTabSnapshot> {
        let active_widget = self.pages_stack.visible_child();
        let tabs = self.tabs.borrow();
        let mut out = Vec::with_capacity(tabs.len());
        for tab in tabs.iter() {
            let sql_text = tab
                .buffer
                .text(&tab.buffer.start_iter(), &tab.buffer.end_iter(), false)
                .to_string();
            let cursor = tab.buffer.iter_at_mark(&tab.buffer.get_insert());
            let is_active = active_widget
                .as_ref()
                .is_some_and(|w| w == tab.page.upcast_ref::<gtk::Widget>());
            out.push(SavedTabSnapshot {
                title: tab.title.clone(),
                sql_text,
                saved_baseline: tab.saved_baseline.borrow().clone(),
                cursor_offset: cursor.offset(),
                is_active,
            });
        }
        out
    }

    pub fn restore_tabs(&self, snapshots: &[SavedTabSnapshot]) {
        self.suppress_session_dirty.set(true);
        self.close_all_tabs();

        if snapshots.is_empty() {
            self.suppress_session_dirty.set(false);
            self.ensure_tab_open();
            return;
        }

        let mut active_page: Option<ScrolledWindow> = None;
        for snap in snapshots {
            let title = if snap.title.trim().is_empty() {
                None
            } else {
                Some(snap.title.as_str())
            };
            let buffer = self.new_tab_with_title(title);
            buffer.set_text(&snap.sql_text);

            let clamped = snap.cursor_offset.clamp(0, buffer.char_count());
            let cursor_iter = buffer.iter_at_offset(clamped);
            buffer.place_cursor(&cursor_iter);

            if let Some(tab) = self.tabs.borrow().iter().find(|t| t.buffer == buffer) {
                *tab.saved_baseline.borrow_mut() = snap.saved_baseline.clone();
                tab.sync_dirty();
                if snap.is_active {
                    active_page = Some(tab.page.clone());
                }
            }
        }

        if let Some(page) = active_page {
            self.select_page(&page);
        }

        self.suppress_session_dirty.set(false);
    }

    pub fn open_sql(&self, preferred_title: Option<&str>, sql: &str) {
        let resolved_title = preferred_title.and_then(|title| {
            let trimmed = title.trim();
            if trimmed.is_empty() {
                return None;
            }
            let already_open = self.tabs.borrow().iter().any(|tab| tab.title == trimmed);
            (!already_open).then(|| trimmed.to_string())
        });

        if let Some(active) = self.pages_stack.visible_child() {
            let empty_active = {
                let mut tabs = self.tabs.borrow_mut();
                tabs.iter_mut()
                    .find(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active)
                    .and_then(|tab| {
                        let existing = tab.buffer.text(
                            &tab.buffer.start_iter(),
                            &tab.buffer.end_iter(),
                            false,
                        );
                        if existing.trim().is_empty() {
                            if let Some(new_title) = &resolved_title {
                                tab.title = new_title.clone();
                                tab.tab_label.set_text(new_title);
                            }
                            *tab.saved_baseline.borrow_mut() = if preferred_title.is_some() {
                                sql.to_string()
                            } else {
                                String::new()
                            };
                            Some((tab.buffer.clone(), tab.view.clone(), tab.clone()))
                        } else {
                            None
                        }
                    })
            };

            if let Some((buffer, view, tab)) = empty_active {
                buffer.set_text(sql);
                tab.sync_dirty();
                view.grab_focus();
                self.emit_session_dirty();
                return;
            }
        }

        let buffer = self.new_tab_with_title(resolved_title.as_deref());
        buffer.set_text(sql);
        if let Some(tab) = self.tabs.borrow().iter().find(|t| t.buffer == buffer) {
            *tab.saved_baseline.borrow_mut() = if preferred_title.is_some() {
                sql.to_string()
            } else {
                String::new()
            };
            tab.sync_dirty();
        }
        self.emit_session_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::compute_is_dirty;

    #[test]
    fn computes_dirty_state_from_text_and_saved_baseline() {
        assert!(!compute_is_dirty("", ""));
        assert!(!compute_is_dirty("   \n  ", ""));
        assert!(compute_is_dirty("SELECT 1;", ""));
        assert!(!compute_is_dirty("SELECT 1;", "SELECT 1;"));
        assert!(compute_is_dirty("SELECT 2;", "SELECT 1;"));
        assert!(compute_is_dirty("", "SELECT 1;"));
    }
}
