//! The `aspn-lcm` codec, from the ICD model.
//!
//! Each definition gets its fingerprint and a `Body`: one call into the
//! crate's `wire` module for each ICD field, in ICD order. The wire has count
//! fields the canonical types do not, and the body writes each from the
//! length of an array and reads it back as the length of every array it
//! controls.

use anyhow::{Result, bail};
use aspn_icd::lowering::{
    self, Elem, Extent, Kind, Lowered, LoweredField, Member, Shape, Source, enum_name, row_name,
};
use aspn_icd::model::{Def, Icd};
use proc_macro2::{Ident, Literal, TokenStream};
use quote::{format_ident, quote};

use crate::lcm;
use crate::rust::{count_as_len, elem_ty, ident, type_ident};

pub fn emit(icd: &Icd) -> Result<TokenStream> {
    let structs = lcm::lower_all(icd.defs())?;
    let fingerprint = |def: &Def| -> Result<TokenStream> {
        let value = lcm::fingerprint(&structs, &def.name)?;
        Ok(format!("{value:#018x}")
            .parse()
            .expect("a hex literal is a token"))
    };

    let mut items = quote! {
        use aspn::*;

        use crate::payload::Payload;
        use crate::wire::{self, Body, Cursor, Sink, Wire};
        use crate::{Codec, DecodeError, EncodeError, Fingerprint};
    };

    for def in icd.defs() {
        let lowered = lowering::lower(def)?;
        items.extend(emit_def(&lowered, fingerprint(def)?)?);
    }

    let messages = icd.messages();
    let names: Vec<Ident> = messages.iter().map(|d| type_ident(&d.name)).collect();
    let fingerprints = messages
        .iter()
        .map(|d| fingerprint(d))
        .collect::<Result<Vec<_>>>()?;

    items.extend(quote! {
        /// The fingerprint a message of this type encodes with.
        pub const fn fingerprint_of(message_type: MessageType) -> u64 {
            match message_type {
                #(MessageType::#names => #fingerprints,)*
            }
        }

        /// The type of the message a payload with this fingerprint has.
        pub const fn message_type_of(fingerprint: u64) -> Option<MessageType> {
            Some(match fingerprint {
                #(#fingerprints => MessageType::#names,)*
                _ => return None,
            })
        }

        // A `Message` has the fingerprint of the message inside it, and a
        // payload decodes to the variant its fingerprint gives.
        impl Payload for Message {
            fn check(&self) -> Result<(), ValidationError> {
                self.validate()
            }

            fn write<S: Sink>(&self, out: &mut S) -> Result<(), EncodeError> {
                match self {
                    #(Self::#names(m) => m.write(out),)*
                }
            }

            fn read(cur: &mut Cursor<'_>) -> Result<Self, DecodeError> {
                Ok(match cur.fingerprint()? {
                    #(#fingerprints => Self::#names(Body::get_body(cur)?),)*
                    other => return Err(DecodeError::UnknownFingerprint(other)),
                })
            }
        }

        impl Codec for Message {}
    });
    Ok(items)
}

/// The local with a count as a length while a body is read or written.
fn len_ident(count: &str) -> Ident {
    format_ident!("{}_len", count)
}

fn count_ty(extent: &Extent<'_>) -> Ident {
    format_ident!("u{}", extent.bits)
}

fn emit_def(lowered: &Lowered<'_>, fingerprint: TokenStream) -> Result<TokenStream> {
    let def = lowered.def;
    let name = type_ident(&def.name);
    let mut put = TokenStream::new();
    let mut get = TokenStream::new();
    for f in &lowered.fields {
        put.extend(put_field(lowered, f)?);
        get.extend(get_field(lowered, f)?);
    }
    let constructed = lowered.members().map(|member| match member {
        Member::Field(f) => {
            let id = ident(f.name());
            quote!(#id)
        }
        // Each column was read into a `Vec` of its own. One row takes one
        // element of each.
        Member::Rows(rows) => {
            let field = ident(rows.field);
            let ty = ident(&row_name(def, rows));
            let columns: Vec<Ident> = rows.members.iter().map(|m| ident(m)).collect();
            quote! {
                #field: {
                    #(let mut #columns = #columns.into_iter();)*
                    core::iter::from_fn(|| Some(#ty { #(#columns: #columns.next()?),* })).collect()
                }
            }
        }
    });

    // A local has the name of its ICD field, and some are not snake case.
    let allow = def
        .fields
        .iter()
        .any(|f| f.name.chars().any(|c| c.is_ascii_uppercase()))
        .then(|| quote! { #[allow(non_snake_case)] });

    let min_len = lowered.fields.iter().filter_map(|f| min_len(lowered, f));

    Ok(quote! {
        impl Fingerprint for #name {
            const FINGERPRINT: u64 = #fingerprint;
        }

        impl Codec for #name {}

        impl Body for #name {
            // The leading `icd_<name>` byte, then each field.
            const MIN_BODY_LEN: usize = 1 #(+ #min_len)*;

            fn put_body<S: Sink>(&self, out: &mut S) -> Result<(), EncodeError> {
                wire::put_tag(out)?;
                #put
                Ok(())
            }

            #allow
            fn get_body(cur: &mut Cursor<'_>) -> Result<Self, DecodeError> {
                wire::get_tag(cur, Self::ICD_NAME)?;
                #get
                Ok(Self { #(#constructed),* })
            }
        }
    })
}

/// The fewest bytes a field has on the wire. An array with a count has none.
fn min_len(lowered: &Lowered<'_>, f: &LoweredField<'_>) -> Option<TokenStream> {
    Some(match &f.kind {
        Kind::Extent(extent) => {
            let ty = count_ty(extent);
            quote!(<#ty as Wire>::MIN_LEN)
        }
        Kind::Value { elem, shape, .. } => {
            let each = match elem {
                Elem::Enum { .. } => quote!(1),
                Elem::Str => quote!(<alloc::string::String as Wire>::MIN_LEN),
                _ => {
                    let ty = elem_ty(lowered.def, f.field, elem);
                    quote!(<#ty as Wire>::MIN_LEN)
                }
            };
            match shape {
                Shape::Scalar => each,
                Shape::Fixed(n) => {
                    let n = Literal::usize_unsuffixed(*n);
                    quote!(#n * #each)
                }
                Shape::FixedSquare(n) => {
                    let n = Literal::usize_unsuffixed(n * n);
                    quote!(#n * #each)
                }
                Shape::Dyn(_) | Shape::DynSquare(_) => return None,
            }
        }
    })
}

/// Whether the array goes on the wire as LCM `byte`, one for each `uint8`.
/// An `int8` in a `byte` has the bytes of an `int8_t`.
fn is_octets(lowered: &Lowered<'_>, f: &LoweredField<'_>, elem: &Elem<'_>) -> bool {
    matches!(elem, Elem::Uint(8)) && lcm::is_bytes(lowered.def, f.name())
}

/// Only a float has a missing value on the wire.
fn float_only(lowered: &Lowered<'_>, f: &LoweredField<'_>, elem: &Elem<'_>) -> Result<()> {
    if matches!(elem, Elem::Float(_)) {
        return Ok(());
    }
    bail!(
        "{}.{}: the field is optional and not a float. LCM shows a missing value as NaN.",
        lowered.def.name,
        f.name()
    )
}

fn put_field(lowered: &Lowered<'_>, f: &LoweredField<'_>) -> Result<TokenStream> {
    let field = f.name();
    let id = ident(field);

    Ok(match &f.kind {
        Kind::Extent(extent) => {
            let len = len_ident(field);
            let ty = count_ty(extent);
            let (binding, write) = match extent.source {
                Source::Rows(rows) => {
                    let rows = ident(rows);
                    (quote!(self.#rows.len()), None)
                }
                Source::Len(array) => {
                    let array = ident(array);
                    (quote!(self.#array.len()), None)
                }
                Source::Dim(matrix) => {
                    let matrix = ident(matrix);
                    (quote!(self.#matrix.dim()), None)
                }
                // The validation bounds a kept count by the arrays present.
                Source::Field => (
                    count_as_len(extent.bits, quote!(self.#id)),
                    Some(quote! { Wire::put(&self.#id, out, Self::ICD_NAME, #field)?; }),
                ),
            };
            let write = write.unwrap_or_else(|| {
                quote! { wire::put_count::<#ty, _>(#len, out, Self::ICD_NAME, #field)?; }
            });
            quote! {
                let #len = #binding;
                #write
            }
        }
        Kind::Value {
            elem,
            shape,
            optional,
        } => {
            if *optional {
                float_only(lowered, f, elem)?;
            }
            let value = quote!(self.#id);
            match (shape, optional) {
                (Shape::Scalar, false) => match elem {
                    Elem::Enum { .. } => {
                        quote! { wire::put_enum(#value.ordinal(), out)?; }
                    }
                    _ => quote! { Wire::put(&#value, out, Self::ICD_NAME, #field)?; },
                },
                (Shape::Scalar, true) => {
                    quote! { wire::put_opt(#value, out, Self::ICD_NAME, #field)?; }
                }
                (Shape::Fixed(_), false) => {
                    quote! { wire::put_each(&#value, out, Self::ICD_NAME, #field)?; }
                }
                (Shape::Fixed(_), true) => {
                    quote! { wire::put_opt_array(&#value, out, Self::ICD_NAME, #field)?; }
                }
                (Shape::FixedSquare(_), false) => {
                    quote! { wire::put_each(#value.as_flattened(), out, Self::ICD_NAME, #field)?; }
                }
                (Shape::FixedSquare(_), true) => {
                    quote! { wire::put_opt_square(&#value, out, Self::ICD_NAME, #field)?; }
                }
                (Shape::Dyn(_), false) if is_octets(lowered, f, elem) => {
                    quote! { wire::put_bytes(&#value, out)?; }
                }
                (Shape::Dyn(_), false) => match lowered.rows_of(field) {
                    Some(rows) => {
                        let rows = ident(rows.field);
                        quote! {
                            wire::put_column(&self.#rows, |row| &row.#id, out, Self::ICD_NAME, #field)?;
                        }
                    }
                    None => quote! { wire::put_each(&#value, out, Self::ICD_NAME, #field)?; },
                },
                (Shape::Dyn(count), true) => {
                    let len = len_ident(count);
                    quote! { wire::put_opt_slice(&#value, #len, out, Self::ICD_NAME, #field)?; }
                }
                (Shape::DynSquare(_), false) => {
                    quote! { wire::put_each(#value.as_slice(), out, Self::ICD_NAME, #field)?; }
                }
                (Shape::DynSquare(count), true) => {
                    let len = len_ident(count);
                    quote! { wire::put_opt_matrix(&#value, #len, out, Self::ICD_NAME, #field)?; }
                }
            }
        }
    })
}

fn get_field(lowered: &Lowered<'_>, f: &LoweredField<'_>) -> Result<TokenStream> {
    let field = f.name();
    let id = ident(field);

    Ok(match &f.kind {
        Kind::Extent(extent) => {
            let len = len_ident(field);
            let ty = count_ty(extent);
            // A kept count is a field of the value. An elided one is only a
            // length.
            let count = if extent.kept { quote!(#id) } else { quote!(_) };
            quote! {
                let (#count, #len) = wire::get_count::<#ty>(cur, Self::ICD_NAME, #field)?;
            }
        }
        Kind::Value {
            elem,
            shape,
            optional,
        } => {
            if *optional {
                float_only(lowered, f, elem)?;
            }
            let read = match (shape, optional) {
                (Shape::Scalar, false) => match elem {
                    Elem::Enum { .. } => {
                        let enum_id = ident(&enum_name(lowered.def, f.field));
                        quote!(wire::get_enum(cur, Self::ICD_NAME, #field, #enum_id::from_ordinal))
                    }
                    _ => quote!(Wire::get(cur, Self::ICD_NAME, #field)),
                },
                (Shape::Scalar, true) => quote!(wire::get_opt(cur, Self::ICD_NAME, #field)),
                (Shape::Fixed(_), false) => quote!(wire::get_array(cur, Self::ICD_NAME, #field)),
                (Shape::Fixed(_), true) => quote!(wire::get_opt_array(cur, Self::ICD_NAME, #field)),
                (Shape::FixedSquare(_), false) => {
                    quote!(wire::get_square(cur, Self::ICD_NAME, #field))
                }
                (Shape::FixedSquare(_), true) => {
                    quote!(wire::get_opt_square(cur, Self::ICD_NAME, #field))
                }
                (Shape::Dyn(count), false) if is_octets(lowered, f, elem) => {
                    let len = len_ident(count);
                    quote!(wire::get_bytes(cur, #len))
                }
                (Shape::Dyn(count), optional) => {
                    let len = len_ident(count);
                    let call = if *optional {
                        quote!(get_opt_slice)
                    } else if lowered.rows_of(field).is_some() {
                        quote!(get_each)
                    } else {
                        quote!(get_slice)
                    };
                    quote!(wire::#call(cur, #len, Self::ICD_NAME, #field))
                }
                (Shape::DynSquare(count), optional) => {
                    let len = len_ident(count);
                    let call = if *optional {
                        quote!(get_opt_matrix)
                    } else {
                        quote!(get_matrix)
                    };
                    quote!(wire::#call(cur, #len, Self::ICD_NAME, #field))
                }
            };
            quote! {
                let #id = #read?;
            }
        }
    })
}
