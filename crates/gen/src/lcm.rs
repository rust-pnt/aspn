//! The LCM struct of each ICD definition, and its `lcm-gen` type fingerprint.
//!
//! The lowering is the one of the `aspn23_lcm` schemas of
//! [is4s/aspn-generated](https://github.com/is4s/aspn-generated). The
//! fingerprint is `lcm_struct_hash` of `lcm-proj/lcm`, with the recursion
//! `emit_c.c` emits. `tests/fingerprints.rs` compares all 65 with the
//! fingerprints of those schemas.

use std::collections::BTreeMap;

use anyhow::{Result, bail};

use aspn_icd::model::{Base, Def, Dim, FieldKind, Type};

#[derive(Debug, Clone)]
pub struct LcmStruct {
    /// The ICD name, which is also the LCM struct name.
    pub name: String,
    pub fields: Vec<LcmField>,
}

#[derive(Debug, Clone)]
pub struct LcmField {
    pub name: String,
    pub ty: LcmType,
    /// Outermost dimension first. Empty for scalars.
    pub dims: Vec<LcmDim>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LcmType {
    Int8,
    Int16,
    Int32,
    Int64,
    Float,
    Double,
    Boolean,
    Str,
    /// One byte with no sign.
    Byte,
    /// A nested LCM struct, by ICD name.
    Struct(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LcmDim {
    /// A literal extent. `LCM_CONST`.
    Const(usize),
    /// A sibling field with the extent. `LCM_VAR`.
    Var(String),
}

impl LcmType {
    /// The LCM type name, that `lcm_struct_hash` uses. `None` for a compound
    /// type, because the hash does not contain its name.
    pub fn primitive_name(&self) -> Option<&'static str> {
        Some(match self {
            Self::Int8 => "int8_t",
            Self::Int16 => "int16_t",
            Self::Int32 => "int32_t",
            Self::Int64 => "int64_t",
            Self::Float => "float",
            Self::Double => "double",
            Self::Boolean => "boolean",
            Self::Str => "string",
            Self::Byte => "byte",
            Self::Struct(_) => return None,
        })
    }
}

/// The LCM type of an ICD scalar.
///
/// LCM has no unsigned types, so an unsigned goes in the next signed width,
/// and `uint64` in `int64_t`.
fn lower_base(base: &Base) -> Result<LcmType> {
    Ok(match base {
        Base::Bool => LcmType::Boolean,
        Base::Str => LcmType::Str,
        Base::Float(32) => LcmType::Float,
        Base::Float(64) => LcmType::Double,
        Base::Int(8) => LcmType::Int8,
        Base::Int(16) => LcmType::Int16,
        Base::Int(32) => LcmType::Int32,
        Base::Int(64) => LcmType::Int64,
        Base::Uint(8) => LcmType::Int16,
        Base::Uint(16) => LcmType::Int32,
        Base::Uint(32) => LcmType::Int64,
        Base::Uint(64) => LcmType::Int64,
        Base::Named(n) => LcmType::Struct(n.clone()),
        other => bail!("no LCM lowering for base type `{other}`"),
    })
}

/// The arrays of raw data. The `aspn23_lcm` schemas give each the LCM `byte`,
/// where every other `uint8` is an `int16_t` and every other `int8` an
/// `int8_t`. The ICD has no mark for them.
const BYTES: &[(&str, &str)] = &[
    ("measurement_image", "image_data"),
    ("measurement_satnav_subframe", "data_vector"),
    ("type_image_feature", "descriptor"),
];

/// Whether the `aspn23_lcm` schemas give the field the LCM `byte`.
pub fn is_bytes(def: &Def, field: &str) -> bool {
    BYTES.contains(&(def.name.as_str(), field))
}

/// Every [`BYTES`] entry is an array of 8-bit integers with a count.
fn check_bytes(defs: &[Def]) -> Result<()> {
    for (def_name, field_name) in BYTES {
        let field = defs
            .iter()
            .find(|d| d.name == *def_name)
            .and_then(|d| d.field(field_name));
        let is_octets = matches!(
            field.map(|f| &f.kind),
            Some(FieldKind::Typed(Type {
                base: Base::Int(8) | Base::Uint(8),
                dims,
                optional: false,
            })) if matches!(dims.as_slice(), [Dim::Field(_)])
        );
        if !is_octets {
            bail!(
                "{def_name}.{field_name}: the LCM `byte` table has the field, and the ICD has \
                 no array of 8-bit integers of that name"
            );
        }
    }
    Ok(())
}

/// The LCM lowering lowercases a field name: `IMU_type` becomes `imu_type`, `K`
/// becomes `k`. A field name goes into the type fingerprint, so this changes
/// the wire format.
///
/// A struct name is not lowercased: the tag field of `measurement_IMU` is
/// `icd_measurement_IMU`.
fn lower_name(icd_name: &str) -> String {
    icd_name.to_lowercase()
}

fn lower_dims(ty: &Type) -> Vec<LcmDim> {
    ty.dims
        .iter()
        .map(|d| match d {
            Dim::Fixed(n) => LcmDim::Const(*n),
            Dim::Field(f) => LcmDim::Var(lower_name(f)),
        })
        .collect()
}

pub fn lower(def: &Def) -> Result<LcmStruct> {
    // The leading `icd_<name>` byte, always zero. It gives two ICD types of
    // one structure different fingerprints.
    let mut fields = vec![LcmField {
        name: format!("icd_{}", def.name),
        ty: LcmType::Int8,
        dims: Vec::new(),
    }];

    for field in &def.fields {
        let (ty, dims) = match &field.kind {
            // An enum goes on the wire as its ordinal in a signed byte.
            FieldKind::Enum { .. } => (LcmType::Int8, Vec::new()),
            FieldKind::Typed(ty) if is_bytes(def, &field.name) => (LcmType::Byte, lower_dims(ty)),
            FieldKind::Typed(ty) => (lower_base(&ty.base)?, lower_dims(ty)),
        };

        fields.push(LcmField {
            name: lower_name(&field.name),
            ty,
            dims,
        });
    }

    Ok(LcmStruct {
        name: def.name.clone(),
        fields,
    })
}

pub fn lower_all(defs: &[Def]) -> Result<BTreeMap<String, LcmStruct>> {
    check_bytes(defs)?;
    defs.iter()
        .map(|d| Ok((d.name.clone(), lower(d)?)))
        .collect()
}

/// One step of the lcm-gen hash: `v = ((v << 8) ^ (v >> 55)) + c`. The right
/// shift is arithmetic, the same as C's `int64_t`, and `c` is a C `char`,
/// which `lcm-gen` builds with a sign.
const fn hash_update(v: i64, c: u8) -> i64 {
    (v.wrapping_shl(8) ^ (v >> 55)).wrapping_add(c as i8 as i64)
}

fn hash_string(mut v: i64, s: &str) -> i64 {
    v = hash_update(v, s.len() as u8);
    for b in s.as_bytes() {
        v = hash_update(v, *b);
    }
    v
}

/// The struct's own hash, on member names, primitive type names and
/// dimensionality, as `lcm_struct_hash` in `lcmgen/lcmgen.c`.
///
/// The hash does not contain the struct's own name or the type name of a
/// compound member. The recursion folds the compound contents in.
pub fn base_hash(s: &LcmStruct) -> i64 {
    let mut v: i64 = 0x1234_5678;

    for field in &s.fields {
        v = hash_string(v, &field.name);

        if let Some(primitive) = field.ty.primitive_name() {
            v = hash_string(v, primitive);
        }

        v = hash_update(v, field.dims.len() as u8);
        for dim in &field.dims {
            let (mode, size) = match dim {
                // `typedef enum { LCM_CONST, LCM_VAR }`: 0 and 1.
                LcmDim::Const(n) => (0u8, n.to_string()),
                LcmDim::Var(f) => (1u8, f.clone()),
            };
            v = hash_update(v, mode);
            v = hash_string(v, &size);
        }
    }

    v
}

/// The wire fingerprint: the base hash, with one recursive term for each member
/// occurrence, and a rotate left by one bit.
///
/// A primitive member contributes zero, and an array of structs contributes its
/// element type one time. ASPN's type graph is acyclic, so this function gives
/// an error on a cycle where lcm-gen has a cycle guard.
pub fn fingerprint(structs: &BTreeMap<String, LcmStruct>, name: &str) -> Result<u64> {
    fn recurse(
        structs: &BTreeMap<String, LcmStruct>,
        name: &str,
        chain: &mut Vec<String>,
    ) -> Result<i64> {
        if chain.iter().any(|c| c == name) {
            bail!("cyclic ICD type reference through `{name}`");
        }
        let Some(s) = structs.get(name) else {
            bail!("no LCM lowering for `{name}`");
        };

        chain.push(name.to_owned());
        let mut hash = base_hash(s);
        for field in &s.fields {
            if let LcmType::Struct(child) = &field.ty {
                hash = hash.wrapping_add(recurse(structs, child, chain)?);
            }
        }
        chain.pop();

        Ok(((hash as u64).rotate_left(1)) as i64)
    }

    Ok(recurse(structs, name, &mut Vec::new())? as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsigned_types_widen_to_the_next_signed_width() {
        assert_eq!(lower_base(&Base::Uint(8)).unwrap(), LcmType::Int16);
        assert_eq!(lower_base(&Base::Uint(16)).unwrap(), LcmType::Int32);
        assert_eq!(lower_base(&Base::Uint(32)).unwrap(), LcmType::Int64);
        // No wider type is available, and a large value does not survive here.
        assert_eq!(lower_base(&Base::Uint(64)).unwrap(), LcmType::Int64);
    }

    /// Compare the hash primitives against C results calculated by hand.
    #[test]
    fn hash_update_matches_the_c_expression() {
        assert_eq!(hash_update(0, b'a'), 0x61);
        assert_eq!(hash_update(0x1234_5678, b'x'), 0x0012_3456_7878);
        // A byte above 127 is a negative `char`.
        assert_eq!(hash_update(0, 0xFF), -1);
    }
}
