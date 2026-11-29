//! Reading the comments in a TOML file and writing them from the docs, with the values untouched.
//!
//! A key's comment is the block of `#` lines directly above it, and a table's is the block directly
//! above its header. The file's header is the block above the first item, kept apart from that
//! item's own comment by a blank line. A comment is compared as text, whatever its wrapping.
//!
//! The records of an array of tables are the exception: the comment above the first record's header
//! is the doc, and nothing inside a record carries one, so a long generated list is not buried in
//! repeated comments and a generator writes only the two comments it can know.

use toml_edit::{Decor, DocumentMut, Item, Table};

use crate::{
    model::{Child, ChildShape, Expected},
    report::{Problem, Run},
};

/// The comment column the text wraps at.
const WIDTH: usize = 100;

/// Checks the comments of `text` against `expected`, recording what differs, and returns the text
/// with every comment regenerated from the docs.
pub fn sync(file: &str, text: &str, expected: &Expected, run: &mut Run) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    let mut sync = Sync {
        file,
        header: expected.header.as_deref(),
        first: true,
        bare: false,
        run,
    };
    sync.table(doc.as_table_mut(), &expected.children, "");
    if sync.first {
        // A file with no items has no place for its header.
        return Ok(doc.to_string());
    }
    Ok(doc.to_string())
}

struct Sync<'a> {
    file: &'a str,
    header: Option<&'a str>,
    /// Whether the next item written is the file's first, which carries the header.
    first: bool,
    /// Whether the table being walked is inside a record of an array of tables, whose keys and
    /// tables carry no comment.
    bare: bool,
    run: &'a mut Run,
}

/// Where a comment sits, which decides the blank line above it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// A table header: a blank line above.
    Header,
    /// The first key under a header: none above.
    FirstKey,
    /// Any later key: a blank line above.
    Key,
}

impl Sync<'_> {
    fn table(&mut self, table: &mut Table, children: &[Child], path: &str) {
        self.keys(table, children, path);
        self.subtables(table, children, path);
    }

    /// The key-value children, in file order.
    fn keys(&mut self, table: &mut Table, children: &[Child], path: &str) {
        let present: Vec<String> = table.iter().map(|(k, _)| k.to_owned()).collect();
        for key in &present {
            if !children.iter().any(|c| &c.key == key) {
                self.run.problem(Problem::UnknownKey {
                    file: self.file.to_owned(),
                    at: join(path, key),
                });
            }
        }
        for child in children {
            if child.required && !present.contains(&child.key) {
                self.run.problem(Problem::MissingKey {
                    file: self.file.to_owned(),
                    at: join(path, &child.key),
                });
            }
        }
        let mut first_key = true;
        for key in &present {
            let Some(child) = children.iter().find(|c| &c.key == key) else {
                continue;
            };
            let is_value = table.get(key).is_some_and(Item::is_value);
            if !is_value {
                continue;
            }
            let slot = if (first_key && !path.is_empty()) || self.bare {
                Slot::FirstKey
            } else {
                Slot::Key
            };
            first_key = false;
            let at = join(path, key);
            let at = format!("{at} ({})", child.at);
            let doc = if self.bare {
                None
            } else {
                child.doc.as_deref()
            };
            if let Some(mut key_mut) = table.key_mut(key) {
                self.apply(key_mut.leaf_decor_mut(), doc, slot, &at);
            }
        }
    }

    /// The table children, in file order.
    fn subtables(&mut self, table: &mut Table, children: &[Child], path: &str) {
        let mut keys: Vec<(isize, String)> = table
            .iter()
            .filter(|(_, item)| !item.is_value())
            .map(|(k, item)| (position(item), k.to_owned()))
            .collect();
        keys.sort();
        for (_, key) in keys {
            let Some(child) = children.iter().find(|c| c.key == key) else {
                continue;
            };
            let at = join(path, &key);
            let Some(item) = table.get_mut(&key) else {
                continue;
            };
            let shown = format!("{at} ({})", child.at);
            match (item, &child.shape) {
                (Item::Table(sub), ChildShape::Table(grand)) => {
                    let doc = if self.bare {
                        None
                    } else {
                        child.doc.as_deref()
                    };
                    if sub.is_implicit() && doc.is_some() {
                        sub.set_implicit(false);
                    }
                    if !sub.is_implicit() {
                        self.apply(sub.decor_mut(), doc, Slot::Header, &shown);
                    }
                    self.table(sub, grand, &at);
                }
                (Item::ArrayOfTables(array), ChildShape::ArrayOfTables(grand)) => {
                    let outer = self.bare;
                    for (i, entry) in array.iter_mut().enumerate() {
                        let doc = if i == 0 && !outer {
                            child.doc.as_deref()
                        } else {
                            None
                        };
                        self.apply(entry.decor_mut(), doc, Slot::Header, &shown);
                        self.bare = true;
                        self.table(entry, grand, &at);
                    }
                    self.bare = outer;
                }
                (Item::Table(sub), _) => {
                    // A table the struct side cannot walk: its type is missing from the rustdoc
                    // JSON, or the field is not a struct, so its keys would go unchecked.
                    self.run.problem(Problem::Unwalked {
                        file: self.file.to_owned(),
                        at: shown.clone(),
                    });
                    let doc = if self.bare {
                        None
                    } else {
                        child.doc.as_deref()
                    };
                    self.apply(sub.decor_mut(), doc, Slot::Header, &shown);
                }
                _ => {}
            }
        }
    }

    /// Compares the comment in `decor` with `doc` and replaces it with the doc's.
    fn apply(&mut self, decor: &mut Decor, doc: Option<&str>, slot: Slot, at: &str) {
        let existing = decor
            .prefix()
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_owned();
        let parsed = Prefix::parse(&existing);
        let is_first = std::mem::take(&mut self.first);
        let found_item = parsed.attached.clone();
        if is_first {
            let found = parsed.header.clone().unwrap_or_default();
            let expected = self.header.unwrap_or("");
            if found != expected {
                self.run.problem(Problem::HeaderDiffers {
                    file: self.file.to_owned(),
                    expected: expected.to_owned(),
                    found,
                });
            }
        }
        match (doc, found_item) {
            (Some(doc), Some(found)) if found == doc => {}
            (Some(doc), Some(found)) => self.run.problem(Problem::CommentDiffers {
                file: self.file.to_owned(),
                at: at.to_owned(),
                expected: doc.to_owned(),
                found,
            }),
            (Some(_), None) => self.run.problem(Problem::MissingComment {
                file: self.file.to_owned(),
                at: at.to_owned(),
            }),
            (None, Some(found)) => self.run.problem(Problem::CommentDiffers {
                file: self.file.to_owned(),
                at: at.to_owned(),
                expected: String::new(),
                found,
            }),
            (None, None) => {}
        }
        let mut prefix = String::new();
        if is_first {
            if let Some(header) = self.header {
                prefix.push_str(&comment(header));
                prefix.push('\n');
            }
        } else if slot != Slot::FirstKey {
            prefix.push('\n');
        }
        if let Some(doc) = doc {
            prefix.push_str(&comment(doc));
        }
        decor.set_prefix(prefix);
    }
}

/// The comment blocks in the text above an item.
struct Prefix {
    /// The block kept apart from the item by a blank line, which is the file's header when the
    /// item is the first.
    header: Option<String>,
    /// The block directly above the item.
    attached: Option<String>,
}

impl Prefix {
    fn parse(prefix: &str) -> Self {
        let mut blocks: Vec<Vec<&str>> = Vec::new();
        let mut open = false;
        let mut attached = false;
        // The text after the last newline is the item's indentation, not a line of its own.
        let lines = prefix.rsplit_once('\n').map_or("", |(lines, _)| lines);
        let lines = if prefix.contains('\n') {
            lines.split('\n').collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        for line in lines {
            let line = line.trim();
            if let Some(text) = line.strip_prefix('#') {
                if !open {
                    blocks.push(Vec::new());
                }
                open = true;
                attached = true;
                blocks
                    .last_mut()
                    .expect("a block was just opened")
                    .push(text.trim());
            } else if line.is_empty() {
                open = false;
                attached = false;
            }
        }
        let text = |block: &Vec<&str>| {
            block
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let attached_block = if attached { blocks.pop() } else { None };
        let header =
            (!blocks.is_empty()).then(|| blocks.iter().map(text).collect::<Vec<_>>().join(" "));
        Self {
            header,
            attached: attached_block.as_ref().map(text),
        }
    }
}

/// A comment of `text`, wrapped, one `# ` line each.
fn comment(text: &str) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > WIDTH - 2 {
            out.push_str("# ");
            out.push_str(&line);
            out.push('\n');
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        out.push_str("# ");
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

/// Where an item's header sits in the file; an implicit table is as early as its first descendant.
fn position(item: &Item) -> isize {
    match item {
        Item::Table(table) => table.position().unwrap_or_else(|| {
            table
                .iter()
                .filter(|(_, child)| !child.is_value())
                .map(|(_, child)| position(child))
                .min()
                .unwrap_or(isize::MAX)
        }),
        Item::ArrayOfTables(array) => array
            .iter()
            .filter_map(Table::position)
            .min()
            .unwrap_or(isize::MAX),
        _ => isize::MAX,
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_comment_wraps_at_the_width() {
        let text = "word ".repeat(40);
        let wrapped = comment(&text);
        assert!(
            wrapped
                .lines()
                .all(|l| l.len() <= WIDTH && l.starts_with("# "))
        );
        assert_eq!(
            wrapped.split_whitespace().filter(|w| *w == "word").count(),
            40
        );
    }

    #[test]
    fn the_header_is_kept_apart_from_the_item_comment() {
        let parsed = Prefix::parse("# The file.\n\n# The key,\n# wrapped.\n");
        assert_eq!(parsed.header.as_deref(), Some("The file."));
        assert_eq!(parsed.attached.as_deref(), Some("The key, wrapped."));
    }

    #[test]
    fn a_block_with_a_blank_line_after_it_is_not_attached() {
        let parsed = Prefix::parse("# The file.\n\n");
        assert_eq!(parsed.header.as_deref(), Some("The file."));
        assert_eq!(parsed.attached, None);
    }

    #[test]
    fn sync_writes_comments_and_keeps_values() {
        use crate::model::{Child, ChildShape};
        let leaf = |key: &str, doc: &str| Child {
            key: key.into(),
            doc: Some(doc.into()),
            at: key.into(),
            shape: ChildShape::Leaf,
            required: true,
        };
        let expected = Expected {
            header: Some("A sample file.".into()),
            children: vec![
                leaf("speed", "How fast, metres per second."),
                Child {
                    key: "inner".into(),
                    doc: Some("The inner table.".into()),
                    at: "inner".into(),
                    shape: ChildShape::Table(vec![leaf("gain", "The gain.")]),
                    required: true,
                },
            ],
        };
        let mut run = Run::default();
        let out = sync(
            "x/y.toml",
            "speed = 2.5\n\n[inner]\ngain = 1\n",
            &expected,
            &mut run,
        )
        .unwrap();
        assert_eq!(
            out,
            "# A sample file.\n\n# How fast, metres per second.\nspeed = 2.5\n\n# The inner table.\n[inner]\n# The gain.\ngain = 1\n"
        );
        assert!(!run.is_clean());
        let mut again = Run::default();
        let stable = sync("x/y.toml", &out, &expected, &mut again).unwrap();
        assert_eq!(stable, out);
        assert!(again.is_clean(), "{:?}", again.unfixable());
    }

    #[test]
    fn the_records_of_an_array_carry_no_key_comments() {
        let leaf = |key: &str, doc: &str| Child {
            key: key.into(),
            doc: Some(doc.into()),
            at: key.into(),
            shape: ChildShape::Leaf,
            required: true,
        };
        let expected = Expected {
            header: Some("A list.".into()),
            children: vec![Child {
                key: "item".into(),
                doc: Some("One item.".into()),
                at: "item".into(),
                shape: ChildShape::ArrayOfTables(vec![
                    leaf("name", "The name."),
                    Child {
                        key: "inner".into(),
                        doc: Some("The inner table.".into()),
                        at: "inner".into(),
                        shape: ChildShape::Table(vec![leaf("gain", "The gain.")]),
                        required: false,
                    },
                ]),
                required: true,
            }],
        };
        let text = "[[item]]\n# Stale.\nname = \"a\"\n\n[item.inner]\ngain = 1\n\n[[item]]\nname = \"b\"\n";
        let mut run = Run::default();
        let out = sync("x/y.toml", text, &expected, &mut run).unwrap();
        assert_eq!(
            out,
            "# A list.\n\n# One item.\n[[item]]\nname = \"a\"\n\n[item.inner]\ngain = 1\n\n[[item]]\nname = \"b\"\n"
        );
        assert!(!run.is_clean(), "a comment inside a record is drift");
        let mut again = Run::default();
        assert_eq!(sync("x/y.toml", &out, &expected, &mut again).unwrap(), out);
        assert!(again.is_clean(), "{:?}", again.unfixable());
    }
}
