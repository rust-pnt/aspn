//! What every binding of the ICD shares: the names, and each field resolved
//! one time into its role, its array shape and its element type.
//!
//! A binding that reads [`Lowered`] agrees with every other binding on which
//! count fields survive and on what a type is called, so a conversion between
//! two of them compiles.

use heck::ToUpperCamelCase;

use crate::error::Error;
use crate::model::{Base, Def, Dim, Field, FieldKind, Type, Variant};

#[derive(Debug, Clone)]
pub struct Lowered<'a> {
    pub def: &'a Def,
    pub fields: Vec<LoweredField<'a>>,
    /// The parallel arrays of the definition, each as one array of rows.
    pub rows: Vec<Rows<'a>>,
}

/// Two or more mandatory arrays with one count: parallel arrays, where row
/// `i` is element `i` of each. A binding gives them one array of a row
/// struct, so the arrays have one length by construction.
#[derive(Debug, Clone)]
pub struct Rows<'a> {
    pub count: &'a str,
    /// The name of the one array in a binding: the count with no `num_`.
    pub field: &'a str,
    /// The arrays, in declaration order. Each is a field of the row.
    pub members: Vec<&'a str>,
}

/// One field of the canonical type.
#[derive(Debug, Clone, Copy)]
pub enum Member<'l, 'a> {
    Field(&'l LoweredField<'a>),
    Rows(&'l Rows<'a>),
}

#[derive(Debug, Clone)]
pub struct LoweredField<'a> {
    pub field: &'a Field,
    pub kind: Kind<'a>,
}

#[derive(Debug, Clone)]
pub enum Kind<'a> {
    Value {
        elem: Elem<'a>,
        shape: Shape<'a>,
        optional: bool,
    },
    /// A field with the length of sibling arrays.
    Extent(Extent<'a>),
}

#[derive(Debug, Clone)]
pub struct Extent<'a> {
    /// The width of the unsigned ICD count type.
    pub bits: u8,
    /// Whether the count is a field of the canonical type. A count is elided
    /// where a mandatory array gives it back; it is kept where every array it
    /// controls is optional, because then no array has the length.
    pub kept: bool,
    /// The fields this count gives a dimension, in declaration order.
    pub controls: Vec<&'a str>,
    /// Where the count comes from when a value is written.
    pub source: Source<'a>,
}

/// Where a binding reads a count from a canonical value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source<'a> {
    /// The length of this mandatory one-dimension array.
    Len(&'a str),
    /// The length of this array of rows.
    Rows(&'a str),
    /// The order of this mandatory square matrix.
    Dim(&'a str),
    /// The count field itself, which the canonical type keeps.
    Field,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape<'a> {
    Scalar,
    /// `T[n]` with a literal `n`.
    Fixed(usize),
    /// `T[n, n]` with a literal `n`.
    FixedSquare(usize),
    /// `T[count]`, the length in the sibling field `count`.
    Dyn(&'a str),
    /// `T[count, count]`, the order in the sibling field `count`.
    DynSquare(&'a str),
}

#[derive(Debug, Clone, Copy)]
pub enum Elem<'a> {
    Bool,
    Str,
    Int(u8),
    Uint(u8),
    Float(u8),
    /// A `type_*` definition, by ICD name.
    Named(&'a str),
    /// An enum the field declares in place.
    Enum {
        variants: &'a [Variant],
        reserved: u32,
    },
}

impl<'a> Lowered<'a> {
    pub fn field(&self, name: &str) -> Option<&LoweredField<'a>> {
        self.fields.iter().find(|f| f.field.name == name)
    }

    pub fn extent(&self, name: &str) -> Option<&Extent<'a>> {
        match &self.field(name)?.kind {
            Kind::Extent(extent) => Some(extent),
            Kind::Value { .. } => None,
        }
    }

    /// The rows the array `name` is a column of.
    pub fn rows_of(&self, name: &str) -> Option<&Rows<'a>> {
        self.rows.iter().find(|r| r.members.contains(&name))
    }

    /// The fields of the canonical type: every field but an elided count,
    /// with each group of parallel arrays as one array of rows, at the place
    /// of its first array.
    pub fn members(&self) -> impl Iterator<Item = Member<'_, 'a>> {
        self.fields.iter().filter_map(|f| match &f.kind {
            Kind::Extent(e) if !e.kept => None,
            _ => match self.rows_of(f.name()) {
                Some(rows) if rows.members[0] == f.name() => Some(Member::Rows(rows)),
                Some(_) => None,
                None => Some(Member::Field(f)),
            },
        })
    }

    pub fn member_names(&self) -> impl Iterator<Item = &str> {
        self.members().map(|m| match m {
            Member::Field(f) => f.name(),
            Member::Rows(rows) => rows.field,
        })
    }
}

impl LoweredField<'_> {
    pub fn name(&self) -> &str {
        &self.field.name
    }
}

/// The words a Rust binding cannot use for a field.
const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
    "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "try",
    "type", "unsafe", "use", "where", "while",
];

/// Whether `name` is an identifier in every binding: ASCII letters, digits and
/// `_`, with no digit first, and no keyword.
pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&name)
}

/// An array shape with no Rust type is refused here, so an emitter matches on
/// [`Shape`] and has no error case of its own.
pub fn lower(def: &Def) -> Result<Lowered<'_>, Error> {
    let extents = def.extent_fields();
    let mut fields = Vec::with_capacity(def.fields.len());

    let rows = lower_rows(def, &extents)?;
    for field in &def.fields {
        let kind = match extents.get(&field.name) {
            Some(controls) => Kind::Extent(lower_extent(def, field, controls, &rows)?),
            None => lower_value(def, field)?,
        };
        fields.push(LoweredField { field, kind });
    }

    Ok(Lowered { def, fields, rows })
}

/// The mandatory one-dimension arrays of `def` with the count `count`.
fn columns<'a>(def: &'a Def, controlled: &[String]) -> Vec<&'a str> {
    controlled
        .iter()
        .filter_map(|name| def.field(name))
        .filter(|f| matches!(&f.kind, FieldKind::Typed(ty) if !ty.optional && ty.dims.len() == 1))
        .map(|f| f.name.as_str())
        .collect()
}

/// The prefix the ICD gives every count field.
const COUNT_PREFIX: &str = "num_";

/// The parallel arrays of a definition. The array of rows has the name of the
/// count with no `num_`: `num_obs` gives `obs`.
fn lower_rows<'a>(
    def: &'a Def,
    extents: &std::collections::BTreeMap<String, Vec<String>>,
) -> Result<Vec<Rows<'a>>, Error> {
    let mut rows = Vec::new();
    for field in &def.fields {
        let Some(controlled) = extents.get(&field.name) else {
            continue;
        };
        let members = columns(def, controlled);
        if members.len() < 2 {
            continue;
        }
        let err = |message: String| Error::invalid(message).in_field(&field.name);
        let name = field.name.strip_prefix(COUNT_PREFIX).ok_or_else(|| {
            err(format!(
                "the count gives two arrays one length, and its name has no `{COUNT_PREFIX}` \
                 to make the name of the rows from."
            ))
        })?;
        if name.is_empty() || def.field(name).is_some() {
            return Err(err(format!(
                "the rows of this count are named `{name}`, and the definition has a field \
                 of that name."
            )));
        }
        rows.push(Rows {
            count: &field.name,
            field: name,
            members,
        });
    }
    Ok(rows)
}

/// `measurement_time` + `obs` -> `MeasurementTimeObs`.
pub fn row_name(def: &Def, rows: &Rows<'_>) -> String {
    format!(
        "{}{}",
        type_name(&def.name),
        rows.field.to_upper_camel_case()
    )
}

fn lower_value<'a>(def: &'a Def, field: &'a Field) -> Result<Kind<'a>, Error> {
    let err = |message: String| Error::invalid(message).in_field(&field.name);

    let ty = match &field.kind {
        FieldKind::Enum { variants, reserved } => {
            return Ok(Kind::Value {
                elem: Elem::Enum {
                    variants,
                    reserved: *reserved,
                },
                shape: Shape::Scalar,
                optional: false,
            });
        }
        FieldKind::Typed(ty) => ty,
    };

    let shape = match ty.dims.as_slice() {
        [] => Shape::Scalar,
        [Dim::Fixed(n)] => Shape::Fixed(*n),
        [Dim::Field(count)] => Shape::Dyn(count),
        [Dim::Fixed(a), Dim::Fixed(b)] if a == b => Shape::FixedSquare(*a),
        [Dim::Field(a), Dim::Field(b)] if a == b => Shape::DynSquare(a),
        _ => {
            return Err(err(
                "the array is not one dimension or a square. Write one dimension or two equal ones."
                    .to_owned(),
            ));
        }
    };
    if let Shape::Dyn(count) | Shape::DynSquare(count) = shape {
        // The wire has no length but the count, so the count is read first.
        let position = |name: &str| def.fields.iter().position(|f| f.name == name);
        match (position(count), position(&field.name)) {
            (Some(count_at), Some(field_at)) if count_at < field_at => {}
            (Some(_), _) => {
                return Err(err(format!(
                    "the dimension `{count}` is after the array. Declare the count first."
                )));
            }
            (None, _) => {
                return Err(err(format!(
                    "the dimension `{count}` is not a field of this definition."
                )));
            }
        }
    }
    if let Shape::Fixed(n) | Shape::FixedSquare(n) = shape {
        if n == 0 {
            return Err(err("the array has no elements.".to_owned()));
        }
        if !matches!(
            ty.base,
            Base::Int(_) | Base::Uint(_) | Base::Float(_) | Base::Bool
        ) {
            return Err(err(
                "a fixed array has a number or a bool for its element. Give the array a count."
                    .to_owned(),
            ));
        }
    }

    Ok(Kind::Value {
        elem: lower_base(&ty.base),
        shape,
        optional: ty.optional,
    })
}

fn lower_base(base: &Base) -> Elem<'_> {
    match base {
        Base::Bool => Elem::Bool,
        Base::Str => Elem::Str,
        Base::Int(bits) => Elem::Int(*bits),
        Base::Uint(bits) => Elem::Uint(*bits),
        Base::Float(bits) => Elem::Float(*bits),
        Base::Named(name) => Elem::Named(name),
    }
}

fn lower_extent<'a>(
    def: &'a Def,
    field: &'a Field,
    controls: &[String],
    rows: &[Rows<'a>],
) -> Result<Extent<'a>, Error> {
    let err = |message: &str| Error::invalid(message).in_field(&field.name);

    let bits = match &field.kind {
        FieldKind::Typed(Type {
            base: Base::Uint(bits),
            dims,
            optional: false,
        }) if dims.is_empty() => *bits,
        _ => {
            return Err(err(
                "the field gives an array its length, and it is not an unsigned scalar.",
            ));
        }
    };

    // The names borrow from the definition, so the lowering outlives the map
    // `extent_fields` built.
    let controls: Vec<&'a str> = controls
        .iter()
        .filter_map(|name| def.field(name).map(|f| f.name.as_str()))
        .collect();

    let mut source = Source::Field;
    for name in &controls {
        let Some(FieldKind::Typed(ty)) = def.field(name).map(|f| &f.kind) else {
            continue;
        };
        if ty.optional {
            continue;
        }
        source = match (ty.dims.len(), rows.iter().find(|r| r.count == field.name)) {
            (1, Some(rows)) => Source::Rows(rows.field),
            (1, None) => Source::Len(name),
            _ => Source::Dim(name),
        };
        break;
    }

    Ok(Extent {
        bits,
        kept: source == Source::Field,
        controls,
        source,
    })
}

/// The largest value of an unsigned ICD count of `bits`, which is the
/// length limit of each array it gives a dimension.
pub fn extent_max(bits: u8) -> u64 {
    match bits {
        8 => u8::MAX as u64,
        16 => u16::MAX as u64,
        32 => u32::MAX as u64,
        _ => u64::MAX,
    }
}

/// `measurement_position` -> `MeasurementPosition`.
pub fn type_name(icd: &str) -> String {
    icd.to_upper_camel_case()
}

/// `measurement_position` + `reference_frame` ->
/// `MeasurementPositionReferenceFrame`.
///
/// The definition name qualifies the enum name. This agrees with the C
/// lowering, and keeps each enum name unique in a flat namespace.
pub fn enum_name(def: &Def, field: &Field) -> String {
    format!(
        "{}{}",
        type_name(&def.name),
        field.name.to_upper_camel_case()
    )
}

/// `TIME_GPS` -> `TimeGps`.
pub fn variant_name(icd: &str) -> String {
    icd.to_upper_camel_case()
}

/// The module name for a definition, e.g. `measurement_IMU` ->
/// `measurement_imu`.
pub fn module_name(icd: &str) -> String {
    icd.to_lowercase()
}
