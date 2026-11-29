//! What the files should say: the roots the files are tied to, and the tree of tables and keys
//! with the doc each one carries, built from the structs' fields.

use std::{collections::HashSet, fs, path::Path};

use crate::{
    report::{Problem, Run},
    rustdoc::{Bindings, Crates, Field, ItemRef, Shape},
};

/// Files that are not tuning but are TOML with a struct behind them: `data_table!` hides the root
/// type, so these are named here.
const EXTRA_ROOTS: &[(&str, &str, &str)] = &[
    ("spawn/spawn_presets.toml", "jc3vr_weapons", "PresetFile"),
    (
        "tooling/rule_state_names.toml",
        "jc3vr_tooling",
        "NamesFile",
    ),
];

/// One file and the struct that reads it.
pub struct Root {
    /// The file under the data directory, as `<directory>/<file>`.
    pub file: String,
    pub item: ItemRef,
}

pub struct Roots {
    pub roots: Vec<Root>,
}

impl Roots {
    /// Every `tuning_file!` declaration in the crates, and the extra roots.
    pub fn discover(crates: &Crates, repo: &Path) -> Result<Self, String> {
        let mut roots = Vec::new();
        let names: Vec<(usize, String)> = crates
            .crate_names()
            .map(|(i, n)| (i, n.to_owned()))
            .collect();
        for (krate, _) in &names {
            for (item, value) in crates.items(*krate) {
                if value["inner"].get("static").is_none() {
                    continue;
                }
                let Some(root) = crates.tuning_file_root(item) else {
                    continue;
                };
                let (filename, begin, end) = crates
                    .span(item)
                    .ok_or_else(|| format!("{}: no source span", crates.name(item)))?;
                let source = repo.join(&filename);
                let text = fs::read_to_string(&source)
                    .map_err(|e| format!("{}: {e}", source.display()))?;
                let file = text
                    .lines()
                    .skip(begin as usize - 1)
                    .take((end - begin + 1) as usize)
                    .find_map(literal_toml_path)
                    .ok_or_else(|| {
                        format!("{filename}:{begin}: no data file path in the declaration")
                    })?;
                roots.push(Root { file, item: root });
            }
        }
        for (file, crate_name, name) in EXTRA_ROOTS {
            let item = crates
                .find_named(crate_name, name)
                .ok_or_else(|| format!("{crate_name}::{name}: not in the rustdoc JSON"))?;
            roots.push(Root {
                file: (*file).to_owned(),
                item,
            });
        }
        roots.sort_by(|a, b| a.file.cmp(&b.file));
        for pair in roots.windows(2) {
            if pair[0].file == pair[1].file {
                return Err(format!("{} is declared twice", pair[0].file));
            }
        }
        Ok(Self { roots })
    }
}

/// The string literal ending in `.toml` on a line, without its quotes.
fn literal_toml_path(line: &str) -> Option<String> {
    let start = line.find('"')?;
    let rest = &line[start + 1..];
    let end = rest.find('"')?;
    let literal = &rest[..end];
    literal.ends_with(".toml").then(|| literal.to_owned())
}

/// The comments a file should carry.
pub struct Expected {
    /// The file's header: the root struct's first paragraph.
    pub header: Option<String>,
    pub children: Vec<Child>,
}

/// One key or table the file should have.
pub struct Child {
    pub key: String,
    /// The first paragraph of the doc, cleaned, or none when there is no doc.
    pub doc: Option<String>,
    /// The Rust path used in reports: `Struct.field`.
    pub at: String,
    pub shape: ChildShape,
    /// Whether the file must hold the key.
    pub required: bool,
}

pub enum ChildShape {
    Leaf,
    Table(Vec<Child>),
    ArrayOfTables(Vec<Child>),
}

impl Expected {
    pub fn build(crates: &Crates, root: &Root, run: &mut Run) -> Result<Self, String> {
        let mut walker = Walker {
            crates,
            run,
            file: &root.file,
            seen: HashSet::new(),
        };
        let name = crates.name(root.item);
        let header = walker.struct_doc(root.item);
        let children = match crates.newtype_inner(root.item) {
            Some(inner) => match crates.shape(root.item.krate(), &inner, &Vec::new()) {
                Shape::Struct(item, bound) => walker.children(item, &bound),
                _ => return Err(format!("{name}: a root must be a struct of tables")),
            },
            None => walker.children(root.item, &Vec::new()),
        };
        Ok(Self { header, children })
    }
}

struct Walker<'a> {
    crates: &'a Crates,
    run: &'a mut Run,
    file: &'a str,
    seen: HashSet<String>,
}

impl Walker<'_> {
    /// The cleaned first paragraph of a struct's doc, reporting a missing doc once.
    fn struct_doc(&mut self, item: ItemRef) -> Option<String> {
        let at = format!(
            "{}::{}",
            self.crates.crate_name(item),
            self.crates.name(item)
        );
        let doc = self.crates.doc(item);
        if self.seen.insert(at.clone()) {
            match &doc {
                None => self.run.problem(Problem::Undocumented {
                    file: self.file.to_owned(),
                    at,
                }),
                Some(doc) => self.lint(&at, doc),
            }
        }
        doc.map(|d| first_paragraph(&d))
    }

    fn lint(&mut self, at: &str, doc: &str) {
        let paragraph = raw_first_paragraph(doc);
        if paragraph.contains("::") || paragraph.contains("[`") || paragraph.contains("crate") {
            self.run.problem(Problem::CodeFacing {
                file: self.file.to_owned(),
                at: at.to_owned(),
            });
        }
    }

    fn children(&mut self, item: ItemRef, bindings: &Bindings) -> Vec<Child> {
        let struct_name = self.crates.name(item);
        self.struct_doc(item);
        self.crates
            .fields(item)
            .into_iter()
            .filter(|field| !field.serde.skip && !field.serde.flatten)
            .map(|field| self.child(&struct_name, field, bindings))
            .collect()
    }

    fn child(&mut self, struct_name: &str, field: Field, bindings: &Bindings) -> Child {
        let key = field
            .serde
            .rename
            .clone()
            .unwrap_or_else(|| field.name.clone());
        let at = format!("{struct_name}.{}", field.name);
        let shape = self.crates.shape(field.krate, &field.ty, bindings);
        let required = !field.serde.default && !field.is_optional();
        let (own, shape) = match shape {
            Shape::Leaf => (field.doc.clone(), ChildShape::Leaf),
            Shape::Struct(item, bound) => {
                let fallback = self.struct_doc(item);
                (
                    field.doc.clone().or(fallback),
                    ChildShape::Table(self.children(item, &bound)),
                )
            }
            Shape::List(item, bound) => {
                let fallback = self.struct_doc(item);
                (
                    field.doc.clone().or(fallback),
                    ChildShape::ArrayOfTables(self.children(item, &bound)),
                )
            }
            Shape::Variants { variants, value } => {
                let children = variants
                    .into_iter()
                    .map(|(key, doc)| self.variant_child(struct_name, key, doc, value.as_deref()))
                    .collect();
                (field.doc.clone(), ChildShape::Table(children))
            }
        };
        match &field.doc {
            None if matches!(shape, ChildShape::Leaf) => self.run.problem(Problem::Undocumented {
                file: self.file.to_owned(),
                at: at.clone(),
            }),
            Some(doc) => self.lint(&at, doc),
            None => {}
        }
        let doc = own.map(|d| first_paragraph(&d));
        if doc.is_none() && !matches!(shape, ChildShape::Leaf) {
            self.run.problem(Problem::Undocumented {
                file: self.file.to_owned(),
                at: at.clone(),
            });
        }
        Child {
            key,
            doc,
            at,
            shape,
            required,
        }
    }

    fn variant_child(
        &mut self,
        struct_name: &str,
        key: String,
        doc: Option<String>,
        value: Option<&Shape>,
    ) -> Child {
        let at = format!("{struct_name}.{key}");
        if doc.is_none() {
            self.run.problem(Problem::Undocumented {
                file: self.file.to_owned(),
                at: at.clone(),
            });
        } else if let Some(doc) = &doc {
            self.lint(&at, doc);
        }
        let shape = match value {
            Some(Shape::Struct(item, bound)) => ChildShape::Table(self.children(*item, bound)),
            _ => ChildShape::Leaf,
        };
        Child {
            key,
            doc: doc.map(|d| first_paragraph(&d)),
            at,
            shape,
            required: true,
        }
    }
}

/// The first paragraph of a doc as the doc wrote it: up to the first blank line.
fn raw_first_paragraph(doc: &str) -> String {
    doc.trim().split("\n\n").next().unwrap_or("").to_owned()
}

/// The first paragraph of a doc, on one line, with links reduced to their text.
pub fn first_paragraph(doc: &str) -> String {
    let paragraph = raw_first_paragraph(doc);
    let collapsed = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
    strip_links(&collapsed)
}

/// `[text](target)` as `text`, and `[`code`]` as `` `code` ``.
fn strip_links(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else {
            out.push_str(&rest[open..]);
            return out;
        };
        out.push_str(&after[..close]);
        rest = &after[close + 1..];
        if let Some(end) = rest.strip_prefix('(').and_then(|target| target.find(')')) {
            rest = &rest[end + 2..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_doc_is_its_first_paragraph_on_one_line() {
        let doc = "How long the flow\nwaits, seconds.\n\nContributor detail.";
        assert_eq!(first_paragraph(doc), "How long the flow waits, seconds.");
    }

    #[test]
    fn links_reduce_to_their_text() {
        assert_eq!(
            first_paragraph("See [`Thing`](crate::Thing) and [`Other`] now."),
            "See `Thing` and `Other` now."
        );
    }

    #[test]
    fn a_data_path_is_the_toml_literal_on_the_line() {
        assert_eq!(
            literal_toml_path("    pub static A: B = \"hands/grab.toml\";"),
            Some("hands/grab.toml".to_owned())
        );
        assert_eq!(literal_toml_path("    /// The \"grab\" file."), None);
    }
}
