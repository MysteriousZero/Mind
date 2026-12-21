use super::find_replace_bar::FindReplaceBar;
use gtk::prelude::*;

pub fn format_match_status(
    query_empty: bool,
    regex_err: Option<&str>,
    count: i32,
    pos: i32,
) -> (String, bool) {
    if query_empty {
        return (String::new(), false);
    }
    if let Some(err) = regex_err {
        return (format!("Invalid regex: {err}"), true);
    }
    if count < 0 {
        return ("Searching…".to_string(), false);
    }
    if count == 0 {
        return ("0 matches".to_string(), false);
    }
    if pos > 0 {
        (format!("{pos} of {count}"), false)
    } else {
        (format!("{count} matches"), false)
    }
}

impl FindReplaceBar {
    pub(super) fn find_from_cursor_or_start(&self) {
        let Some((buffer, view, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let start = if let Some((sel_start, _)) = buffer.selection_bounds() {
            sel_start
        } else {
            buffer.iter_at_mark(&buffer.get_insert())
        };
        if let Some((mut m_start, m_end, _wrapped)) = ctx.forward(&start) {
            buffer.select_range(&m_start, &m_end);
            view.scroll_to_iter(&mut m_start, 0.2, false, 0.0, 0.0);
        }
        self.update_status();
    }

    pub fn find_next(&self) {
        let Some((buffer, view, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let start = if let Some((_, sel_end)) = buffer.selection_bounds() {
            sel_end
        } else {
            buffer.iter_at_mark(&buffer.get_insert())
        };
        if let Some((mut m_start, m_end, _wrapped)) = ctx.forward(&start) {
            buffer.select_range(&m_start, &m_end);
            view.scroll_to_iter(&mut m_start, 0.2, false, 0.0, 0.0);
        }
        self.update_status();
    }

    pub fn find_previous(&self) {
        let Some((buffer, view, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let start = if let Some((sel_start, _)) = buffer.selection_bounds() {
            sel_start
        } else {
            buffer.iter_at_mark(&buffer.get_insert())
        };
        if let Some((mut m_start, m_end, _wrapped)) = ctx.backward(&start) {
            buffer.select_range(&m_start, &m_end);
            view.scroll_to_iter(&mut m_start, 0.2, false, 0.0, 0.0);
        }
        self.update_status();
    }

    pub(super) fn replace_current(&self) {
        let Some((buffer, view, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let replacement = self.replace_entry.text().to_string();

        if let Some((mut start, mut end)) = buffer.selection_bounds()
            && ctx.occurrence_position(&start, &end) > 0
        {
            match ctx.replace(&mut start, &mut end, &replacement) {
                Ok(()) => {
                    if let Some((mut next_start, next_end, _)) = ctx.forward(&end) {
                        buffer.select_range(&next_start, &next_end);
                        view.scroll_to_iter(&mut next_start, 0.2, false, 0.0, 0.0);
                    }
                    self.update_status();
                }
                Err(error) => {
                    self.match_label.set_text(&format!("Error: {error}"));
                    self.match_label.add_css_class("error-label");
                }
            }
            return;
        }

        // Not currently positioned on a match: jump to next match first.
        self.find_next();
    }

    pub(super) fn replace_all(&self) {
        let Some((_, _, ctx)) = self.active_target.borrow().clone() else {
            return;
        };
        let replacement = self.replace_entry.text().to_string();
        match ctx.replace_all(&replacement) {
            Ok(_) => self.update_status(),
            Err(error) => {
                self.match_label.set_text(&format!("Error: {error}"));
                self.match_label.add_css_class("error-label");
            }
        }
    }

    pub(super) fn update_status(&self) {
        let query_empty = self.find_entry.text().is_empty();
        let target_guard = self.active_target.borrow();
        let (has_target, text, is_error, has_matches) = match target_guard.as_ref() {
            Some((buffer, _, ctx)) => {
                let err_msg = ctx.regex_error().map(|e| e.message().to_string());
                let count = ctx.occurrences_count();
                let pos = if let Some((start, end)) = buffer.selection_bounds() {
                    ctx.occurrence_position(&start, &end)
                } else {
                    -1
                };
                let (label_text, is_err) =
                    format_match_status(query_empty, err_msg.as_deref(), count, pos);
                (true, label_text, is_err, count > 0 && !is_err)
            }
            None => (false, String::new(), false, false),
        };

        self.match_label.set_text(&text);
        if is_error {
            self.match_label.remove_css_class("dim-label");
            self.match_label.add_css_class("error-label");
        } else {
            self.match_label.remove_css_class("error-label");
            self.match_label.add_css_class("dim-label");
        }

        let nav_enabled = has_target && !query_empty && has_matches;
        self.prev_btn.set_sensitive(nav_enabled);
        self.next_btn.set_sensitive(nav_enabled);
        self.replace_btn.set_sensitive(nav_enabled);
        self.replace_all_btn.set_sensitive(nav_enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::format_match_status;

    #[test]
    fn formats_find_match_status_cleanly() {
        assert_eq!(format_match_status(true, None, 0, -1), ("".into(), false));
        assert_eq!(
            format_match_status(false, None, 0, -1),
            ("0 matches".into(), false)
        );
        assert_eq!(
            format_match_status(false, None, 5, -1),
            ("5 matches".into(), false)
        );
        assert_eq!(
            format_match_status(false, None, 5, 2),
            ("2 of 5".into(), false)
        );
        let (msg, is_err) = format_match_status(false, Some("unclosed group"), 0, -1);
        assert!(is_err);
        assert!(msg.contains("unclosed group"));
    }
}
