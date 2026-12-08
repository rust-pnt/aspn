//! The `aspn::inspect` implementations, from the ICD model.
//!
//! Each struct gets its fields as a constant, a value for each field, and the
//! readings of `aspn_icd::readings`. The fields are the members of the Rust
//! type: an elided count has none, and parallel arrays are one list of rows.

use anyhow::{Context, Result, bail};
use aspn_icd::lowering::{Elem, Kind, Lowered, LoweredField, Member, Rows, Shape, row_name};
use aspn_icd::model::{Def, Icd};
use aspn_icd::readings::readings;
use proc_macro2::{Ident, Literal, TokenStream};
use quote::quote;

use crate::rust::{enum_ident, ident, type_ident, variant_ident};

/// The items for every definition, for inside the module of the types.
pub fn emit(icd: &Icd, lowered: &[Lowered<'_>]) -> Result<TokenStream> {
    let mut items = TokenStream::new();
    for def in lowered {
        for rows in &def.rows {
            items.extend(emit_row(def, rows));
        }
        items.extend(emit_def(def)?);
    }
    items.extend(emit_messages(icd));

    Ok(quote! {
        #[cfg(feature = "inspect")]
        const _: () = {
            use crate::inspect::{Element, Entries, Field, Inspect, Matrix, Reading, Value, Variant};

            #items
        };
    })
}

fn field_const(field: &aspn_icd::model::Field) -> TokenStream {
    let name = &field.name;
    let units = match &field.units {
        Some(units) => quote!(Some(#units)),
        None => quote!(None),
    };
    let description = field.description.trim();
    quote! {
        Field { name: #name, units: #units, description: #description }
    }
}

/// The items every struct has: the constant, `Inspect` and `Element`.
fn emit_impls(
    name: &Ident,
    fields: &[TokenStream],
    values: &[TokenStream],
    readings: Option<TokenStream>,
) -> TokenStream {
    let indices = (0..values.len()).map(Literal::usize_unsuffixed);
    quote! {
        impl #name {
            /// The fields, in the order of the type.
            pub const FIELDS: &'static [Field] = &[#(#fields),*];
        }

        impl Inspect for #name {
            fn fields(&self) -> &'static [Field] {
                Self::FIELDS
            }

            fn value(&self, index: usize) -> Option<Value<'_>> {
                Some(match index {
                    #(#indices => #values,)*
                    _ => return None,
                })
            }

            #readings

            fn entries(&self) -> Entries<'_> {
                Entries::new(self)
            }
        }

        impl Sealed for #name {}

        impl Element for #name {
            fn value(&self) -> Value<'_> {
                Value::Struct(self)
            }
        }
    }
}

fn emit_def(lowered: &Lowered<'_>) -> Result<TokenStream> {
    let def = lowered.def;
    let mut fields = Vec::new();
    let mut values = Vec::new();
    let mut names = Vec::new();

    for member in lowered.members() {
        match member {
            Member::Field(f) => {
                let id = ident(f.name());
                fields.push(field_const(f.field));
                values.push(value_of(f, quote!(self.#id)));
                names.push(f.name());
            }
            Member::Rows(rows) => {
                let id = ident(rows.field);
                let name = rows.field;
                let description = format!("One row for each of the `{}` elements.", rows.count);
                fields.push(quote! {
                    Field { name: #name, units: None, description: #description }
                });
                values.push(quote!(Value::List(&self.#id)));
                names.push(rows.field);
            }
        }
    }

    let readings = emit_readings(def, &names)?;
    Ok(emit_impls(
        &type_ident(&def.name),
        &fields,
        &values,
        readings,
    ))
}

/// One row of parallel arrays. Each column is a field of the row.
fn emit_row(lowered: &Lowered<'_>, rows: &Rows<'_>) -> TokenStream {
    let def = lowered.def;
    let mut fields = Vec::new();
    let mut values = Vec::new();

    for column in rows.members.iter().filter_map(|m| lowered.field(m)) {
        let Kind::Value { elem, .. } = &column.kind else {
            continue;
        };
        let id = ident(column.name());
        fields.push(field_const(column.field));
        values.push(scalar(elem, &quote!(self.#id), &quote!(&self.#id)));
    }

    emit_impls(&ident(&row_name(def, rows)), &fields, &values, None)
}

/// The value of the field `place`, for example `self.term1`.
fn value_of(f: &LoweredField<'_>, place: TokenStream) -> TokenStream {
    let (elem, shape, optional) = match &f.kind {
        // A count that the type keeps.
        Kind::Extent(e) => return scalar(&Elem::Uint(e.bits), &place, &quote!(&#place)),
        Kind::Value {
            elem,
            shape,
            optional,
        } => (elem, shape, *optional),
    };

    let present = |value: TokenStream, reference: TokenStream| match shape {
        Shape::Scalar => scalar(elem, &value, &reference),
        Shape::Fixed(_) | Shape::Dyn(_) => quote!(Value::List(#reference)),
        Shape::FixedSquare(_) | Shape::DynSquare(_) => {
            quote!(Value::Matrix(Matrix::from(#reference)))
        }
    };

    if optional {
        let value = present(quote!(*x), quote!(x));
        quote! {
            match &#place {
                Some(x) => #value,
                None => Value::Absent,
            }
        }
    } else {
        present(place.clone(), quote!(&#place))
    }
}

/// The value of one element, from the element or from a reference to it.
fn scalar(elem: &Elem<'_>, value: &TokenStream, reference: &TokenStream) -> TokenStream {
    match elem {
        Elem::Bool => quote!(Value::Bool(#value)),
        Elem::Str => quote!(Value::Text(#reference)),
        Elem::Int(64) => quote!(Value::Int(#value)),
        Elem::Int(_) => quote!(Value::Int(i64::from(#value))),
        Elem::Uint(64) => quote!(Value::Uint(#value)),
        Elem::Uint(_) => quote!(Value::Uint(u64::from(#value))),
        Elem::Float(64) => quote!(Value::Float(#value)),
        Elem::Float(_) => quote!(Value::Float(f64::from(#value))),
        Elem::Named(_) => quote!(Value::Struct(#reference)),
        Elem::Enum { .. } => quote!(Value::Enum(Variant::of(#value))),
    }
}

/// `Inspect::readings`, for a definition where an enum gives fields a unit.
fn emit_readings(def: &Def, names: &[&str]) -> Result<Option<TokenStream>> {
    let table = readings(def);
    if table.is_empty() {
        return Ok(None);
    }

    for term in table.iter().flat_map(|r| r.terms) {
        if !names.contains(&term.field) {
            bail!(
                "{}: a reading is for `{}`, and the type has no such field",
                def.name,
                term.field
            );
        }
    }

    // One arm for each field and each variant that defines it.
    let mut arms = Vec::new();
    for (index, name) in names.iter().enumerate() {
        for reading in table {
            let terms: Vec<TokenStream> = reading
                .terms
                .iter()
                .filter(|t| t.field == *name)
                .map(|t| {
                    let index = match t.index {
                        Some(i) => quote!(Some(#i)),
                        None => quote!(None),
                    };
                    let (name, units) = (t.name, t.units);
                    quote!(Reading { index: #index, name: #name, units: #units })
                })
                .collect();
            if terms.is_empty() {
                continue;
            }

            let discriminant = def
                .fields
                .iter()
                .find(|f| f.name == reading.discriminant)
                .with_context(|| format!("{} has no {}", def.name, reading.discriminant))?;
            let field = ident(reading.discriminant);
            let ty = enum_ident(def, discriminant);
            let variant = variant_ident(reading.variant);
            let index = Literal::usize_unsuffixed(index);
            arms.push(quote! {
                #index if self.#field == #ty::#variant => &[#(#terms),*],
            });
        }
    }

    Ok(Some(quote! {
        fn readings(&self, index: usize) -> &'static [Reading] {
            match index {
                #(#arms)*
                _ => &[],
            }
        }
    }))
}

/// `Inspect` for the message enum, and the schema of each message type.
fn emit_messages(icd: &Icd) -> TokenStream {
    let messages = icd.messages();
    let names: Vec<Ident> = messages.iter().map(|d| type_ident(&d.name)).collect();
    let descriptions = messages.iter().map(|d| d.description.trim());

    quote! {
        impl Inspect for Message {
            fn fields(&self) -> &'static [Field] {
                match self {
                    #(Self::#names(m) => m.fields(),)*
                }
            }

            fn value(&self, index: usize) -> Option<Value<'_>> {
                match self {
                    #(Self::#names(m) => Inspect::value(m, index),)*
                }
            }

            fn readings(&self, index: usize) -> &'static [Reading] {
                match self {
                    #(Self::#names(m) => m.readings(index),)*
                }
            }

            fn entries(&self) -> Entries<'_> {
                Entries::new(self)
            }
        }

        impl Sealed for Message {}

        impl MessageType {
            /// The ICD description of the message.
            pub const fn description(self) -> &'static str {
                match self {
                    #(Self::#names => #descriptions,)*
                }
            }

            /// The fields of the message, in the order of the type.
            pub const fn fields(self) -> &'static [Field] {
                match self {
                    #(Self::#names => #names::FIELDS,)*
                }
            }
        }
    }
}
