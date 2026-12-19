use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaybookBlockType {
    Heading,
    Text,
    ScriptCell,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybookBlock {
    pub id: String,
    pub block_type: PlaybookBlockType,
    pub heading_level: u8,
    pub content: String,
    pub target_node_override: Option<String>,
    pub last_executed_time: Option<DateTime<Utc>>,
    pub last_executed_target: Option<String>,
    /// The words after the opening fence (```` ```bash ````); none for a new cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fence_info: Option<String>,
}

impl PlaybookBlock {
    pub fn new_heading(id: impl Into<String>, level: u8, content: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            block_type: PlaybookBlockType::Heading,
            heading_level: level.clamp(1, 6),
            content: content.into(),
            target_node_override: None,
            last_executed_time: None,
            last_executed_target: None,
            fence_info: None,
        }
    }

    pub fn new_text(id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            block_type: PlaybookBlockType::Text,
            heading_level: 1,
            content: content.into(),
            target_node_override: None,
            last_executed_time: None,
            last_executed_target: None,
            fence_info: None,
        }
    }

    pub fn new_script_cell(id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            block_type: PlaybookBlockType::ScriptCell,
            heading_level: 1,
            content: content.into(),
            target_node_override: None,
            last_executed_time: None,
            last_executed_target: None,
            fence_info: None,
        }
    }

    pub fn normalized_content(&self) -> String {
        self.content.replace("\r\n", "\n").replace('\r', "\n")
    }

    /// Returns all lines of `content` with `\r\n`/`\r` normalized to `\n` and trailing blank lines removed.
    pub fn lines(&self) -> Vec<String> {
        let normalized = self.normalized_content();
        let mut raw_lines: Vec<String> = normalized.split('\n').map(str::to_string).collect();
        while raw_lines
            .last()
            .is_some_and(|last| last.trim().is_empty())
        {
            raw_lines.pop();
        }
        raw_lines
    }

    /// Extracts lines overlapping the byte/char selection range `selection_range` `(start, end)`.
    /// If `selection_range` is `None` or collapsed (`start == end`), returns an empty `Vec`
    /// (matching Flutter `_getSelectedLines()`, where `lines_to_execute` falls back to `self.lines()`).
    pub fn selected_lines(&self, selection_range: Option<(usize, usize)>) -> Vec<String> {
        let Some((raw_start, raw_end)) = selection_range else {
            return Vec::new();
        };
        let text = self.normalized_content();
        // The offsets are of `content` as it is; a `\r\n` of it is one byte shorter here.
        let shorter = |at: usize| at - self.content.as_bytes()[..at.min(self.content.len())].windows(2).filter(|w| w == b"\r\n").count();
        let sel_start = shorter(raw_start.min(raw_end));
        let sel_end = shorter(raw_start.max(raw_end));
        if sel_start >= sel_end || sel_start >= text.len() {
            return Vec::new();
        }

        let raw_lines: Vec<&str> = text.split('\n').collect();
        let mut selected = Vec::new();
        let mut offset = 0usize;

        for (i, line_content) in raw_lines.iter().enumerate() {
            let line_start = offset;
            let is_last = i + 1 == raw_lines.len();
            let line_end = if is_last {
                text.len()
            } else {
                offset + line_content.len() + 1
            };

            let overlap_start = line_start.max(sel_start);
            let overlap_end = line_end.min(sel_end);
            if overlap_start < overlap_end {
                selected.push((*line_content).to_string());
            }

            offset = line_end;
        }

        while selected
            .last()
            .is_some_and(|last| last.trim().is_empty())
        {
            selected.pop();
        }

        selected
    }

    /// Returns selected lines if a non-empty selection exists, otherwise all lines.
    pub fn lines_to_execute(&self, selection_range: Option<(usize, usize)>) -> Vec<String> {
        let sel = self.selected_lines(selection_range);
        if sel.is_empty() {
            self.lines()
        } else {
            sel
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybookDocument {
    pub file_path: String,
    pub title: String,
    pub blocks: Vec<PlaybookBlock>,
    pub is_modified: bool,
}

impl PlaybookDocument {
    pub fn new(
        file_path: impl Into<String>,
        title: impl Into<String>,
        blocks: Vec<PlaybookBlock>,
    ) -> Self {
        Self {
            file_path: file_path.into(),
            title: title.into(),
            blocks,
            is_modified: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playbook_block_lines_and_selection_aware_extraction_match_flutter() {
        let block = PlaybookBlock::new_script_cell(
            "block_0",
            "echo line1\r\necho line2\r\necho line3\r\n\r\n",
        );
        assert_eq!(
            block.lines(),
            vec![
                "echo line1".to_string(),
                "echo line2".to_string(),
                "echo line3".to_string()
            ]
        );

        // Collapsed selection -> selected_lines is empty, lines_to_execute returns all lines
        assert!(block.selected_lines(Some((3, 3))).is_empty());
        assert_eq!(block.lines_to_execute(None).len(), 3);

        // Select across end of line 1 and middle of line 2 ("echo line1\necho line2\necho line3\n")
        // line 1: 0..11, line 2: 11..22
        let sel = block.selected_lines(Some((12, 18)));
        assert_eq!(sel, vec!["echo line2".to_string()]);

        let multi_sel = block.selected_lines(Some((5, 16)));
        assert_eq!(
            multi_sel,
            vec!["echo line1".to_string(), "echo line2".to_string()]
        );
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn a_selection_in_pasted_crlf_text_is_the_lines_that_are_selected() {
        let cell = PlaybookBlock::new_script_cell("b", "cd /tmp\r\nrm -rf build\r\nls");
        let at = cell.content.find("ls").unwrap();
        assert_eq!(cell.lines_to_execute(Some((at, at + 2))), ["ls"]);
        let at = cell.content.find("rm").unwrap();
        assert_eq!(cell.lines_to_execute(Some((at, at + 12))), ["rm -rf build"]);
    }
}
