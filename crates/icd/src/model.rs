//! The ICD's definitions, parsed from its YAML. `validation/aspn_schema.json`
//! in the ICD has the grammar.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, de::IgnoredAny};

use crate::error::{Error, Problem};
use crate::{lowering, readings, rules};

/// A loaded ICD: every definition, checked against the rules a lowering
/// relies on.
#[derive(Debug, Clone)]
pub struct Icd {
    defs: Vec<Def>,
    version: String,
}

#[derive(Debug, Clone)]
pub struct Def {
    /// The ICD name, e.g. `measurement_position`. Also the file stem.
    pub name: String,
    pub category: Category,
    pub experimental: bool,
    pub description: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Metadata,
    Measurement,
    /// A `type_*` definition.
    Type,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub description: String,
    /// The raw ICD units string. The ICD is not consistent
    /// (`s`/`sec`/`seconds`), and 62 fields have `various`, where a sibling
    /// enum gives the unit.
    pub units: Option<String>,
    pub kind: FieldKind,
}

#[derive(Debug, Clone)]
pub enum FieldKind {
    Typed(Type),
    /// An `enum:` field. `reserved` is the ICD `length`: the count of ordinals
    /// the ICD reserves (4, 8, 32 or 256), of which it defines only some.
    Enum {
        variants: Vec<Variant>,
        reserved: u32,
    },
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub name: String,
    /// The ordinal, with C enum semantics: one more than the previous variant,
    /// unless the ICD writes the variant as `NAME = <n>`.
    pub value: u32,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type {
    pub base: Base,
    /// Zero, one, or two dimensions.
    pub dims: Vec<Dim>,
    /// A trailing `?` in the ICD: the value can be missing.
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Base {
    Bool,
    Str,
    Int(u8),
    Uint(u8),
    Float(u8),
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dim {
    /// A literal extent, e.g. `float64[3]`.
    Fixed(usize),
    /// A sibling field with the extent, e.g. `float64[num_meas,
    /// num_meas]`.
    Field(String),
}

impl Icd {
    /// Load every definition under an ICD directory.
    ///
    /// The load checks what a lowering relies on: each array shape is one a
    /// binding has a type for, each count field is an unsigned sibling, each named
    /// type exists, the type graph has no cycle, and each message has the
    /// header and the time of validity the ICD gives every message.
    pub fn load(dir: &Path) -> Result<Self, Error> {
        if !dir.join("types").is_dir() {
            return Err(Error::from(Problem::NotAnIcd).at(dir));
        }

        let mut defs = Vec::new();
        let mut versions: Vec<(String, String)> = Vec::new();
        for sub in ["types", "metadata", "measurements"] {
            let sub_dir = dir.join(sub);
            let entries = std::fs::read_dir(&sub_dir)
                .map_err(|e| Error::from(Problem::Io(e)).at(&sub_dir))?;
            let mut paths = entries
                .map(|e| e.map(|e| e.path()))
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(|e| Error::from(Problem::Io(e)).at(&sub_dir))?;
            paths.retain(|p| p.extension().is_some_and(|e| e == "yaml"));
            paths.sort();

            for path in paths {
                let text = std::fs::read_to_string(&path)
                    .map_err(|e| Error::from(Problem::Io(e)).at(&path))?;
                let raw: RawDef = serde_saphyr::from_str(&text)
                    .map_err(|e| Error::from(Problem::Yaml(e.to_string())).at(&path))?;
                let version = raw.version.to_string();
                let def = raw.into_def().map_err(|e| e.at(&path))?;
                if path.file_stem().and_then(|s| s.to_str()) != Some(def.name.as_str()) {
                    return Err(Error::invalid(
                        "the definition name is not the file name. Give both one name.",
                    )
                    .in_def(&def.name)
                    .at(&path));
                }
                versions.push((def.name.clone(), version));
                defs.push(def);
            }
        }

        defs.sort_by(|a, b| a.name.cmp(&b.name));
        let version = common_version(&versions)?;
        let icd = Self { defs, version };
        icd.check().map_err(|e| {
            let file = e.def.as_deref().and_then(|name| icd.def(name)).map(|def| {
                let sub = match def.category {
                    Category::Metadata => "metadata",
                    Category::Measurement => "measurements",
                    Category::Type => "types",
                };
                dir.join(sub).join(format!("{}.yaml", def.name))
            });
            e.at(file.as_deref().unwrap_or(dir))
        })?;
        Ok(icd)
    }

    /// Every definition, in name order.
    pub fn defs(&self) -> &[Def] {
        &self.defs
    }

    pub fn def(&self, name: &str) -> Option<&Def> {
        self.defs.iter().find(|d| d.name == name)
    }

    /// The messages: metadata records, then measurements, each in the byte
    /// order of the ICD name. A `type_*` definition is not a message.
    pub fn messages(&self) -> Vec<&Def> {
        let mut messages: Vec<&Def> = self
            .defs
            .iter()
            .filter(|d| d.category != Category::Type)
            .collect();
        messages
            .sort_by(|a, b| (a.category, a.name.as_bytes()).cmp(&(b.category, b.name.as_bytes())));
        messages
    }

    /// The `version` every definition in this ICD gives, e.g. `2023`.
    pub fn version(&self) -> &str {
        &self.version
    }

    fn check(&self) -> Result<(), Error> {
        let mut seen: BTreeMap<&str, ()> = BTreeMap::new();
        for def in &self.defs {
            if seen.insert(def.name.as_str(), ()).is_some() {
                return Err(Error::invalid("two definitions have this name.").in_def(&def.name));
            }
            def.check(self).map_err(|e| e.in_def(&def.name))?;
        }
        for def in &self.defs {
            self.check_acyclic(def, &mut Vec::new())?;
        }
        rules::check(self)?;
        readings::check(self)
    }

    fn check_acyclic<'a>(&'a self, def: &'a Def, chain: &mut Vec<&'a str>) -> Result<(), Error> {
        if chain.contains(&def.name.as_str()) {
            return Err(
                Error::invalid("the definition contains itself through its named types.")
                    .in_def(&def.name),
            );
        }
        chain.push(&def.name);
        for field in &def.fields {
            if let FieldKind::Typed(Type {
                base: Base::Named(name),
                ..
            }) = &field.kind
                && let Some(child) = self.def(name)
            {
                self.check_acyclic(child, chain)?;
            }
        }
        chain.pop();
        Ok(())
    }
}

fn common_version(versions: &[(String, String)]) -> Result<String, Error> {
    let Some((_, first)) = versions.first() else {
        return Err(Error::invalid("the ICD has no definitions."));
    };
    for (name, version) in versions {
        if version != first {
            return Err(Error::invalid(format!(
                "the version is `{version}` and another definition gives `{first}`. \
                 Load one ICD version."
            ))
            .in_def(name));
        }
    }
    Ok(first.clone())
}

impl Def {
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == name)
    }

    /// The sibling fields this definition uses as array extents, each with the
    /// fields it gives a dimension.
    pub fn extent_fields(&self) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for f in &self.fields {
            let FieldKind::Typed(ty) = &f.kind else {
                continue;
            };
            for d in &ty.dims {
                if let Dim::Field(n) = d {
                    let controlled = out.entry(n.clone()).or_default();
                    if !controlled.contains(&f.name) {
                        controlled.push(f.name.clone());
                    }
                }
            }
        }
        out
    }

    /// Where a message keeps its `type_header`: `header`, or `info.header` for
    /// a metadata record. `None` for a `type_*` definition.
    pub fn header_path(&self) -> Option<&'static [&'static str]> {
        match self.category {
            Category::Measurement => Some(&["header"]),
            Category::Metadata => Some(&["info", "header"]),
            Category::Type => None,
        }
    }

    fn check(&self, icd: &Icd) -> Result<(), Error> {
        let mut seen: Vec<&str> = Vec::new();
        for field in &self.fields {
            if !lowering::is_identifier(&field.name) {
                return Err(Error::invalid(
                    "the name is not an identifier, or is a keyword. Give the field another name.",
                )
                .in_field(&field.name));
            }
            if seen.contains(&field.name.as_str()) {
                return Err(Error::invalid("two fields have this name.").in_field(&field.name));
            }
            seen.push(&field.name);
            if let FieldKind::Typed(Type {
                base: Base::Named(name),
                ..
            }) = &field.kind
            {
                match icd.def(name) {
                    Some(target) if target.category == Category::Type => {}
                    Some(_) => {
                        return Err(Error::invalid(format!(
                            "`{name}` is a message. Write a `type_*` definition."
                        ))
                        .in_field(&field.name));
                    }
                    None => {
                        return Err(Error::invalid(format!("no definition is named `{name}`."))
                            .in_field(&field.name));
                    }
                }
            }
        }
        lowering::lower(self)?;
        self.check_envelope()
    }

    /// Every message has a header and a time of validity. The ICD gives a
    /// measurement a `header` and a metadata record an `info`.
    fn check_envelope(&self) -> Result<(), Error> {
        let (first, ty) = match self.category {
            Category::Measurement => ("header", "type_header"),
            Category::Metadata => ("info", "type_metadataheader"),
            Category::Type => return Ok(()),
        };
        for (name, ty) in [(first, ty), ("time_of_validity", "type_timestamp")] {
            let scalar = Type {
                base: Base::Named(ty.to_owned()),
                dims: Vec::new(),
                optional: false,
            };
            match self.field(name).map(|f| &f.kind) {
                Some(FieldKind::Typed(found)) if *found == scalar => {}
                _ => {
                    return Err(Error::invalid(format!(
                        "a message needs the field `{name}` of type `{ty}`."
                    )));
                }
            }
        }
        Ok(())
    }
}

impl fmt::Display for Base {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Base::Bool => f.write_str("bool"),
            Base::Str => f.write_str("string"),
            Base::Int(n) => write!(f, "int{n}"),
            Base::Uint(n) => write!(f, "uint{n}"),
            Base::Float(n) => write!(f, "float{n}"),
            Base::Named(n) => f.write_str(n),
        }
    }
}

/// The grammar, from `validation/aspn_schema.json`:
///
/// ```text
/// <base> ( '[' dim (', ' dim)? ']' )? '?'?
/// ```
pub fn parse_type(s: &str) -> Result<Type, Error> {
    let s = s.trim();

    let (head, optional) = match s.strip_suffix('?') {
        Some(rest) => (rest, true),
        None => (s, false),
    };

    let (base_str, dims) = match head.strip_suffix(']') {
        Some(rest) => {
            let (base, inner) = rest
                .split_once('[')
                .ok_or_else(|| Error::invalid(format!("the type `{s}` has `]` with no `[`.")))?;
            let dims = inner
                .split(',')
                .map(|d| parse_dim(d.trim()))
                .collect::<Result<Vec<_>, _>>()?;
            if dims.len() > 2 {
                return Err(Error::invalid(format!(
                    "the type `{s}` has {} dimensions. The ICD grammar has one or two.",
                    dims.len()
                )));
            }
            (base, dims)
        }
        None => (head, Vec::new()),
    };

    Ok(Type {
        base: parse_base(base_str)?,
        dims,
        optional,
    })
}

/// `NAME`, or `NAME = <ordinal>`.
fn parse_variant_key(key: &str, implicit: u32) -> Result<(String, u32), Error> {
    match key.split_once('=') {
        Some((name, value)) => {
            let value = value
                .trim()
                .parse::<u32>()
                .map_err(|_| Error::invalid(format!("the ordinal in `{key}` is not a number.")))?;
            Ok((name.trim().to_owned(), value))
        }
        None => Ok((key.trim().to_owned(), implicit)),
    }
}

fn parse_dim(s: &str) -> Result<Dim, Error> {
    if s.is_empty() {
        return Err(Error::invalid("an array dimension is empty."));
    }
    match s.parse::<usize>() {
        Ok(n) => Ok(Dim::Fixed(n)),
        Err(_) => Ok(Dim::Field(s.to_owned())),
    }
}

fn parse_base(s: &str) -> Result<Base, Error> {
    let width = |rest: &str| -> Result<u8, Error> {
        match rest {
            "8" => Ok(8),
            "16" => Ok(16),
            "32" => Ok(32),
            "64" => Ok(64),
            _ => Err(Error::invalid(format!(
                "the base type `{s}` has a width that is not 8, 16, 32 or 64."
            ))),
        }
    };

    if let Some(rest) = s.strip_prefix("uint") {
        return Ok(Base::Uint(width(rest)?));
    }
    if let Some(rest) = s.strip_prefix("int") {
        return Ok(Base::Int(width(rest)?));
    }
    if let Some(rest) = s.strip_prefix("float") {
        return match width(rest)? {
            n @ (32 | 64) => Ok(Base::Float(n)),
            n => Err(Error::invalid(format!(
                "`float{n}` is not an ICD type. A float is 32 or 64 bits."
            ))),
        };
    }
    match s {
        "bool" => Ok(Base::Bool),
        "string" => Ok(Base::Str),
        // The schema has `enum` as a base, and the ICD always writes an enum
        // with the `enum:` key.
        "enum" => Err(Error::invalid(
            "`type: enum` has no variants. Write the enum with the `enum:` key.",
        )),
        _ if s.starts_with("type_") => Ok(Base::Named(s.to_owned())),
        other => Err(Error::invalid(format!(
            "`{other}` is not an ICD base type."
        ))),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDef {
    name: String,
    version: RawVersion,
    #[allow(dead_code)]
    system_type: String,
    category: String,
    #[serde(default)]
    #[allow(dead_code)]
    controlled: Option<IgnoredAny>,
    #[allow(dead_code)]
    distribution: String,
    experimental: bool,
    description: String,
    fields: Vec<RawField>,
}

/// The ICD writes `version: 2023`, which YAML reads as an integer.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawVersion {
    Number(u64),
    Text(String),
}

impl fmt::Display for RawVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::Text(s) => f.write_str(s),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawField {
    name: String,
    description: String,
    #[serde(default)]
    units: Option<String>,
    #[serde(rename = "type", default)]
    ty: Option<String>,
    // Each entry is a single-key map `{VARIANT: description}`, in ordinal
    // order.
    #[serde(rename = "enum", default)]
    variants: Option<Vec<BTreeMap<String, String>>>,
    #[serde(default)]
    length: Option<u32>,
}

impl RawDef {
    fn into_def(self) -> Result<Def, Error> {
        let category = match self.category.as_str() {
            "measurement" => Category::Measurement,
            "metadata" => Category::Metadata,
            "type" => Category::Type,
            other => {
                return Err(Error::invalid(format!(
                    "`{other}` is not a category. Write measurement, metadata or type."
                ))
                .in_def(&self.name));
            }
        };

        let fields = self
            .fields
            .into_iter()
            .map(|f| {
                let name = f.name.clone();
                f.into_field().map_err(|e| e.in_field(&name))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.in_def(&self.name))?;

        Ok(Def {
            name: self.name,
            category,
            experimental: self.experimental,
            description: normalize_doc(&self.description),
            fields,
        })
    }
}

impl RawField {
    fn into_field(self) -> Result<Field, Error> {
        // The schema's `oneOf` gives one of `type` and `enum`, and only one.
        let kind = match (self.ty, self.variants) {
            (Some(ty), None) => FieldKind::Typed(parse_type(&ty)?),
            (None, Some(raw)) => {
                let reserved = self
                    .length
                    .ok_or_else(|| Error::invalid("the enum has no `length`."))?;
                let mut next_value = 0u32;
                let variants = raw
                    .into_iter()
                    .map(|entry| {
                        let mut it = entry.into_iter();
                        let (key, description) = it
                            .next()
                            .ok_or_else(|| Error::invalid("an enum variant entry is empty."))?;
                        if it.next().is_some() {
                            return Err(Error::invalid(format!(
                                "the enum variant `{key}` has more than one key."
                            )));
                        }
                        let (name, value) = parse_variant_key(&key, next_value)?;
                        next_value = value.saturating_add(1);
                        Ok(Variant {
                            name,
                            value,
                            description: normalize_doc(&description),
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;

                if reserved > 256 {
                    return Err(Error::invalid(format!(
                        "the enum reserves {reserved} ordinals. An ICD enum is one byte."
                    )));
                }
                for v in &variants {
                    if !lowering::is_identifier(&v.name) {
                        return Err(Error::invalid(format!(
                            "the variant `{}` is not an identifier.",
                            v.name
                        )));
                    }
                    if v.value >= reserved {
                        return Err(Error::invalid(format!(
                            "the variant `{}` has ordinal {}, outside the {reserved} the enum \
                             reserves.",
                            v.name, v.value
                        )));
                    }
                }
                for (i, v) in variants.iter().enumerate() {
                    if variants[..i].iter().any(|w| w.value == v.value) {
                        return Err(Error::invalid(format!(
                            "two variants have ordinal {}.",
                            v.value
                        )));
                    }
                }
                FieldKind::Enum { variants, reserved }
            }
            (Some(_), Some(_)) => {
                return Err(Error::invalid("the field has both `type` and `enum`."));
            }
            (None, None) => {
                return Err(Error::invalid("the field has neither `type` nor `enum`."));
            }
        };

        Ok(Field {
            name: self.name,
            description: normalize_doc(&self.description),
            units: self.units,
            kind,
        })
    }
}

/// Fold ICD prose into continuous text. The source YAML gives no meaning to a
/// new line, and an empty line starts a new paragraph.
fn normalize_doc(s: &str) -> String {
    s.split("\n\n")
        .map(|para| para.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_type_grammar_parses() {
        let cases = [
            ("float64", Base::Float(64), vec![], false),
            ("float64?", Base::Float(64), vec![], true),
            ("float64[3]", Base::Float(64), vec![Dim::Fixed(3)], false),
            (
                "float64[num_meas, num_meas]",
                Base::Float(64),
                vec![Dim::Field("num_meas".into()), Dim::Field("num_meas".into())],
                false,
            ),
            (
                "float64[num_meas]?",
                Base::Float(64),
                vec![Dim::Field("num_meas".into())],
                true,
            ),
            (
                "type_integrity[num_integrity]",
                Base::Named("type_integrity".into()),
                vec![Dim::Field("num_integrity".into())],
                false,
            ),
        ];

        for (text, base, dims, optional) in cases {
            assert_eq!(
                parse_type(text).unwrap(),
                Type {
                    base,
                    dims,
                    optional
                },
                "parsing `{text}`"
            );
        }
    }

    #[test]
    fn an_unknown_base_is_refused() {
        assert!(parse_type("complex128").is_err());
        assert!(parse_type("int7").is_err());
        assert!(parse_type("enum").is_err());
        assert!(parse_type("float16").is_err());
    }

    #[test]
    fn an_ordinal_follows_the_previous_variant_unless_the_icd_pins_it() {
        assert_eq!(parse_variant_key("ECI", 0).unwrap(), ("ECI".into(), 0));
        assert_eq!(
            parse_variant_key("GEODETIC", 1).unwrap(),
            ("GEODETIC".into(), 1)
        );
        assert_eq!(
            parse_variant_key("RESERVED = 17", 0).unwrap(),
            ("RESERVED".into(), 17)
        );
    }

    #[test]
    fn a_doc_folds_lines_and_keeps_paragraphs() {
        assert_eq!(normalize_doc("a\n  b\n\n c\n d\n"), "a b\n\nc d");
    }
}
