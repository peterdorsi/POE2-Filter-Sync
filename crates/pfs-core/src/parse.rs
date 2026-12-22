//! Lossless parser for PoE item filters, with just enough structure to edit
//! the `BaseType` lists of NeverSink's tagged tier blocks.
//!
//! A NeverSink block header looks like:
//! `Show # %H8 $type->currency $tier->a !currency_a`
//! Disabled blocks are commented out line by line (`#Show ...`, `#\tClass ...`).

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#?(Show|Hide|Minimal)(\s|$)").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$type->(\S+)\s+\$tier->(\S+)").unwrap());
static BODY_ACTIVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ \t]+\S").unwrap());
static BODY_COMMENTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#[ \t]+[A-Za-z]").unwrap());
static BASETYPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(#?[ \t]+)BaseType(\s*(?:==|=)?)\s+(.*)$").unwrap());
static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]*)""#).unwrap());

/// Marker for lines this tool adds, so they can be stripped from a base before re-rendering.
pub const PFS_MARK: &str = "# pfs";
/// Header marker of stack rules this tool adds (`Show # pfs-stack ...`).
pub const PFS_STACK: &str = "# pfs-stack";
/// Header marker of the SSF filter's own rules (`Show # pfs-ssf ...`).
pub const PFS_SSF: &str = "# pfs-ssf";
/// Marks the line before PFS's `Import` of the player's own rules; both go together.
pub const PFS_IMPORT: &str = "# pfs-import";

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Tag {
    pub ty: String,
    pub tier: String,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub lines: Vec<String>,
    pub tag: Option<Tag>,
}

#[derive(Debug, Clone)]
pub enum Segment {
    Line(String),
    Block(Block),
}

#[derive(Debug, Clone)]
pub struct FilterDoc {
    pub segments: Vec<Segment>,
    pub crlf: bool,
    pub trailing_newline: bool,
    pub bom: bool,
}

impl Block {
    pub fn is_commented(&self) -> bool {
        self.lines[0].starts_with('#')
    }

    /// "Show", "Hide" or "Minimal".
    pub fn kind(&self) -> &str {
        HEADER
            .captures(&self.lines[0])
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
            .unwrap_or("")
    }

    /// A stack rule added by this tool.
    pub fn is_pfs_stack(&self) -> bool {
        self.lines[0].contains(PFS_STACK)
    }

    /// Any whole rule added by this tool.
    pub fn is_pfs_rule(&self) -> bool {
        self.is_pfs_stack() || self.lines[0].contains(PFS_SSF)
    }

    fn basetype_index(&self) -> Option<usize> {
        self.lines.iter().position(|l| BASETYPE.is_match(l))
    }

    /// Names on the block's `BaseType` line, or `None` when it has no such line.
    pub fn base_types(&self) -> Option<Vec<String>> {
        let i = self.basetype_index()?;
        let caps = BASETYPE.captures(&self.lines[i])?;
        Some(QUOTED.captures_iter(&caps[3]).map(|c| c[1].to_string()).collect())
    }

    /// Replace the block's BaseType names. An empty list removes the line and
    /// comments the block out (an active block without BaseType would match
    /// every item of its class). Adding names to an empty commented block
    /// re-enables it, keeping its Show/Hide keyword.
    pub fn set_base_types(&mut self, names: &[String]) {
        let was_empty = self.base_types().map(|v| v.is_empty()).unwrap_or(true);
        let idx = self.basetype_index();
        if names.is_empty() {
            if let Some(i) = idx {
                self.lines.remove(i);
            }
            self.set_commented(true);
            return;
        }
        let quoted = names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" ");
        match idx {
            Some(i) => {
                let caps = BASETYPE.captures(&self.lines[i]).unwrap();
                let prefix = caps[1].to_string();
                let op = if caps[2].trim().is_empty() { " ==".to_string() } else { caps[2].to_string() };
                self.lines[i] = format!("{prefix}BaseType{op} {quoted}");
            }
            None => {
                // Copy indentation from the first body line, or use a tab.
                let prefix = self
                    .lines
                    .get(1)
                    .map(|l| {
                        let hash = if l.starts_with('#') { "#" } else { "" };
                        let rest = l.trim_start_matches('#');
                        let ws: String = rest.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                        format!("{hash}{}", if ws.is_empty() { "\t".to_string() } else { ws })
                    })
                    .unwrap_or_else(|| if self.is_commented() { "#\t".into() } else { "\t".into() });
                let pos = 1.min(self.lines.len());
                self.lines.insert(pos, format!("{prefix}BaseType == {quoted}"));
            }
        }
        if was_empty && self.is_commented() {
            self.set_commented(false);
        }
    }

    pub fn set_commented(&mut self, commented: bool) {
        for l in self.lines.iter_mut() {
            if commented && !l.starts_with('#') {
                l.insert(0, '#');
            } else if !commented && l.starts_with('#') {
                l.remove(0);
            }
        }
    }
}

impl FilterDoc {
    pub fn parse(text: &str) -> FilterDoc {
        let bom = text.starts_with('\u{feff}');
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let crlf = text.contains("\r\n");
        let trailing_newline = text.ends_with('\n');
        let body = if trailing_newline { &text[..text.len() - 1] } else { text };
        let lines: Vec<&str> = if body.is_empty() && !trailing_newline {
            Vec::new()
        } else {
            body.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect()
        };

        let mut segments = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            let l = lines[i];
            if HEADER.is_match(l) {
                let commented = l.starts_with('#');
                let mut bl = vec![l.to_string()];
                i += 1;
                while i < lines.len() {
                    let n = lines[i];
                    let ok = if commented { BODY_COMMENTED.is_match(n) } else { BODY_ACTIVE.is_match(n) };
                    if !ok || HEADER.is_match(n) {
                        break;
                    }
                    bl.push(n.to_string());
                    i += 1;
                }
                let tag = TAG.captures(l).map(|c| Tag { ty: c[1].to_string(), tier: c[2].to_string() });
                segments.push(Segment::Block(Block { lines: bl, tag }));
            } else {
                segments.push(Segment::Line(l.to_string()));
                i += 1;
            }
        }
        FilterDoc { segments, crlf, trailing_newline, bom }
    }

    pub fn render(&self) -> String {
        let nl = if self.crlf { "\r\n" } else { "\n" };
        let mut out = String::new();
        if self.bom {
            out.push('\u{feff}');
        }
        let mut first = true;
        for seg in &self.segments {
            let lines: &[String] = match seg {
                Segment::Line(l) => std::slice::from_ref(l),
                Segment::Block(b) => &b.lines,
            };
            for l in lines {
                if !first {
                    out.push_str(nl);
                }
                out.push_str(l);
                first = false;
            }
        }
        if self.trailing_newline {
            out.push_str(nl);
        }
        out
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.segments.iter().filter_map(|s| match s {
            Segment::Block(b) => Some(b),
            _ => None,
        })
    }

    pub fn blocks_mut(&mut self) -> impl Iterator<Item = &mut Block> {
        self.segments.iter_mut().filter_map(|s| match s {
            Segment::Block(b) => Some(b),
            _ => None,
        })
    }

    /// Value of a header comment such as `# VERSION:  0.10.0b...`.
    pub fn header_value(&self, key: &str) -> Option<String> {
        let prefix = format!("# {key}:");
        for seg in self.segments.iter().take(80) {
            if let Segment::Line(l) = seg {
                if let Some(rest) = l.strip_prefix(&prefix) {
                    return Some(rest.trim().to_string());
                }
            }
        }
        None
    }

    /// Remove lines previously added by this tool.
    pub fn strip_pfs_lines(&mut self) {
        // Stack and SSF rules are followed by one blank line, which goes with them;
        // the import marker is followed by its Import line.
        let mut after_stack = false;
        let mut after_import = false;
        self.segments.retain(|s| {
            let keep = match s {
                Segment::Line(l) if after_stack && l.is_empty() => false,
                Segment::Line(l) if after_import && l.starts_with("Import ") => false,
                Segment::Line(l) => !l.starts_with(PFS_MARK),
                Segment::Block(b) => !b.is_pfs_rule(),
            };
            after_stack = matches!(s, Segment::Block(b) if b.is_pfs_rule());
            after_import = matches!(s, Segment::Line(l) if l.starts_with(PFS_IMPORT));
            keep
        });
    }

    pub fn tagged_block_count(&self) -> usize {
        self.blocks().filter(|b| b.tag.is_some()).count()
    }

    /// Every BaseType name used anywhere in the filter (active or commented).
    pub fn all_base_type_names(&self) -> std::collections::HashSet<String> {
        self.blocks().filter_map(|b| b.base_types()).flatten().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "#===\r\n# VERSION:  0.10.0b.2026\r\n# TYPE:     2-SEMI-STRICT\r\n\r\nShow # $type->currency $tier->s !x\r\n\tClass == \"Stackable Currency\"\r\n\tBaseType == \"Divine Orb\" \"Mirror of Kalandra\"\r\n\tSetFontSize 45\r\n\r\n#Show # $type->currency $tier->e\r\n#\tClass == \"Stackable Currency\"\r\n#\tSetFontSize 40\r\n\r\n";

    #[test]
    fn round_trip() {
        let d = FilterDoc::parse(SAMPLE);
        assert_eq!(d.render(), SAMPLE);
        assert_eq!(d.tagged_block_count(), 2);
        assert_eq!(d.header_value("TYPE").as_deref(), Some("2-SEMI-STRICT"));
    }

    #[test]
    fn edit_names_and_toggle_comment() {
        let mut d = FilterDoc::parse(SAMPLE);
        let mut blocks: Vec<&mut Block> = d.blocks_mut().collect();
        assert_eq!(blocks[0].base_types().unwrap(), vec!["Divine Orb", "Mirror of Kalandra"]);
        assert!(blocks[1].base_types().is_none());
        blocks[1].set_base_types(&["Exalted Orb".to_string()]);
        assert!(!blocks[1].is_commented());
        assert_eq!(blocks[1].lines[1], "\tBaseType == \"Exalted Orb\"");
        blocks[0].set_base_types(&[]);
        assert!(blocks[0].is_commented());
        assert!(blocks[0].base_types().is_none());
        assert_eq!(blocks[0].kind(), "Show");
    }
}
