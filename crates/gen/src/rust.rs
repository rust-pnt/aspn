//! The `aspn` types, from the ICD model.
//!
//! - `T?` is `Option<T>`.
//! - `T[3]` is `[T; 3]`, and `T[3, 3]` is `[[T; 3]; 3]`.
//! - `T[n]`, with `n` a sibling count, is `Box<[T]>`. `T[n, n]` is
//!   `SquareMatrix<T>`.
//! - A count has no field where a mandatory array's length is the count.
//! - An enum has an `Unrecognized` variant for the ordinals the ICD reserves
//!   and does not define.
//! - A field has its ICD name. A struct with a name that is not snake case
//!   has `#[allow(non_snake_case)]`.

use std::collections::BTreeSet;

use anyhow::{Result, bail};
use aspn_icd::lowering::{
    self, Elem, Extent, Kind, Lowered, LoweredField, Member, Rows, Shape, enum_name, row_name,
    type_name, variant_name,
};
use aspn_icd::model::{Category, Def, Field, Icd, Variant};
use aspn_icd::rules::{self, Rule};
use proc_macro2::{Ident, Literal, TokenStream};
use quote::{format_ident, quote};

/// The variant for an ordinal the ICD reserves and does not define. The ICD
/// uses `UNKNOWN` for variants with a different meaning.
pub const CATCH_ALL: &str = "Unrecognized";

pub fn emit(icd: &Icd, commit: &str) -> Result<TokenStream> {
    let lowered = icd
        .defs()
        .iter()
        .map(lowering::lower)
        .collect::<Result<Vec<_>, _>>()?;
    let copy = closed_under(&lowered, |f, set| match &f.kind {
        Kind::Extent(_) => true,
        Kind::Value { elem, shape, .. } => {
            !matches!(shape, Shape::Dyn(_) | Shape::DynSquare(_))
                && match elem {
                    Elem::Str => false,
                    Elem::Named(name) => set.contains(*name),
                    _ => true,
                }
        }
    });
    let floatless = closed_under(&lowered, |f, set| match &f.kind {
        Kind::Extent(_) => true,
        Kind::Value { elem, .. } => match elem {
            Elem::Float(_) => false,
            Elem::Named(name) => set.contains(*name),
            _ => true,
        },
    });

    // An experimental definition can change inside one ICD revision, and a
    // major version of `aspn` is one revision.
    if let Some(def) = icd.defs().iter().find(|d| d.experimental) {
        bail!(
            "{}: the definition is experimental in the ICD, and `aspn` has no mark for one",
            def.name
        );
    }

    // `Message::time_of_validity` gives the timestamp by value.
    if !copy.contains("type_timestamp") {
        bail!("type_timestamp is not Copy, and Message::time_of_validity gives it by value");
    }

    let mut items = quote! {
        use alloc::boxed::Box;
        use alloc::string::String;
        use core::fmt;

        use crate::ordinal::Sealed;
        use crate::{
            AspnMessage, Category, IcdDefinition, IcdEnum, SquareMatrix, UnknownOrdinal,
            UnreservedOrdinal, Validate, ValidationError, WithErrorModel, WithIntegrity,
        };
    };

    let version = icd.version();
    let version_doc = doc("The `version` every definition of the ICD gives.");
    let commit_doc = doc("The commit of the ICD repository the types were generated from.");
    items.extend(quote! {
        #version_doc
        pub const ICD_VERSION: &str = #version;
        #commit_doc
        pub const ICD_COMMIT: &str = #commit;
    });

    for def in &lowered {
        items.extend(emit_def(def, &copy, &floatless)?);
    }
    items.extend(emit_messages(icd));
    items.extend(crate::inspect::emit(icd, &lowered)?);
    items.extend(crate::arbitrary::emit(&lowered));
    Ok(items)
}

/// The definitions every field of which passes `keeps`, where a field of a
/// named type passes if that type is in the set. A greatest fixpoint: the set
/// starts full and loses a definition until none is left to lose.
fn closed_under<'a>(
    lowered: &'a [Lowered<'a>],
    keeps: impl Fn(&LoweredField<'a>, &BTreeSet<&'a str>) -> bool,
) -> BTreeSet<&'a str> {
    let mut set: BTreeSet<&str> = lowered.iter().map(|l| l.def.name.as_str()).collect();
    loop {
        let lost: Vec<&str> = lowered
            .iter()
            .filter(|l| set.contains(l.def.name.as_str()))
            .filter(|l| !l.fields.iter().all(|f| keeps(f, &set)))
            .map(|l| l.def.name.as_str())
            .collect();
        if lost.is_empty() {
            return set;
        }
        for name in lost {
            set.remove(name);
        }
    }
}

fn is_snake(s: &str) -> bool {
    s.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub(crate) fn ident(name: &str) -> Ident {
    format_ident!("{}", name)
}

pub(crate) fn type_ident(icd: &str) -> Ident {
    ident(&type_name(icd))
}

pub(crate) fn enum_ident(def: &Def, field: &Field) -> Ident {
    ident(&enum_name(def, field))
}

pub(crate) fn variant_ident(icd: &str) -> Ident {
    ident(&variant_name(icd))
}

fn int_ty(prefix: char, bits: u8) -> TokenStream {
    let id = format_ident!("{}{}", prefix, bits);
    quote!(#id)
}

pub(crate) fn elem_ty(def: &Def, field: &Field, elem: &Elem<'_>) -> TokenStream {
    match elem {
        Elem::Bool => quote!(bool),
        Elem::Str => quote!(String),
        Elem::Int(bits) => int_ty('i', *bits),
        Elem::Uint(bits) => int_ty('u', *bits),
        Elem::Float(bits) => int_ty('f', *bits),
        Elem::Named(name) => {
            let id = type_ident(name);
            quote!(#id)
        }
        Elem::Enum { .. } => {
            let id = ident(&enum_name(def, field));
            quote!(#id)
        }
    }
}

pub(crate) fn field_ty(def: &Def, f: &LoweredField<'_>) -> TokenStream {
    match &f.kind {
        Kind::Extent(extent) => int_ty('u', extent.bits),
        Kind::Value {
            elem,
            shape,
            optional,
        } => {
            let elem = elem_ty(def, f.field, elem);
            let shaped = match shape {
                Shape::Scalar => elem,
                Shape::Fixed(n) => {
                    let n = Literal::usize_unsuffixed(*n);
                    quote!([#elem; #n])
                }
                Shape::FixedSquare(n) => {
                    let n = Literal::usize_unsuffixed(*n);
                    quote!([[#elem; #n]; #n])
                }
                Shape::Dyn(_) => quote!(Box<[#elem]>),
                Shape::DynSquare(_) => quote!(SquareMatrix<#elem>),
            };
            if *optional {
                quote!(Option<#shaped>)
            } else {
                shaped
            }
        }
    }
}

/// The target line length for a generated doc comment, past the `/// `.
const DOC_WIDTH: usize = 92;

/// Doc lines as `#[doc]` attributes. An empty line is a paragraph break.
fn doc_attrs(lines: &[String]) -> TokenStream {
    let mut ts = TokenStream::new();
    for line in lines {
        let content = if line.is_empty() {
            String::new()
        } else {
            format!(" {line}")
        };
        ts.extend(quote! { #[doc = #content] });
    }
    ts
}

/// Doc text the generator writes. `\n` breaks a line.
pub(crate) fn doc(text: &str) -> TokenStream {
    let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    doc_attrs(&lines)
}

/// ICD prose as doc attributes, wrapped, with a units line where the field
/// has units.
///
/// ICD prose has two things rustdoc reads as markup: `[...]` citations, which
/// it reads as links, and bare URLs.
fn icd_doc(text: &str, units: Option<&str>) -> TokenStream {
    let mut lines: Vec<String> = Vec::new();
    for (i, para) in text.split("\n\n").enumerate() {
        if i > 0 {
            lines.push(String::new());
        }
        wrap_para(para, &mut lines);
    }
    if let Some(u) = units {
        lines.push(String::new());
        lines.push(format!("ICD units: `{u}`"));
    }
    doc_attrs(&lines)
}

fn wrap_para(para: &str, out: &mut Vec<String>) {
    let escaped = para.replace('[', "\\[").replace(']', "\\]");
    let mut line = String::new();
    for word in escaped.split_whitespace() {
        let word = linkify(word);
        // A word longer than the line goes on a line of its own.
        if !line.is_empty() && line.len() + 1 + word.len() > DOC_WIDTH {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    if !line.is_empty() {
        out.push(line);
    }
}

/// Put angle brackets around a bare URL, which rustdoc warns about. The ICD
/// writes a URL inside brackets or with a full stop after it, and those stay
/// outside.
fn linkify(word: &str) -> String {
    let Some(start) = word.find("http://").or_else(|| word.find("https://")) else {
        return word.to_owned();
    };
    let (before, rest) = word.split_at(start);
    let end = rest.trim_end_matches(['.', ',', ';', ':', ')']).len();
    format!("{before}<{}>{}", &rest[..end], &rest[end..])
}

fn emit_def(
    lowered: &Lowered<'_>,
    copy: &BTreeSet<&str>,
    floatless: &BTreeSet<&str>,
) -> Result<TokenStream> {
    let def = lowered.def;
    let name = type_ident(&def.name);

    let mut items = TokenStream::new();
    for f in &lowered.fields {
        if let Kind::Value {
            elem: Elem::Enum { variants, reserved },
            ..
        } = &f.kind
        {
            items.extend(emit_enum(def, f.field, variants, *reserved)?);
        }
    }

    let struct_docs = icd_doc(&def.description, None);
    let copy_derive = copy.contains(def.name.as_str()).then(|| quote!(Copy,));
    // A definition with no float is a map key and has a total order.
    let ord_derives = floatless
        .contains(def.name.as_str())
        .then(|| quote!(Eq, Hash, PartialOrd, Ord,));
    let allow = lowered
        .member_names()
        .any(|n| !is_snake(n))
        .then(|| quote! { #[allow(non_snake_case)] });

    for rows in &lowered.rows {
        items.extend(emit_row(lowered, rows, copy, floatless));
    }

    let fields = lowered.members().map(|member| match member {
        Member::Field(f) => {
            let id = ident(f.name());
            let ty = field_ty(def, f);
            let docs = icd_doc(&f.field.description, f.field.units.as_deref());
            quote! {
                #docs
                pub #id: #ty,
            }
        }
        Member::Rows(rows) => {
            let id = ident(rows.field);
            let ty = ident(&row_name(def, rows));
            let docs = doc(&format!(
                "One row for each of the `{}` elements of {}.",
                rows.count,
                columns_list(rows)
            ));
            quote! {
                #docs
                pub #id: Box<[#ty]>,
            }
        }
    });

    let definition = emit_definition_impls(lowered);
    let validate = emit_validate(lowered);

    items.extend(quote! {
        #struct_docs
        #[derive(Debug, Clone, #copy_derive PartialEq, #ord_derives)]
        #allow
        pub struct #name {
            #(#fields)*
        }

        #definition
        #validate
    });
    Ok(items)
}

/// `` `a`, `b` and `c` ``.
fn columns_list(rows: &Rows<'_>) -> String {
    let names: Vec<String> = rows.members.iter().map(|m| format!("`{m}`")).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

fn emit_row(
    lowered: &Lowered<'_>,
    rows: &Rows<'_>,
    copy: &BTreeSet<&str>,
    floatless: &BTreeSet<&str>,
) -> TokenStream {
    let def = lowered.def;
    let name = ident(&row_name(def, rows));
    let elems: Vec<(&LoweredField<'_>, &Elem<'_>)> = rows
        .members
        .iter()
        .filter_map(|m| lowered.field(m))
        .filter_map(|f| match &f.kind {
            Kind::Value { elem, .. } => Some((f, elem)),
            Kind::Extent(_) => None,
        })
        .collect();

    let every = |set: &BTreeSet<&str>, refuse: fn(&Elem<'_>) -> bool| {
        elems.iter().all(|(_, elem)| match elem {
            Elem::Named(n) => set.contains(*n),
            other => !refuse(other),
        })
    };
    let copy_derive = every(copy, |e| matches!(e, Elem::Str)).then(|| quote!(Copy,));
    let ord_derives = every(floatless, |e| matches!(e, Elem::Float(_)))
        .then(|| quote!(Eq, Hash, PartialOrd, Ord,));

    let fields = elems.iter().map(|(f, elem)| {
        let id = ident(f.name());
        let ty = elem_ty(def, f.field, elem);
        let docs = icd_doc(&f.field.description, f.field.units.as_deref());
        quote! {
            #docs
            pub #id: #ty,
        }
    });
    let docs = doc(&format!(
        "One element of each of {} in `{}`.\n\nThe ICD gives the arrays one count, `{}`, and this type gives them one\nlength.",
        columns_list(rows),
        def.name,
        rows.count
    ));

    quote! {
        #docs
        #[derive(Debug, Clone, #copy_derive PartialEq, #ord_derives)]
        pub struct #name {
            #(#fields)*
        }
    }
}

fn category_tokens(category: Category) -> TokenStream {
    match category {
        Category::Metadata => quote!(Category::Metadata),
        Category::Measurement => quote!(Category::Measurement),
        Category::Type => quote!(Category::Type),
    }
}

/// `self.header`, or `self.info.header` for a metadata record.
fn header_access(def: &Def, receiver: TokenStream) -> Option<TokenStream> {
    let path = def.header_path()?.iter().map(|segment| ident(segment));
    Some(quote!(#receiver #(.#path)*))
}

/// The `integrity` field, where it is a mandatory array of `type_integrity`.
fn has_integrity(lowered: &Lowered<'_>) -> bool {
    matches!(
        lowered.field("integrity").map(|f| &f.kind),
        Some(Kind::Value {
            elem: Elem::Named("type_integrity"),
            shape: Shape::Dyn(_),
            optional: false,
        })
    )
}

/// The error model of a definition: the enum field and the parameters, where
/// the parameters are a mandatory `float64` array.
struct ErrorModel<'a> {
    model: &'a Field,
    params: &'static str,
}

fn error_model<'a>(lowered: &Lowered<'a>) -> Option<ErrorModel<'a>> {
    let (model, params) = rules::rules(lowered.def)
        .into_iter()
        .find_map(|r| match r {
            Rule::NoModelNoParams { model, params, .. } => Some((model, params)),
            _ => None,
        })?;
    let is_params = matches!(
        lowered.field(params).map(|f| &f.kind),
        Some(Kind::Value {
            elem: Elem::Float(64),
            shape: Shape::Dyn(_),
            optional: false,
        })
    );
    let model = lowered.def.field(model)?;
    is_params.then_some(ErrorModel { model, params })
}

fn emit_definition_impls(lowered: &Lowered<'_>) -> TokenStream {
    let def = lowered.def;
    let name = type_ident(&def.name);
    let icd_name = def.name.as_str();
    let category = category_tokens(def.category);
    let mut ts = quote! {
        impl IcdDefinition for #name {
            const ICD_NAME: &'static str = #icd_name;
            const CATEGORY: Category = #category;
        }
    };

    let Some(header) = header_access(def, quote!(self)) else {
        return ts;
    };
    ts.extend(quote! {
        impl AspnMessage for #name {
            const MESSAGE_TYPE: MessageType = MessageType::#name;

            fn header(&self) -> &TypeHeader {
                &#header
            }

            fn time_of_validity(&self) -> TypeTimestamp {
                self.time_of_validity
            }
        }
    });

    if has_integrity(lowered) {
        ts.extend(quote! {
            impl WithIntegrity for #name {
                fn integrity(&self) -> &[TypeIntegrity] {
                    &self.integrity
                }
            }
        });
    }
    if let Some(found) = error_model(lowered) {
        let model = ident(&enum_name(def, found.model));
        let field = ident(&found.model.name);
        let params = ident(found.params);
        ts.extend(quote! {
            impl WithErrorModel for #name {
                type Model = #model;

                fn error_model(&self) -> #model {
                    self.#field
                }

                fn error_model_params(&self) -> &[f64] {
                    &self.#params
                }
            }
        });
    }
    ts
}

fn emit_enum(def: &Def, field: &Field, variants: &[Variant], reserved: u32) -> Result<TokenStream> {
    let name = ident(&enum_name(def, field));
    let catch_all = ident(CATCH_ALL);

    if let Some(v) = variants.iter().find(|v| variant_name(&v.name) == CATCH_ALL) {
        bail!(
            "{}.{}: the ICD variant `{}` has the name of the generated `{CATCH_ALL}` variant",
            def.name,
            field.name,
            v.name
        );
    }

    let enum_docs = icd_doc(&field.description, field.units.as_deref());
    let reserved_doc = doc(&format!(
        "The ICD reserves {reserved} ordinals for this field and defines {}.",
        variants.len()
    ));
    let catch_all_doc =
        doc("An ordinal the ICD reserves for this field and this revision does not define.");

    let variant_items = variants.iter().map(|v| {
        let docs = icd_doc(&v.description, None);
        let ordinal_doc = doc(&format!("ICD ordinal `{}`.", v.value));
        let id = ident(&variant_name(&v.name));
        quote! {
            #docs
            #[doc = ""]
            #ordinal_doc
            #id,
        }
    });
    let ordinals: Vec<Literal> = variants
        .iter()
        .map(|v| Literal::u32_unsuffixed(v.value))
        .collect();
    let ids: Vec<Ident> = variants
        .iter()
        .map(|v| ident(&variant_name(&v.name)))
        .collect();
    let icd_names = variants.iter().map(|v| v.name.as_str());

    // A `u8` is inside a reserved range of 256, so that enum has no ordinal to
    // refuse.
    let reserved_lit = Literal::u32_unsuffixed(reserved);
    let rest = if reserved >= 256 {
        quote! { other => Self::#catch_all(UnknownOrdinal::new(other)), }
    } else {
        quote! {
            other if (other as u16) < Self::RESERVED => {
                Self::#catch_all(UnknownOrdinal::new(other))
            }
            _ => return None,
        }
    };

    Ok(quote! {
        #enum_docs
        #[doc = ""]
        #reserved_doc
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum #name {
            #(#variant_items)*
            #catch_all_doc
            #catch_all(UnknownOrdinal),
        }

        impl #name {
            /// The count of ordinals the ICD reserves for the field.
            pub const RESERVED: u16 = #reserved_lit;

            /// The value for an ordinal. `None` for an ordinal outside the
            /// range the ICD reserves.
            pub const fn from_ordinal(ordinal: u8) -> Option<Self> {
                Some(match ordinal {
                    #(#ordinals => Self::#ids,)*
                    #rest
                })
            }

            pub const fn ordinal(self) -> u8 {
                match self {
                    #(Self::#ids => #ordinals,)*
                    Self::#catch_all(other) => other.get(),
                }
            }

            /// The ICD name of the variant, for example `GEODETIC`.
            pub const fn icd_name(self) -> Option<&'static str> {
                match self {
                    #(Self::#ids => Some(#icd_names),)*
                    Self::#catch_all(_) => None,
                }
            }
        }

        impl Sealed for #name {}

        impl IcdEnum for #name {
            const RESERVED: u16 = Self::RESERVED;
            const VARIANTS: &'static [Self] = &[#(Self::#ids),*];

            fn from_ordinal(ordinal: u8) -> Option<Self> {
                Self::from_ordinal(ordinal)
            }

            fn ordinal(self) -> u8 {
                self.ordinal()
            }

            fn icd_name(self) -> Option<&'static str> {
                self.icd_name()
            }
        }

        impl PartialOrd for #name {
            fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for #name {
            fn cmp(&self, other: &Self) -> core::cmp::Ordering {
                self.ordinal().cmp(&other.ordinal())
            }
        }

        impl fmt::Display for #name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                crate::ordinal::display(*self, f)
            }
        }

        impl TryFrom<u8> for #name {
            type Error = UnreservedOrdinal;

            fn try_from(ordinal: u8) -> Result<Self, UnreservedOrdinal> {
                crate::ordinal::try_from(ordinal)
            }
        }

        impl From<#name> for u8 {
            fn from(value: #name) -> Self {
                value.ordinal()
            }
        }
    })
}

/// A count as a `usize`. A `u32` or a `u64` past `usize` is past any array.
pub(crate) fn count_as_len(bits: u8, count: TokenStream) -> TokenStream {
    if bits <= 16 {
        quote!(usize::from(#count))
    } else {
        quote!(usize::try_from(#count).unwrap_or(usize::MAX))
    }
}

/// The length a value gives an extent: `len()` of an array, `dim()` of a
/// matrix.
fn len_of(shape: &Shape<'_>) -> TokenStream {
    match shape {
        Shape::DynSquare(_) => quote!(dim),
        _ => quote!(len),
    }
}

fn emit_validate(lowered: &Lowered<'_>) -> TokenStream {
    let def = lowered.def;
    let name = type_ident(&def.name);
    let def_name = def.name.as_str();
    let mut stmts = TokenStream::new();

    // The fields with one ICD count have one length, and it fits the count.
    for f in &lowered.fields {
        let Kind::Extent(extent) = &f.kind else {
            continue;
        };
        stmts.extend(emit_extent_check(lowered, f.name(), extent));
    }

    for rule in rules::rules(def) {
        stmts.extend(emit_rule(lowered, &rule));
    }

    for f in &lowered.fields {
        let Kind::Value {
            elem: Elem::Named(_),
            shape,
            optional,
        } = &f.kind
        else {
            continue;
        };
        let id = ident(f.name());
        let field = f.name();
        let scalar = matches!(shape, Shape::Scalar);
        let context =
            |index: TokenStream| quote!(crate::validate::nested(#def_name, #field, #index));
        // A column of parallel arrays is a field of each row.
        if let Some(rows) = lowered.rows_of(field) {
            let rows = ident(rows.field);
            let context = context(quote!(Some(i)));
            stmts.extend(quote! {
                for (i, row) in self.#rows.iter().enumerate() {
                    row.#id.validate().map_err(#context)?;
                }
            });
            continue;
        }
        stmts.extend(match (scalar, optional) {
            (true, false) => {
                let context = context(quote!(None));
                quote! { self.#id.validate().map_err(#context)?; }
            }
            (true, true) => {
                let context = context(quote!(None));
                quote! {
                    if let Some(v) = &self.#id {
                        v.validate().map_err(#context)?;
                    }
                }
            }
            (false, false) => {
                let context = context(quote!(Some(i)));
                quote! {
                    for (i, v) in self.#id.iter().enumerate() {
                        v.validate().map_err(#context)?;
                    }
                }
            }
            (false, true) => {
                let context = context(quote!(Some(i)));
                quote! {
                    if let Some(a) = &self.#id {
                        for (i, v) in a.iter().enumerate() {
                            v.validate().map_err(#context)?;
                        }
                    }
                }
            }
        });
    }

    quote! {
        impl Validate for #name {
            fn validate(&self) -> Result<(), ValidationError> {
                #stmts
                Ok(())
            }
        }
    }
}

/// `let <count>: usize = ...;` with the length the count has on the wire, and
/// the check that the length fits the count's type.
fn emit_extent_check(lowered: &Lowered<'_>, name: &str, extent: &Extent<'_>) -> TokenStream {
    let def_name = lowered.def.name.as_str();
    let slot = ident(name);

    // Each array with this count: its name, whether it is always present, and
    // its length.
    let mut lens: Vec<(&str, bool, TokenStream)> = Vec::new();
    if extent.kept {
        let len = count_as_len(extent.bits, quote!(self.#slot));
        lens.push((name, true, len));
    }
    for controlled in &extent.controls {
        let Some(Kind::Value {
            shape, optional, ..
        }) = lowered.field(controlled).map(|f| &f.kind)
        else {
            continue;
        };
        // The columns of parallel arrays are one array of rows.
        if let Some(rows) = lowered.rows_of(controlled) {
            if rows.members[0] == *controlled {
                let field = ident(rows.field);
                lens.push((rows.field, true, quote!(self.#field.len())));
            }
            continue;
        }
        let field = ident(controlled);
        let len = len_of(shape);
        lens.push(if *optional {
            (
                controlled,
                false,
                quote!(self.#field.as_ref().map(|v| v.#len())),
            )
        } else {
            (controlled, true, quote!(self.#field.#len()))
        });
    }

    let max = Literal::u64_unsuffixed(lowering::extent_max(extent.bits));
    let value = match lens.as_slice() {
        [(_, true, len)] => len.clone(),
        _ => {
            let entries = lens.iter().map(|(label, always, len)| {
                if *always {
                    quote!((#label, Some(#len)))
                } else {
                    quote!((#label, #len))
                }
            });
            quote!(crate::validate::agreed(#def_name, #name, &[#(#entries),*])?)
        }
    };
    quote! {
        let #slot: usize = #value;
        crate::validate::fits(#def_name, #name, #slot, #max)?;
    }
}

fn emit_rule(lowered: &Lowered<'_>, rule: &Rule) -> TokenStream {
    let def = lowered.def;
    let def_name = def.name.as_str();
    // The extent checks leave each count in a local of its name.
    let flag_set = |flag: &str, mask: u64| {
        let flag = ident(flag);
        let mask = Literal::u64_unsuffixed(mask);
        quote!(u64::from(self.#flag) & #mask != 0)
    };
    let is_variant = |field: &str, variant: &str| {
        let id = ident(field);
        let source = def.field(field).expect("the load checked the rule");
        let enum_id = ident(&enum_name(def, source));
        let variant_id = ident(&variant_name(variant));
        quote!(self.#id == #enum_id::#variant_id)
    };
    // A signed field as an `i64`.
    let wide = |field: &str| {
        let id = ident(field);
        match lowered.field(field).map(|f| &f.kind) {
            Some(Kind::Value {
                elem: Elem::Int(64),
                ..
            }) => quote!(self.#id),
            _ => quote!(i64::from(self.#id)),
        }
    };

    match rule {
        Rule::PresentTerms { extent, components } => {
            let counts = components.iter().map(|c| {
                let field = ident(c.field);
                let present = quote!(usize::from(self.#field.is_some()));
                match c.terms {
                    1 => present,
                    terms => {
                        let terms = Literal::usize_unsuffixed(terms);
                        quote!(#terms * #present)
                    }
                }
            });
            let found = ident(extent);
            quote! {
                crate::validate::term_count(#def_name, #extent, #(#counts)+*, #found)?;
            }
        }
        Rule::ExtentRange { extent, min, max } => {
            let found = ident(extent);
            let min = Literal::u64_unsuffixed(*min);
            let max = Literal::u64_unsuffixed(*max);
            quote! {
                crate::validate::in_range(#def_name, #extent, #found, #min, #max)?;
            }
        }
        Rule::Requires { field, needs } => {
            let field_id = ident(field);
            let needs_id = ident(needs);
            quote! {
                crate::validate::requires(
                    #def_name, #field, #needs,
                    self.#field_id.is_some(), self.#needs_id.is_some(),
                )?;
            }
        }
        Rule::Max { field, max } => {
            let id = ident(field);
            let max = Literal::u64_unsuffixed(*max);
            quote! {
                crate::validate::at_most(#def_name, #field, u64::from(self.#id), #max)?;
            }
        }
        Rule::MagnitudeBelow { field, bound } => {
            let value = wide(field);
            let bound = Literal::u64_unsuffixed(*bound);
            quote! {
                crate::validate::magnitude_below(#def_name, #field, #value, #bound)?;
            }
        }
        Rule::SameSign { a, b } => {
            let (left, right) = (wide(a), wide(b));
            quote! {
                crate::validate::same_sign(#def_name, #a, #b, #left, #right)?;
            }
        }
        Rule::VariantNeedsFlagClear {
            field,
            variant,
            flag,
            mask,
        } => {
            let set = flag_set(flag, *mask);
            let is_variant = is_variant(field, variant);
            quote! {
                crate::validate::variant_needs_clear(
                    #def_name, #field, #variant, #flag, #is_variant, #set,
                )?;
            }
        }
        Rule::NoModelNoParams {
            model,
            none,
            params,
        } => {
            let is_none = is_variant(model, none);
            let params = ident(params);
            quote! {
                crate::validate::no_model_no_params(#def_name, #is_none, self.#params.len())?;
            }
        }
        other => unreachable!("aspn-gen has no check for {other:?}"),
    }
}

fn emit_messages(icd: &Icd) -> TokenStream {
    let messages = icd.messages();
    let names: Vec<Ident> = messages.iter().map(|d| type_ident(&d.name)).collect();
    let icd_names: Vec<&str> = messages.iter().map(|d| d.name.as_str()).collect();
    let type_variants = messages.iter().map(|d| {
        let id = type_ident(&d.name);
        let docs = doc(&format!("`{}`.", d.name));
        quote! { #docs #id, }
    });
    let categories = messages.iter().map(|d| category_tokens(d.category));

    let message_variants = messages.iter().map(|d| {
        let id = type_ident(&d.name);
        let docs = doc(&format!("`{}`.", d.name));
        quote! { #docs #id(#id), }
    });
    let headers: Vec<TokenStream> = messages
        .iter()
        .map(|d| header_access(d, quote!(m)).expect("a message has a header"))
        .collect();

    quote! {
        /// The type of the message in a [`Message`].
        ///
        /// The ICD defines no such enum. The order is metadata records, then
        /// measurements, each in the byte order of the ICD name.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum MessageType {
            #(#type_variants)*
        }

        impl MessageType {
            /// Every message type, in the order of the enum.
            pub const ALL: &'static [Self] = &[#(Self::#names),*];

            /// The ICD definition name, for example `measurement_position`.
            pub const fn icd_name(self) -> &'static str {
                match self {
                    #(Self::#names => #icd_names,)*
                }
            }

            pub const fn category(self) -> Category {
                match self {
                    #(Self::#names => #categories,)*
                }
            }

            pub fn from_icd_name(name: &str) -> Option<Self> {
                Some(match name {
                    #(#icd_names => Self::#names,)*
                    _ => return None,
                })
            }
        }

        impl fmt::Display for MessageType {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.icd_name())
            }
        }

        /// One ASPN message of any type.
        #[derive(Debug, Clone, PartialEq)]
        pub enum Message {
            #(#message_variants)*
        }

        impl Message {
            pub const fn message_type(&self) -> MessageType {
                match self {
                    #(Self::#names(_) => MessageType::#names,)*
                }
            }

            /// A metadata record has it in its `type_metadataheader`.
            pub const fn header(&self) -> &TypeHeader {
                match self {
                    #(Self::#names(m) => &#headers,)*
                }
            }

            /// The header, to set. The publisher of a stream numbers its
            /// messages, and it sets `sequence_id` here.
            pub const fn header_mut(&mut self) -> &mut TypeHeader {
                match self {
                    #(Self::#names(m) => &mut #headers,)*
                }
            }

            pub const fn time_of_validity(&self) -> TypeTimestamp {
                match self {
                    #(Self::#names(m) => m.time_of_validity,)*
                }
            }
        }

        impl Validate for Message {
            fn validate(&self) -> Result<(), ValidationError> {
                match self {
                    #(Self::#names(m) => m.validate(),)*
                }
            }
        }

        #(
            impl From<#names> for Message {
                fn from(m: #names) -> Self {
                    Self::#names(m)
                }
            }

            /// A message of a different type comes back as the error.
            impl TryFrom<Message> for #names {
                type Error = Message;

                #[allow(clippy::result_large_err)]
                fn try_from(message: Message) -> Result<Self, Message> {
                    match message {
                        Message::#names(m) => Ok(m),
                        other => Err(other),
                    }
                }
            }
        )*
    }
}
