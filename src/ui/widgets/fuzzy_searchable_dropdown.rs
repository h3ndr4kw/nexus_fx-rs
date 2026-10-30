use std::sync::Arc;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatchItem<T: Clone> {
    pub item: T,
    pub label: String,
    pub score: u32,
    pub matched_indices: Vec<u32>,
}

/// Filters and ranks `items` against `query` using `nucleo-matcher`, returning
/// matched character indices for UI highlighting.
pub fn fuzzy_filter_items<T, F>(items: &[T], query: &str, label_fn: F) -> Vec<FuzzyMatchItem<T>>
where
    T: Clone,
    F: Fn(&T) -> String,
{
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return items
            .iter()
            .map(|item| FuzzyMatchItem {
                item: item.clone(),
                label: label_fn(item),
                score: 0,
                matched_indices: Vec::new(),
            })
            .collect();
    }

    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
    let mut results = Vec::new();
    let mut char_buf = Vec::new();

    for item in items {
        let label = label_fn(item);
        let mut indices = Vec::new();
        let haystack = Utf32Str::new(&label, &mut char_buf);
        if let Some(score) = pattern.indices(haystack, &mut matcher, &mut indices) {
            indices.sort_unstable();
            indices.dedup();
            results.push(FuzzyMatchItem {
                item: item.clone(),
                label,
                score,
                matched_indices: indices,
            });
        }
    }

    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
    });
    results
}

/// Splits a label into `(segment_text, is_highlighted)` spans based on character indices.
pub fn split_highlighted_segments(label: &str, matched_indices: &[u32]) -> Vec<(String, bool)> {
    if matched_indices.is_empty() {
        return vec![(label.to_string(), false)];
    }

    let mut segments: Vec<(String, bool)> = Vec::new();
    for (idx, ch) in label.chars().enumerate() {
        let is_match = matched_indices.binary_search(&(idx as u32)).is_ok();
        if let Some((last_text, last_flag)) = segments.last_mut()
            && *last_flag == is_match
        {
            last_text.push(ch);
        } else {
            segments.push((ch.to_string(), is_match));
        }
    }
    segments
}

/// State model for `FuzzySearchableDropdown<T>` usable in both unit tests and GPUI rendering.
#[derive(Clone)]
pub struct FuzzyDropdownState<T: Clone + PartialEq + 'static> {
    pub id: String,
    pub items: Vec<T>,
    pub selected_item: Option<T>,
    pub label_fn: Arc<dyn Fn(&T) -> String>,
    pub placeholder: String,
    pub is_open: bool,
    pub search_query: String,
    pub highlighted_index: usize,
}

impl<T: Clone + PartialEq + std::fmt::Debug + 'static> std::fmt::Debug for FuzzyDropdownState<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FuzzyDropdownState")
            .field("id", &self.id)
            .field("items", &self.items)
            .field("selected_item", &self.selected_item)
            .field("placeholder", &self.placeholder)
            .field("is_open", &self.is_open)
            .field("search_query", &self.search_query)
            .field("highlighted_index", &self.highlighted_index)
            .finish()
    }
}

impl<T: Clone + PartialEq + 'static> FuzzyDropdownState<T> {
    pub fn new(
        id: impl Into<String>,
        items: Vec<T>,
        selected_item: Option<T>,
        label_fn: impl Fn(&T) -> String + 'static,
        placeholder: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            items,
            selected_item,
            label_fn: Arc::new(label_fn),
            placeholder: placeholder.into(),
            is_open: false,
            search_query: String::new(),
            highlighted_index: 0,
        }
    }

    pub fn selected_label(&self) -> String {
        self.selected_item
            .as_ref()
            .map(|item| (self.label_fn)(item))
            .unwrap_or_else(|| self.placeholder.clone())
    }

    pub fn filtered_matches(&self) -> Vec<FuzzyMatchItem<T>> {
        fuzzy_filter_items(&self.items, &self.search_query, |t| (self.label_fn)(t))
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.search_query = query.into();
        self.highlighted_index = 0;
    }

    pub fn move_highlight_down(&mut self) {
        let len = self.filtered_matches().len();
        if len > 0 {
            self.highlighted_index = (self.highlighted_index + 1) % len;
        }
    }

    pub fn move_highlight_up(&mut self) {
        let len = self.filtered_matches().len();
        if len > 0 {
            self.highlighted_index = if self.highlighted_index == 0 {
                len - 1
            } else {
                self.highlighted_index - 1
            };
        }
    }

    pub fn select_highlighted(&mut self) -> Option<T> {
        let matches = self.filtered_matches();
        if let Some(m) = matches.get(self.highlighted_index) {
            let chosen = m.item.clone();
            self.selected_item = Some(chosen.clone());
            self.is_open = false;
            self.search_query.clear();
            Some(chosen)
        } else {
            None
        }
    }
}

#[cfg(feature = "gui")]
pub mod gpui_widget {
    use super::*;
    use crate::theme::app_theme::AppPalette;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, FontWeight, SharedString};

    pub fn render_fuzzy_dropdown_display<T: Clone + PartialEq + 'static>(
        state: &FuzzyDropdownState<T>,
        palette: AppPalette,
    ) -> gpui::Div {
        let current_label = state.selected_label();
        let matches = state.filtered_matches();

        let mut root = div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.surface_secondary))
                    .border_1()
                    .border_color(rgb(if state.is_open {
                        palette.primary_color
                    } else {
                        palette.input_border_color
                    }))
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_primary))
                    .child(SharedString::from(current_label))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(palette.text_color))
                            .child(if state.is_open { "▲" } else { "▼" }),
                    ),
            );

        if state.is_open {
            let mut list_container = div()
                .mt(px(4.0))
                .p(px(6.0))
                .rounded(px(4.0))
                .bg(rgb(palette.surface_color))
                .border_1()
                .border_color(rgb(palette.primary_color))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .bg(rgb(palette.background))
                        .border_1()
                        .border_color(rgb(palette.input_border_color))
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_primary))
                        .child(if state.search_query.is_empty() {
                            SharedString::from("Type to fuzzy search...")
                        } else {
                            SharedString::from(format!("🔍 {}", state.search_query))
                        }),
                );

            for (idx, m) in matches.iter().enumerate() {
                let is_highlighted = idx == state.highlighted_index;
                let segments = split_highlighted_segments(&m.label, &m.matched_indices);
                let mut row = div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(3.0))
                    .bg(rgb(if is_highlighted {
                        palette.surface_secondary
                    } else {
                        palette.surface_color
                    }))
                    .flex()
                    .items_center()
                    .text_size(px(12.0));

                for (seg_text, is_match) in segments {
                    row = row.child(
                        div()
                            .text_color(rgb(if is_match {
                                palette.primary_color
                            } else {
                                palette.text_primary
                            }))
                            .font_weight(if is_match {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(SharedString::from(seg_text)),
                    );
                }

                list_container = list_container.child(row);
            }

            root = root.child(list_container);
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_filter_ranks_matches_and_captures_highlight_indices() {
        let items = vec![
            "Local Filesystem",
            "TSEL_PS / OAM_NODE_01",
            "TSEL_PS / FE_JAKARTA",
        ];
        let results = fuzzy_filter_items(&items, "oam01", |s| s.to_string());
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].label, "TSEL_PS / OAM_NODE_01");
        assert!(!results[0].matched_indices.is_empty());
    }

    #[test]
    fn fuzzy_filter_empty_query_returns_all_items_unmodified() {
        let items = vec!["Alpha", "Beta", "Gamma"];
        let results = fuzzy_filter_items(&items, "", |s| s.to_string());
        assert_eq!(results.len(), 3);
        assert!(results.iter().all(|r| r.matched_indices.is_empty()));
    }
}
