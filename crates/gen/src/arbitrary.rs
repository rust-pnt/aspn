//! The value generators for the codec's property tests.
//!
//! Each definition gets an `Arbitrary` implementation over the `Source` in
//! `crates/lcm/tests/support`. A source in its consistent mode gives a value
//! that keeps every ICD rule, so it encodes. In the other mode each array has
//! a length of its own and no rule is applied, so most values do not.

use anyhow::Result;
use aspn_icd::lowering::{
    self, Elem, Kind, Lowered, Shape, enum_name, module_name, row_name, variant_name,
};
use aspn_icd::model::{Category, Def, Icd};
use aspn_icd::rules::{self, Rule};
use proc_macro2::{Ident, Literal, TokenStream};
use quote::{format_ident, quote};

use crate::rust::{field_ty, ident, type_ident};

/// The longest array a source gives.
const MAX_LEN: usize = 4;

pub fn emit(icd: &Icd) -> Result<TokenStream> {
    let mut items = quote! {
        use aspn::*;

        use super::{Arbitrary, Source};
    };

    for def in icd.defs() {
        let lowered = lowering::lower(def)?;
        items.extend(emit_enums(&lowered));
        items.extend(emit_def(&lowered));
    }

    let listing = |category: fn(Category) -> bool| {
        let entries = icd
            .defs()
            .iter()
            .filter(move |d| category(d.category))
            .map(|d| {
                let ty = type_ident(&d.name);
                let module = ident(&module_name(&d.name));
                quote! { $m!(#ty, #module); }
            });
        quote!(#(#entries)*)
    };
    let all = listing(|_| true);
    let messages = listing(|c| c != Category::Type);
    items.extend(quote! {
        /// Call `$m!(Type, module_name)` for every ICD definition.
        #[allow(unused_macros)]
        macro_rules! for_each_definition {
            ($m:ident) => { #all };
        }

        /// Call `$m!(Type, module_name)` for every message.
        #[allow(unused_macros)]
        macro_rules! for_each_message {
            ($m:ident) => { #messages };
        }
    });
    Ok(items)
}

fn emit_enums(lowered: &Lowered<'_>) -> TokenStream {
    let mut items = TokenStream::new();
    for f in &lowered.fields {
        if let Kind::Value {
            elem: Elem::Enum { .. },
            ..
        } = &f.kind
        {
            let name = ident(&enum_name(lowered.def, f.field));
            items.extend(quote! {
                impl Arbitrary for #name {
                    fn arbitrary(src: &mut Source<'_>) -> Self {
                        let ordinal = u16::from(src.byte()) % Self::RESERVED;
                        Self::from_ordinal(ordinal as u8).expect("an ordinal the ICD reserves")
                    }
                }
            });
        }
    }
    items
}

fn len_ident(count: &str) -> Ident {
    format_ident!("{}_len", count)
}

fn emit_def(lowered: &Lowered<'_>) -> TokenStream {
    let def = lowered.def;
    let name = type_ident(&def.name);
    let rules = rules::rules(def);
    let max_len = Literal::usize_unsuffixed(MAX_LEN);

    // The fields with no count: every scalar and fixed array. A kept count
    // gets a value here too, and the consistent mode replaces it below.
    let mut plain = TokenStream::new();
    for f in &lowered.fields {
        if matches!(
            &f.kind,
            Kind::Value {
                shape: Shape::Dyn(_) | Shape::DynSquare(_),
                ..
            }
        ) || matches!(&f.kind, Kind::Extent(e) if !e.kept)
        {
            continue;
        }
        let id = ident(f.name());
        let ty = field_ty(def, f);
        plain.extend(quote! {
            let mut #id: #ty = Arbitrary::arbitrary(src);
        });
    }

    let mut repairs = TokenStream::new();
    for rule in &rules {
        repairs.extend(repair(lowered, rule, &rules));
    }
    if !repairs.is_empty() {
        repairs = quote! {
            if src.consistent {
                #repairs
            }
        };
    }

    let mut lengths = TokenStream::new();
    for f in &lowered.fields {
        let Kind::Extent(extent) = &f.kind else {
            continue;
        };
        let len = len_ident(f.name());
        let any = quote!(src.len(#max_len));
        let value = match consistent_len(def, f.name(), &rules) {
            Some(consistent) => quote!(if src.consistent { #consistent } else { #any }),
            None => any,
        };
        lengths.extend(quote! {
            let #len: usize = #value;
        });
        if extent.kept {
            let id = ident(f.name());
            lengths.extend(quote! {
                if src.consistent {
                    #id = #len as _;
                }
            });
        }
    }

    let mut arrays = TokenStream::new();
    for f in &lowered.fields {
        let Kind::Value {
            shape, optional, ..
        } = &f.kind
        else {
            continue;
        };
        // The columns of parallel arrays are one array of rows.
        if let Some(rows) = lowered.rows_of(f.name()) {
            if rows.members[0] == f.name() {
                let id = ident(rows.field);
                let count_len = len_ident(rows.count);
                arrays.extend(quote! {
                    let mut #id = {
                        let len = if src.consistent { #count_len } else { src.len(#max_len) };
                        src.boxed(len)
                    };
                });
            }
            continue;
        }
        let (count, build) = match shape {
            Shape::Dyn(count) => (count, quote!(src.boxed(len))),
            Shape::DynSquare(count) => (count, quote!(src.matrix(len))),
            _ => continue,
        };
        let id = ident(f.name());
        let count_len = len_ident(count);
        let value = if *optional {
            quote!(src.present(len).then(|| #build))
        } else {
            build
        };
        arrays.extend(quote! {
            let mut #id = {
                let len = if src.consistent { #count_len } else { src.len(#max_len) };
                #value
            };
        });
    }

    let mut pairs = TokenStream::new();
    for rule in &rules {
        if let Rule::Requires { field, needs } = rule {
            let (field, needs) = (ident(field), ident(needs));
            pairs.extend(quote! {
                if src.consistent && #needs.is_none() {
                    #field = None;
                }
            });
        }
    }

    let constructed = lowered.member_names().map(ident);
    let row_impls = lowered.rows.iter().map(|rows| {
        let ty = ident(&row_name(def, rows));
        let columns = rows.members.iter().map(|m| ident(m));
        quote! {
            impl Arbitrary for #ty {
                fn arbitrary(src: &mut Source<'_>) -> Self {
                    Self { #(#columns: Arbitrary::arbitrary(src)),* }
                }
            }
        }
    });
    quote! {
        #(#row_impls)*

        impl Arbitrary for #name {
            #[allow(non_snake_case, unused_mut, unused_variables)]
            fn arbitrary(src: &mut Source<'_>) -> Self {
                #plain
                #repairs
                #lengths
                #arrays
                #pairs
                Self { #(#constructed),* }
            }
        }
    }
}

/// The statements that make the plain fields keep one rule.
fn repair(lowered: &Lowered<'_>, rule: &Rule, all: &[Rule]) -> TokenStream {
    let def = lowered.def;
    let set = |flag: &str, mask: u64| {
        let flag = ident(flag);
        let mask = Literal::u64_unsuffixed(mask);
        quote!(u64::from(#flag) & #mask != 0)
    };
    let any_present = |terms: &[&str]| {
        let ids = terms.iter().map(|t| ident(t));
        quote!(#(#ids.is_some())||*)
    };

    match rule {
        Rule::Max { field, max } => {
            let id = ident(field);
            let modulus = Literal::u64_unsuffixed(max + 1);
            quote! { #id = (u64::from(#id) % #modulus) as _; }
        }
        Rule::MagnitudeBelow { field, bound } => {
            let id = ident(field);
            let bound = Literal::i64_unsuffixed(*bound as i64);
            quote! { #id = (#id as i64 % #bound) as _; }
        }
        // The repair of a magnitude is first, so the negation has a value.
        Rule::SameSign { a, b } => {
            let (a, b) = (ident(a), ident(b));
            quote! {
                if (#a as i64).signum() * (#b as i64).signum() < 0 {
                    #b = -#b;
                }
            }
        }
        Rule::VariantNeedsFlagClear {
            field,
            variant,
            flag,
            mask,
        } => {
            let set = set(flag, *mask);
            let id = ident(field);
            let source = def.field(field).expect("the load checked the rule");
            let enum_id = ident(&enum_name(def, source));
            let refused = ident(&variant_name(variant));
            let Some(Kind::Value {
                elem: Elem::Enum { variants, .. },
                ..
            }) = lowered.field(field).map(|f| &f.kind)
            else {
                return TokenStream::new();
            };
            let other = variants
                .iter()
                .find(|v| v.name != *variant)
                .map(|v| ident(&variant_name(&v.name)))
                .expect("an enum with a second variant");
            quote! {
                if #set && #id == #enum_id::#refused {
                    #id = #enum_id::#other;
                }
            }
        }
        // A count with a minimum of one needs one term present.
        Rule::PresentTerms { extent, components } => {
            let needs_one = all.iter().any(|r| {
                matches!(r, Rule::ExtentRange { extent: e, min, .. } if e == extent && *min >= 1)
            });
            if !needs_one {
                return TokenStream::new();
            }
            let names: Vec<&str> = components.iter().map(|c| c.field).collect();
            let present = any_present(&names);
            let first = ident(names[0]);
            quote! {
                if !(#present) {
                    #first = Some(Arbitrary::arbitrary(src));
                }
            }
        }
        _ => TokenStream::new(),
    }
}

/// The length a count has in a value that keeps the rules, where a rule
/// gives one.
fn consistent_len(def: &Def, count: &str, rules: &[Rule]) -> Option<TokenStream> {
    let max_len = Literal::usize_unsuffixed(MAX_LEN);
    for rule in rules {
        if let Rule::PresentTerms { extent, components } = rule
            && *extent == count
        {
            let counts = components.iter().map(|c| {
                let id = ident(c.field);
                let present = quote!(usize::from(#id.is_some()));
                match c.terms {
                    1 => present,
                    terms => {
                        let terms = Literal::usize_unsuffixed(terms);
                        quote!(#terms * #present)
                    }
                }
            });
            return Some(quote!(#(#counts)+*));
        }
    }
    for rule in rules {
        match rule {
            Rule::ExtentRange { extent, min, max } if *extent == count => {
                let span = Literal::usize_unsuffixed((*max - *min) as usize);
                let min = Literal::usize_unsuffixed(*min as usize);
                return Some(quote!(#min + src.len(#span)));
            }
            Rule::NoModelNoParams {
                model,
                none,
                params,
            } if counts(def, count, params) => {
                let source = def
                    .field(model)
                    .expect("the rule is on a definition with it");
                let enum_id = ident(&enum_name(def, source));
                let none = ident(&variant_name(none));
                let model = ident(model);
                return Some(quote! {
                    if #model == #enum_id::#none { 0 } else { src.len(#max_len) }
                });
            }
            _ => {}
        }
    }
    None
}

/// Whether `count` is the length of the array `array`.
fn counts(def: &Def, count: &str, array: &str) -> bool {
    def.extent_fields()
        .get(count)
        .is_some_and(|controlled| controlled.iter().any(|c| c == array))
}
