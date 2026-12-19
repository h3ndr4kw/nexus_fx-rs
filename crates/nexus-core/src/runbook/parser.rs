use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use thiserror::Error;

use crate::runbook::models::{PlaybookBlock, PlaybookBlockType, PlaybookDocument};

#[derive(Debug, Error)]
pub enum PlaybookParseError {
    #[error("Invalid docx archive: {0}")]
    InvalidDocxArchive(String),
    #[error("word/document.xml missing from docx archive")]
    MissingDocumentXml,
    #[error("word/document.xml is empty")]
    EmptyDocumentXml,
    #[error("XML parse error: {0}")]
    XmlParse(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub struct PlaybookParser;

impl PlaybookParser {
    pub fn extract_filename(file_path: &str) -> String {
        if file_path.trim().is_empty() {
            return "Untitled".to_string();
        }
        let normalized = file_path.replace('\\', "/");
        normalized
            .split('/')
            .rfind(|s| !s.is_empty())
            .unwrap_or("Untitled")
            .to_string()
    }

    /// Parses Markdown / `.nxnb` content into a structured [`PlaybookDocument`].
    pub fn parse_markdown(file_path: &str, content: &str) -> PlaybookDocument {
        let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
        let lines: Vec<&str> = normalized.split('\n').collect();

        let mut blocks: Vec<PlaybookBlock> = Vec::new();
        let mut block_counter = 0usize;
        let mut in_code_block = false;
        let mut fence_info = String::new();
        let mut current_code_lines: Vec<String> = Vec::new();
        let mut current_text_lines: Vec<String> = Vec::new();

        let flush_text = |current_text_lines: &mut Vec<String>,
                          blocks: &mut Vec<PlaybookBlock>,
                          block_counter: &mut usize| {
            while current_text_lines
                .first()
                .is_some_and(|l| l.trim().is_empty())
            {
                current_text_lines.remove(0);
            }
            while current_text_lines
                .last()
                .is_some_and(|l| l.trim().is_empty())
            {
                current_text_lines.pop();
            }
            if !current_text_lines.is_empty() {
                blocks.push(PlaybookBlock::new_text(
                    format!("block_{}", *block_counter),
                    current_text_lines.join("\n"),
                ));
                *block_counter += 1;
            }
            current_text_lines.clear();
        };

        for line in lines {
            if in_code_block {
                if line.trim().starts_with("```") {
                    in_code_block = false;
                    while current_code_lines
                        .last()
                        .is_some_and(|l| l.trim().is_empty())
                    {
                        current_code_lines.pop();
                    }
                    let mut cell = PlaybookBlock::new_script_cell(format!("block_{}", block_counter), current_code_lines.join("\n"));
                    cell.fence_info = Some(fence_info.clone());
                    blocks.push(cell);
                    block_counter += 1;
                    current_code_lines.clear();
                } else {
                    current_code_lines.push(line.to_string());
                }
            } else if line.trim().starts_with("```") {
                flush_text(&mut current_text_lines, &mut blocks, &mut block_counter);
                in_code_block = true;
                fence_info = line.trim()[3..].trim().to_string();
                current_code_lines.clear();
            } else if let Some((level, heading_text)) = parse_markdown_heading(line.trim()) {
                flush_text(&mut current_text_lines, &mut blocks, &mut block_counter);
                blocks.push(PlaybookBlock::new_heading(
                    format!("block_{}", block_counter),
                    level,
                    heading_text,
                ));
                block_counter += 1;
            } else if line.trim().is_empty() {
                flush_text(&mut current_text_lines, &mut blocks, &mut block_counter);
            } else {
                current_text_lines.push(line.to_string());
            }
        }

        if in_code_block {
            while current_code_lines
                .last()
                .is_some_and(|l| l.trim().is_empty())
            {
                current_code_lines.pop();
            }
            let mut cell = PlaybookBlock::new_script_cell(format!("block_{}", block_counter), current_code_lines.join("\n"));
            cell.fence_info = Some(fence_info.clone());
            blocks.push(cell);
        } else {
            flush_text(&mut current_text_lines, &mut blocks, &mut block_counter);
        }

        let title = resolve_document_title(&blocks, file_path);
        PlaybookDocument::new(file_path, title, blocks)
    }

    /// Parses plain script files (`.sh`, `.bash`, `.conf`, `.txt`) as a single script cell.
    pub fn parse_script(file_path: &str, content: &str) -> PlaybookDocument {
        let normalized = content
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim_end()
            .to_string();
        let filename = Self::extract_filename(file_path);
        let block = PlaybookBlock::new_script_cell("block_0", normalized);
        PlaybookDocument::new(file_path, filename, vec![block])
    }

    /// Serializes a [`PlaybookDocument`] back to Markdown / `.nxnb` string.
    pub fn serialize_to_markdown(doc: &PlaybookDocument) -> String {
        let mut out = String::new();
        for (i, block) in doc.blocks.iter().enumerate() {
            if i > 0 {
                out.push_str("\n\n");
            }
            match block.block_type {
                PlaybookBlockType::Heading => {
                    let level = block.heading_level.clamp(1, 6) as usize;
                    let hashes = "#".repeat(level);
                    out.push_str(&format!("{} {}", hashes, block.content));
                }
                PlaybookBlockType::Text => {
                    out.push_str(&block.content);
                }
                PlaybookBlockType::ScriptCell => {
                    let info = block.fence_info.as_deref().unwrap_or("sh");
                    out.push_str(&format!("```{info}\n{}\n```", block.content.trim_end()));
                }
            }
        }
        out
    }

    /// Parses `.docx` archive bytes into a structured [`PlaybookDocument`].
    pub fn parse_docx(file_path: &str, bytes: &[u8]) -> Result<PlaybookDocument, PlaybookParseError> {
        let entries = read_zip_entries(bytes)?;
        let doc_entry = entries
            .iter()
            .find(|(name, _)| {
                let norm = name.replace('\\', "/");
                norm.trim_start_matches('/') == "word/document.xml"
            })
            .ok_or(PlaybookParseError::MissingDocumentXml)?;

        if doc_entry.1.is_empty() {
            return Err(PlaybookParseError::EmptyDocumentXml);
        }

        let xml_str = String::from_utf8_lossy(&doc_entry.1);
        let xml_doc = roxmltree::Document::parse(&xml_str)
            .map_err(|e| PlaybookParseError::XmlParse(e.to_string()))?;

        let mut blocks: Vec<PlaybookBlock> = Vec::new();
        let mut block_counter = 0usize;
        let mut current_code_lines: Vec<String> = Vec::new();

        let flush_code = |current_code_lines: &mut Vec<String>,
                          blocks: &mut Vec<PlaybookBlock>,
                          block_counter: &mut usize| {
            while current_code_lines
                .last()
                .is_some_and(|l| l.trim().is_empty())
            {
                current_code_lines.pop();
            }
            if !current_code_lines.is_empty() {
                blocks.push(PlaybookBlock::new_script_cell(
                    format!("block_{}", *block_counter),
                    current_code_lines.join("\n"),
                ));
                *block_counter += 1;
            }
            current_code_lines.clear();
        };

        for node in xml_doc.descendants() {
            if node.is_element() && node.tag_name().name() == "p" {
                let (is_heading, heading_level) = check_docx_heading(node);
                let text = extract_docx_paragraph_text(node);

                if is_heading {
                    flush_code(&mut current_code_lines, &mut blocks, &mut block_counter);
                    if !text.trim().is_empty() {
                        blocks.push(PlaybookBlock::new_heading(
                            format!("block_{}", block_counter),
                            heading_level,
                            text.trim(),
                        ));
                        block_counter += 1;
                    }
                } else if is_docx_code_paragraph(node) {
                    current_code_lines.push(text);
                } else {
                    flush_code(&mut current_code_lines, &mut blocks, &mut block_counter);
                    if !text.trim().is_empty() {
                        blocks.push(PlaybookBlock::new_text(
                            format!("block_{}", block_counter),
                            text.trim(),
                        ));
                        block_counter += 1;
                    }
                }
            }
        }

        flush_code(&mut current_code_lines, &mut blocks, &mut block_counter);
        let title = resolve_document_title(&blocks, file_path);
        Ok(PlaybookDocument::new(file_path, title, blocks))
    }

    /// Serializes a [`PlaybookDocument`] into `.docx` archive bytes, preserving any non-document
    /// entries from `existing_bytes` when provided.
    pub fn serialize_to_docx(
        doc: &PlaybookDocument,
        existing_bytes: Option<&[u8]>,
    ) -> Result<Vec<u8>, PlaybookParseError> {
        let mut xml = String::new();
        xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        xml.push_str(
            "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\n",
        );
        xml.push_str("  <w:body>\n");

        for block in &doc.blocks {
            match block.block_type {
                PlaybookBlockType::Heading => {
                    let level = block.heading_level.clamp(1, 6);
                    let escaped = escape_xml(&block.content);
                    xml.push_str("    <w:p>\n");
                    xml.push_str(&format!(
                        "      <w:pPr><w:pStyle w:val=\"Heading{}\"/></w:pPr>\n",
                        level
                    ));
                    xml.push_str(&format!(
                        "      <w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>\n",
                        escaped
                    ));
                    xml.push_str("    </w:p>\n");
                }
                PlaybookBlockType::Text => {
                    for line in block.content.replace("\r\n", "\n").split('\n') {
                        let escaped = escape_xml(line);
                        xml.push_str("    <w:p>\n");
                        xml.push_str(&format!(
                            "      <w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>\n",
                            escaped
                        ));
                        xml.push_str("    </w:p>\n");
                    }
                }
                PlaybookBlockType::ScriptCell => {
                    for line in block.content.replace("\r\n", "\n").split('\n') {
                        let escaped = escape_xml(line);
                        xml.push_str("    <w:p>\n");
                        xml.push_str("      <w:r>\n");
                        xml.push_str(
                            "        <w:rPr><w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\"/></w:rPr>\n",
                        );
                        xml.push_str(&format!(
                            "        <w:t xml:space=\"preserve\">{}</w:t>\n",
                            escaped
                        ));
                        xml.push_str("      </w:r>\n");
                        xml.push_str("    </w:p>\n");
                    }
                }
            }
        }

        xml.push_str("  </w:body>\n");
        xml.push_str("</w:document>\n");

        let xml_bytes = xml.into_bytes();
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();

        if let Some(existing) = existing_bytes
            && !existing.is_empty()
            && let Ok(old_entries) = read_zip_entries(existing)
        {
            let mut replaced = false;
            for (name, data) in old_entries {
                let norm = name.replace('\\', "/");
                if norm.trim_start_matches('/') == "word/document.xml" {
                    entries.push(("word/document.xml".to_string(), xml_bytes.clone()));
                    replaced = true;
                } else {
                    entries.push((name, data));
                }
            }
            if !replaced {
                entries.push(("word/document.xml".to_string(), xml_bytes));
            }
            return Ok(write_zip_entries(&entries));
        }

        entries.push(("word/document.xml".to_string(), xml_bytes));
        Ok(write_zip_entries(&entries))
    }

    pub fn load_from_path(path: &Path) -> Result<PlaybookDocument, PlaybookParseError> {
        let path_str = path.to_string_lossy().to_string();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        match ext.as_str() {
            "docx" => {
                let bytes = fs::read(path)?;
                Self::parse_docx(&path_str, &bytes)
            }
            "sh" | "bash" | "conf" | "txt" => {
                let content = fs::read_to_string(path)?;
                Ok(Self::parse_script(&path_str, &content))
            }
            _ => {
                let content = fs::read_to_string(path)?;
                Ok(Self::parse_markdown(&path_str, &content))
            }
        }
    }

    pub fn save_to_path(doc: &PlaybookDocument, path: &Path) -> Result<(), PlaybookParseError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        match ext.as_str() {
            "docx" => {
                let existing = fs::read(path).ok();
                let bytes = Self::serialize_to_docx(doc, existing.as_deref())?;
                fs::write(path, bytes)?;
            }
            "sh" | "bash" | "conf" | "txt" => {
                let combined: Vec<String> = doc.blocks.iter().map(|b| b.content.clone()).collect();
                fs::write(path, combined.join("\n"))?;
            }
            _ => {
                let md = Self::serialize_to_markdown(doc);
                fs::write(path, md)?;
            }
        }
        Ok(())
    }
}

fn parse_markdown_heading(trimmed_line: &str) -> Option<(u8, String)> {
    let hashes = trimmed_line.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) {
        let rest = &trimmed_line[hashes..];
        if rest.starts_with(char::is_whitespace) {
            return Some((hashes as u8, rest.trim().to_string()));
        }
    }
    None
}

fn resolve_document_title(blocks: &[PlaybookBlock], file_path: &str) -> String {
    for b in blocks {
        if b.block_type == PlaybookBlockType::Heading
            && b.heading_level == 1
            && !b.content.trim().is_empty()
        {
            return b.content.trim().to_string();
        }
    }
    for b in blocks {
        if b.block_type == PlaybookBlockType::Heading && !b.content.trim().is_empty() {
            return b.content.trim().to_string();
        }
    }
    PlaybookParser::extract_filename(file_path)
}

fn extract_docx_paragraph_text(p: roxmltree::Node<'_, '_>) -> String {
    let mut out = String::new();
    for node in p.descendants() {
        if node.is_element() {
            match node.tag_name().name() {
                "t" => {
                    if let Some(txt) = node.text() {
                        out.push_str(txt);
                    }
                }
                "tab" => out.push('\t'),
                "br" => out.push('\n'),
                _ => {}
            }
        }
    }
    out
}

fn check_docx_heading(p: roxmltree::Node<'_, '_>) -> (bool, u8) {
    for node in p.descendants() {
        if node.is_element() && node.tag_name().name() == "pStyle" {
            for attr in node.attributes() {
                let val = attr.value();
                let lower = val.to_ascii_lowercase();
                if lower.contains("heading") || lower.contains("title") {
                    let mut level = 1u8;
                    if let Some(digits) = lower
                        .strip_prefix("heading")
                        .map(str::trim)
                        .and_then(|s| s.parse::<u8>().ok())
                    {
                        level = digits;
                    } else if lower.contains("subtitle") {
                        level = 2;
                    }
                    return (true, level.clamp(1, 6));
                }
            }
        }
    }
    (false, 1)
}

fn is_docx_code_paragraph(p: roxmltree::Node<'_, '_>) -> bool {
    const CODE_FONTS: &[&str] = &[
        "consolas",
        "courier",
        "source code",
        "lucida console",
        "monaco",
        "menlo",
        "monospace",
        "dejavu sans mono",
        "fira code",
        "cascadia",
        "jetbrains mono",
        "inconsolata",
        "ubuntu mono",
        "sf mono",
        "roboto mono",
    ];
    const CODE_STYLES: &[&str] = &[
        "code", "script", "command", "terminal", "console", "verbatim",
    ];

    for node in p.descendants() {
        if !node.is_element() {
            continue;
        }
        let name = node.tag_name().name();
        if name == "rFonts" {
            for attr in node.attributes() {
                let lower = attr.value().to_ascii_lowercase();
                if CODE_FONTS.iter().any(|f| lower.contains(f)) {
                    return true;
                }
            }
        } else if name == "pStyle" || name == "rStyle" {
            for attr in node.attributes() {
                let lower = attr.value().to_ascii_lowercase();
                if CODE_STYLES.iter().any(|s| lower.contains(s)) {
                    return true;
                }
            }
        }
    }
    false
}

fn escape_xml(input: &str) -> String {
    // A control character XML does not allow (an ANSI escape pasted from a terminal) would
    // make the file one that cannot be opened.
    let allowed: String = input.chars().filter(|&c| c >= ' ' || matches!(c, '\t' | '\n' | '\r')).collect();
    allowed
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Minimal, standard-compliant ZIP reader supporting Stored (0) and Deflate (8) entries.
fn read_zip_entries(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, PlaybookParseError> {
    if bytes.len() < 22 {
        return Err(PlaybookParseError::InvalidDocxArchive(
            "Archive too short".into(),
        ));
    }

    // Locate End of Central Directory (0x06054b50)
    let min_eocd_pos = bytes.len().saturating_sub(65557);
    let mut eocd_pos = None;
    for pos in (min_eocd_pos..=bytes.len() - 22).rev() {
        if bytes[pos..pos + 4] == [0x50, 0x4b, 0x05, 0x06] {
            eocd_pos = Some(pos);
            break;
        }
    }
    let eocd = eocd_pos.ok_or_else(|| {
        PlaybookParseError::InvalidDocxArchive("Missing End of Central Directory signature".into())
    })?;

    let total_entries = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([
        bytes[eocd + 16],
        bytes[eocd + 17],
        bytes[eocd + 18],
        bytes[eocd + 19],
    ]) as usize;

    let mut pos = cd_offset;
    let mut entries = Vec::with_capacity(total_entries);

    for _ in 0..total_entries {
        if pos + 46 > bytes.len() || bytes[pos..pos + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err(PlaybookParseError::InvalidDocxArchive(
                "Corrupt Central Directory entry".into(),
            ));
        }
        let method = u16::from_le_bytes([bytes[pos + 10], bytes[pos + 11]]);
        let comp_size = u32::from_le_bytes([
            bytes[pos + 20],
            bytes[pos + 21],
            bytes[pos + 22],
            bytes[pos + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
        let local_header_offset = u32::from_le_bytes([
            bytes[pos + 42],
            bytes[pos + 43],
            bytes[pos + 44],
            bytes[pos + 45],
        ]) as usize;

        if pos + 46 + name_len > bytes.len() {
            return Err(PlaybookParseError::InvalidDocxArchive(
                "Truncated filename in Central Directory".into(),
            ));
        }
        let name = String::from_utf8_lossy(&bytes[pos + 46..pos + 46 + name_len]).to_string();
        pos += 46 + name_len + extra_len + comment_len;

        if local_header_offset + 30 > bytes.len()
            || bytes[local_header_offset..local_header_offset + 4] != [0x50, 0x4b, 0x03, 0x04]
        {
            return Err(PlaybookParseError::InvalidDocxArchive(
                "Invalid Local File Header".into(),
            ));
        }
        let l_name_len = u16::from_le_bytes([
            bytes[local_header_offset + 26],
            bytes[local_header_offset + 27],
        ]) as usize;
        let l_extra_len = u16::from_le_bytes([
            bytes[local_header_offset + 28],
            bytes[local_header_offset + 29],
        ]) as usize;
        let data_start = local_header_offset + 30 + l_name_len + l_extra_len;
        let data_end = data_start + comp_size;
        if data_end > bytes.len() {
            return Err(PlaybookParseError::InvalidDocxArchive(
                "Truncated entry payload".into(),
            ));
        }

        let slice = &bytes[data_start..data_end];
        let decompressed = match method {
            0 => slice.to_vec(),
            8 => {
                let mut decoder = DeflateDecoder::new(slice);
                let mut out = Vec::new();
                decoder.read_to_end(&mut out).map_err(|e| {
                    PlaybookParseError::InvalidDocxArchive(format!("Deflate error: {}", e))
                })?;
                out
            }
            other => {
                return Err(PlaybookParseError::InvalidDocxArchive(format!(
                    "Unsupported compression method: {}",
                    other
                )));
            }
        };

        entries.push((name, decompressed));
    }

    Ok(entries)
}

/// Writes entries into a valid ZIP archive using Deflate (method 8).
fn write_zip_entries(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for (name, raw_data) in entries {
        let local_offset = out.len() as u32;
        let crc = crc32fast::hash(raw_data);
        let uncomp_size = raw_data.len() as u32;

        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(raw_data)
            .expect("in-memory deflate succeeds");
        let comp_data = encoder.finish().expect("in-memory deflate finish");
        let comp_size = comp_data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        // Local File Header (0x04034b50)
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&8u16.to_le_bytes()); // method = 8 (Deflate)
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&comp_data);

        // Central Directory File Header (0x02014b50)
        central_dir.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&8u16.to_le_bytes()); // method = 8
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&comp_size.to_le_bytes());
        central_dir.extend_from_slice(&uncomp_size.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central_dir);

    // End of Central Directory (0x06054b50)
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_playbook_parser_and_serializer_round_trip_blocks_and_title() {
        let md = "# Core Health Check\n\nVerify system uptime and memory before maintenance.\n\n```sh\nuptime\nfree -m\n```\n\n## Post-Check\n\nDone.";
        let doc = PlaybookParser::parse_markdown("general/health_check.nxnb", md);
        assert_eq!(doc.title, "Core Health Check");
        assert_eq!(doc.blocks.len(), 5);
        assert_eq!(doc.blocks[0].block_type, PlaybookBlockType::Heading);
        assert_eq!(doc.blocks[0].heading_level, 1);
        assert_eq!(doc.blocks[1].block_type, PlaybookBlockType::Text);
        assert_eq!(doc.blocks[2].block_type, PlaybookBlockType::ScriptCell);
        assert_eq!(doc.blocks[2].lines(), vec!["uptime", "free -m"]);
        assert_eq!(doc.blocks[3].block_type, PlaybookBlockType::Heading);
        assert_eq!(doc.blocks[3].heading_level, 2);

        let serialized = PlaybookParser::serialize_to_markdown(&doc);
        assert_eq!(serialized, md);
    }

    #[test]
    fn docx_parser_and_serializer_round_trip_and_preserve_extra_zip_entries() {
        let initial_entries = vec![
            (
                "[Content_Types].xml".to_string(),
                b"<Types/>".to_vec(),
            ),
            (
                "word/document.xml".to_string(),
                b"<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body></w:body></w:document>".to_vec(),
            ),
        ];
        let base_zip = write_zip_entries(&initial_entries);

        let doc = PlaybookDocument::new(
            "runbooks/upgrade.docx",
            "Upgrade Procedure",
            vec![
                PlaybookBlock::new_heading("block_0", 1, "Upgrade Procedure"),
                PlaybookBlock::new_text("block_1", "Run the pre-check commands:"),
                PlaybookBlock::new_script_cell("block_2", "systemctl status nginx\njournalctl -n 20"),
            ],
        );

        let docx_bytes = PlaybookParser::serialize_to_docx(&doc, Some(&base_zip)).unwrap();
        let parsed = PlaybookParser::parse_docx("runbooks/upgrade.docx", &docx_bytes).unwrap();
        assert_eq!(parsed.title, "Upgrade Procedure");
        assert_eq!(parsed.blocks.len(), 3);
        assert_eq!(parsed.blocks[0].block_type, PlaybookBlockType::Heading);
        assert_eq!(parsed.blocks[1].block_type, PlaybookBlockType::Text);
        assert_eq!(parsed.blocks[2].block_type, PlaybookBlockType::ScriptCell);
        assert_eq!(
            parsed.blocks[2].lines(),
            vec!["systemctl status nginx", "journalctl -n 20"]
        );

        // Verify [Content_Types].xml was preserved in the archive
        let entries = read_zip_entries(&docx_bytes).unwrap();
        assert!(entries.iter().any(|(name, _)| name == "[Content_Types].xml"));
    }

    #[test]
    fn docx_parser_rejects_corrupt_archive_or_missing_document_xml() {
        assert!(PlaybookParser::parse_docx("bad.docx", b"not a zip").is_err());
        let zip_without_doc = write_zip_entries(&[("other.txt".to_string(), b"hello".to_vec())]);
        assert!(matches!(
            PlaybookParser::parse_docx("missing.docx", &zip_without_doc),
            Err(PlaybookParseError::MissingDocumentXml)
        ));
    }
}
