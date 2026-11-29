//! Reading rustdoc's JSON output: the crates, their items, and the queries the walk needs.
//!
//! The JSON is read as plain values rather than through a typed model, so that a change in the
//! format's unrelated parts does not break the tool; only the fields read here matter.

use std::{collections::HashMap, fs, path::Path};

use serde_json::Value;

/// Every crate whose JSON was generated.
pub struct Crates {
    crates: Vec<Crate>,
}

struct Crate {
    name: String,
    json: Value,
    /// An item's id by its full path (crate name first), for items of this crate.
    by_path: HashMap<Vec<String>, u64>,
}

/// An item of one crate.
#[derive(Clone, Copy)]
pub struct ItemRef {
    krate: usize,
    id: u64,
}

/// A struct field as the walk sees it.
pub struct Field {
    pub name: String,
    pub doc: Option<String>,
    pub ty: Value,
    pub serde: Serde,
    /// The crate the field's type is resolved in.
    pub krate: usize,
}

impl Field {
    /// Whether the field's type is an `Option`, which a file may leave out.
    pub fn is_optional(&self) -> bool {
        self.ty["resolved_path"]["path"]
            .as_str()
            .is_some_and(|p| p.ends_with("Option"))
    }
}

/// The `serde` attributes the walk understands.
#[derive(Default, Clone)]
pub struct Serde {
    pub rename: Option<String>,
    pub rename_all: Option<String>,
    pub transparent: bool,
    pub try_from: Option<String>,
    pub flatten: bool,
    pub skip: bool,
    pub default: bool,
}

/// The types a struct's generic parameters stand for, by the parameter's name.
pub type Bindings = Vec<(String, Value)>;

/// What a type is, for the walk.
pub enum Shape {
    /// A struct with named fields, which is a TOML table, and the types its generic parameters
    /// stand for.
    Struct(ItemRef, Bindings),
    /// A `Vec` of a struct, which is an array of tables.
    List(ItemRef, Bindings),
    /// A table keyed by the variants of an enum, whose values are the second type.
    Variants {
        variants: Vec<(String, Option<String>)>,
        value: Option<Box<Shape>>,
    },
    /// Anything a key holds as a value.
    Leaf,
}

impl ItemRef {
    pub fn krate(self) -> usize {
        self.krate
    }
}

impl Crates {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let mut crates = Vec::new();
        let entries = fs::read_dir(dir).map_err(|e| {
            format!(
                "{}: could not read the rustdoc JSON directory ({e}); run scripts/tuning_docs.sh",
                dir.display()
            )
        })?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let json: Value =
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            let Some(name) = path.file_stem().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            let mut by_path = HashMap::new();
            if let Some(paths) = json["paths"].as_object() {
                for (id, summary) in paths {
                    if summary["crate_id"] != 0 {
                        continue;
                    }
                    let Ok(id) = id.parse::<u64>() else { continue };
                    let path: Vec<String> = summary["path"]
                        .as_array()
                        .map(|p| {
                            p.iter()
                                .filter_map(|s| s.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    by_path.insert(path, id);
                }
            }
            crates.push(Crate {
                name,
                json,
                by_path,
            });
        }
        if crates.is_empty() {
            return Err(format!("{}: no rustdoc JSON files", dir.display()));
        }
        crates.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Self { crates })
    }

    pub fn crate_names(&self) -> impl Iterator<Item = (usize, &str)> {
        self.crates
            .iter()
            .enumerate()
            .map(|(i, c)| (i, c.name.as_str()))
    }

    fn crate_index(&self, name: &str) -> Option<usize> {
        self.crates.iter().position(|c| c.name == name)
    }

    pub fn item(&self, item: ItemRef) -> Option<&Value> {
        self.crates[item.krate].json["index"].get(item.id.to_string())
    }

    /// The items of a crate, with their ids.
    pub fn items(&self, krate: usize) -> impl Iterator<Item = (ItemRef, &Value)> {
        self.crates[krate].json["index"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(move |(id, value)| {
                Some((
                    ItemRef {
                        krate,
                        id: id.parse().ok()?,
                    },
                    value,
                ))
            })
    }

    /// The struct or enum named `name` in the crate named `crate_name`, searched by name alone.
    pub fn find_named(&self, crate_name: &str, name: &str) -> Option<ItemRef> {
        let krate = self.crate_index(crate_name)?;
        self.items(krate).find_map(|(item, value)| {
            let matches = value["name"] == name
                && (value["inner"].get("struct").is_some() || value["inner"].get("enum").is_some());
            matches.then_some(item)
        })
    }

    pub fn name(&self, item: ItemRef) -> String {
        self.item(item)
            .and_then(|v| v["name"].as_str())
            .unwrap_or("?")
            .to_owned()
    }

    pub fn crate_name(&self, item: ItemRef) -> &str {
        &self.crates[item.krate].name
    }

    pub fn doc(&self, item: ItemRef) -> Option<String> {
        self.item(item)
            .and_then(|v| v["docs"].as_str())
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty())
    }

    /// The source file and the lines an item is declared on.
    pub fn span(&self, item: ItemRef) -> Option<(String, u64, u64)> {
        let span = &self.item(item)?["span"];
        Some((
            span["filename"].as_str()?.to_owned(),
            span["begin"][0].as_u64()?,
            span["end"][0].as_u64()?,
        ))
    }

    /// The root struct a `TuningFile<Root>` static names.
    pub fn tuning_file_root(&self, item: ItemRef) -> Option<ItemRef> {
        let value = self.item(item)?;
        let ty = value["inner"].get("static")?.get("type")?;
        let resolved = ty.get("resolved_path")?;
        if !resolved["path"].as_str()?.ends_with("TuningFile") {
            return None;
        }
        let arg = &resolved["args"]["angle_bracketed"]["args"][0]["type"];
        self.resolve_type(item.krate, arg)
    }

    /// The struct (or enum) a path type names, in whichever crate it is defined.
    pub fn resolve_type(&self, krate: usize, ty: &Value) -> Option<ItemRef> {
        let resolved = ty.get("resolved_path")?;
        let id = resolved["id"].as_u64()?;
        let here = ItemRef { krate, id };
        if self.item(here).is_some() {
            return Some(here);
        }
        let summary = self.crates[krate].json["paths"].get(id.to_string())?;
        let external = summary["crate_id"].as_u64()?.to_string();
        let name = self.crates[krate].json["external_crates"].get(&external)?["name"]
            .as_str()?
            .to_owned();
        let other = self.crate_index(&name)?;
        let path: Vec<String> = summary["path"]
            .as_array()?
            .iter()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect();
        let id = *self.crates[other].by_path.get(&path)?;
        Some(ItemRef { krate: other, id })
    }

    /// The named fields of a struct, in order. A struct that is not plain has none.
    pub fn fields(&self, item: ItemRef) -> Vec<Field> {
        let Some(value) = self.item(item) else {
            return Vec::new();
        };
        let Some(ids) = value["inner"]["struct"]["kind"]["plain"]["fields"].as_array() else {
            return Vec::new();
        };
        ids.iter()
            .filter_map(|id| {
                let field = ItemRef {
                    krate: item.krate,
                    id: id.as_u64()?,
                };
                let value = self.item(field)?;
                Some(Field {
                    name: value["name"].as_str()?.to_owned(),
                    doc: self.doc(field),
                    ty: value["inner"]["struct_field"].clone(),
                    serde: Serde::parse(&value["attrs"]),
                    krate: item.krate,
                })
            })
            .collect()
    }

    /// The single field of a tuple struct, if that is what the struct is.
    pub fn newtype_inner(&self, item: ItemRef) -> Option<Value> {
        let value = self.item(item)?;
        let ids = value["inner"]["struct"]["kind"]["tuple"].as_array()?;
        if ids.len() != 1 {
            return None;
        }
        let field = ItemRef {
            krate: item.krate,
            id: ids[0].as_u64()?,
        };
        Some(self.item(field)?["inner"]["struct_field"].clone())
    }

    pub fn struct_serde(&self, item: ItemRef) -> Serde {
        self.item(item)
            .map(|v| Serde::parse(&v["attrs"]))
            .unwrap_or_default()
    }

    /// An enum's variants with their file names and docs.
    pub fn variants(&self, item: ItemRef) -> Vec<(String, Option<String>)> {
        let Some(value) = self.item(item) else {
            return Vec::new();
        };
        let rename_all = Serde::parse(&value["attrs"]).rename_all;
        let Some(ids) = value["inner"]["enum"]["variants"].as_array() else {
            return Vec::new();
        };
        ids.iter()
            .filter_map(|id| {
                let variant = ItemRef {
                    krate: item.krate,
                    id: id.as_u64()?,
                };
                let v = self.item(variant)?;
                let name = v["name"].as_str()?;
                let serde = Serde::parse(&v["attrs"]);
                let key = serde.rename.unwrap_or_else(|| match rename_all.as_deref() {
                    Some("snake_case") => snake_case(name),
                    _ => name.to_owned(),
                });
                Some((key, self.doc(variant)))
            })
            .collect()
    }

    /// What a field's type is, with `bindings` the types of the enclosing struct's generics.
    pub fn shape(&self, krate: usize, ty: &Value, bindings: &Bindings) -> Shape {
        if let Some(name) = ty.get("generic").and_then(Value::as_str) {
            return match bindings.iter().find(|(n, _)| n == name) {
                Some((_, bound)) => self.shape(krate, bound, &Vec::new()),
                None => Shape::Leaf,
            };
        }
        let Some(resolved) = ty.get("resolved_path") else {
            return Shape::Leaf;
        };
        let name = resolved["path"].as_str().unwrap_or("");
        let last = name.rsplit("::").next().unwrap_or(name);
        let first_arg = &resolved["args"]["angle_bracketed"]["args"][0]["type"];
        match last {
            "Option" | "Box" | "Arc" => return self.shape(krate, first_arg, bindings),
            "Vec" => {
                return match self.shape(krate, first_arg, bindings) {
                    Shape::Struct(item, bound) => Shape::List(item, bound),
                    _ => Shape::Leaf,
                };
            }
            _ => {}
        }
        let Some(item) = self.resolve_type(krate, ty) else {
            return Shape::Leaf;
        };
        let Some(value) = self.item(item) else {
            return Shape::Leaf;
        };
        if let Some(alias) = value["inner"].get("type_alias") {
            return self.shape(item.krate, &alias["type"], &Vec::new());
        }
        if value["inner"].get("struct").is_none() {
            return Shape::Leaf;
        }
        let serde = self.struct_serde(item);
        if let Some(from) = &serde.try_from {
            return self.variants_shape(item, from);
        }
        if let Some(inner) = self.newtype_inner(item) {
            return self.shape(item.krate, &inner, &Vec::new());
        }
        if value["inner"]["struct"]["kind"].get("plain").is_some() {
            return Shape::Struct(item, self.bind(item, resolved));
        }
        Shape::Leaf
    }

    /// The generic arguments a path type gives its struct's type parameters.
    fn bind(&self, item: ItemRef, resolved: &Value) -> Bindings {
        let params = self.item(item).map_or(
            &Value::Null,
            |v| &v["inner"]["struct"]["generics"]["params"],
        );
        let names = params
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["kind"].get("type").is_some())
            .filter_map(|p| p["name"].as_str());
        let args = resolved["args"]["angle_bracketed"]["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a.get("type"));
        names
            .zip(args)
            .map(|(n, a)| (n.to_owned(), a.clone()))
            .collect()
    }

    /// A struct that deserializes through `HashMap<Enum, Value>` is a table keyed by the variants.
    fn variants_shape(&self, item: ItemRef, from: &str) -> Shape {
        let inner = from
            .trim()
            .strip_prefix("HashMap<")
            .and_then(|s| s.strip_suffix('>'));
        let Some((key, value)) = inner.and_then(|s| s.split_once(',')) else {
            return Shape::Leaf;
        };
        let crate_name = self.crate_name(item).to_owned();
        let Some(key) = self.find_named(&crate_name, key.trim()) else {
            return Shape::Leaf;
        };
        let value = self.find_named(&crate_name, value.trim()).map(|v| {
            Box::new(match self.item(v) {
                Some(value) if value["inner"].get("struct").is_some() => {
                    Shape::Struct(v, Vec::new())
                }
                _ => Shape::Leaf,
            })
        });
        Shape::Variants {
            variants: self.variants(key),
            value,
        }
    }
}

impl Serde {
    fn parse(attrs: &Value) -> Self {
        let mut serde = Serde::default();
        for attr in attrs.as_array().into_iter().flatten() {
            let Some(text) = attr["other"].as_str() else {
                continue;
            };
            let Some(body) = text
                .strip_prefix("#[serde(")
                .and_then(|t| t.strip_suffix(")]"))
            else {
                continue;
            };
            for part in split_top_level(body) {
                let (name, value) = match part.split_once('=') {
                    Some((n, v)) => (n.trim(), Some(v.trim().trim_matches('"').to_owned())),
                    None => (part.trim(), None),
                };
                match name {
                    "rename" => serde.rename = value,
                    "rename_all" => serde.rename_all = value,
                    "transparent" => serde.transparent = true,
                    "try_from" => serde.try_from = value,
                    "flatten" => serde.flatten = true,
                    "skip" | "skip_deserializing" => serde.skip = true,
                    "default" => serde.default = true,
                    _ => {}
                }
            }
        }
        serde
    }
}

/// Splits an attribute's arguments at the commas that are not inside quotes.
fn split_top_level(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (i, c) in body.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    parts.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

/// `PalmTouch` as `palm_touch`.
pub fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}
