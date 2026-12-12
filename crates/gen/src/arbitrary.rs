//! The `aspn::arbitrary` implementations, from the ICD model.
//!
//! Each type gets `Generate`, which takes a mode, and `Arbitrary`, which is
//! `Generate` in the valid mode. In the valid mode the plain fields keep the
//! ICD rules and the arrays of one count have one length. In the unchecked
//! mode each array has a length of its own and no rule is applied.

use aspn_icd::lowering::{
    Elem, Extent, Kind, Lowered, Shape, enum_name, module_name, row_name, variant_name,
};
use aspn_icd::model::{Category, Def, Icd};
use aspn_icd::rules::{self, Rule};
use proc_macro2::{Ident, Literal, TokenStream};
use quote::{format_ident, quote};

use crate::rust::{field_ty, ident, type_ident};

/// The items for every definition, for inside the module of the types.
pub fn emit(lowered: &[Lowered<'_>]) -> TokenStream {
    let mut items = TokenStream::new();
    for def in lowered {
        items.extend(emit_enums(def));
        items.extend(emit_def(def));
    }
    // A repair is one `if` for each rule, nested in the mode check, and it
    // casts each integer to `i64`.
    quote! {
        #[cfg(feature = "arbitrary")]
        #[allow(clippy::collapsible_if, clippy::unnecessary_cast)]
        const _: () = {
            use ::arbitrary::{Arbitrary, Result, Unstructured};

            use crate::arbitrary::{
                Generate, Mode, boxed, len, matrix, order, present_array, present_matrix,
            };

            #items
        };
    }
}

/// The `for_each_definition!` and `for_each_message!` macros for the tests of
/// `aspn-lcm`.
pub fn emit_listing(icd: &Icd) -> TokenStream {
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
    quote! {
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
    }
}

/// `Generate` and `Arbitrary` for `name`, around a body that reads `u` and
/// `mode`.
fn impls(name: &Ident, body: TokenStream) -> TokenStream {
    quote! {
        impl Generate for #name {
            #[allow(non_snake_case, unused_mut, unused_variables)]
            fn generate(u: &mut Unstructured<'_>, mode: Mode) -> Result<Self> {
                let valid = mode == Mode::Valid;
                #body
            }
        }

        impl<'a> Arbitrary<'a> for #name {
            fn arbitrary(u: &mut Unstructured<'a>) -> Result<Self> {
                Self::generate(u, Mode::Valid)
            }
        }
    }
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
            items.extend(impls(
                &name,
                quote! {
                    let ordinal = u.int_in_range(0..=Self::RESERVED - 1)?;
                    Ok(Self::from_ordinal(ordinal as u8).expect("an ordinal the ICD reserves"))
                },
            ));
        }
    }
    items
}

fn len_ident(count: &str) -> Ident {
    format_ident!("{}_len", count)
}

/// The largest value of the count's ICD type.
fn extent_max(extent: &Extent<'_>) -> Literal {
    Literal::u64_unsuffixed(u64::MAX >> (64 - u32::from(extent.bits)))
}

fn emit_def(lowered: &Lowered<'_>) -> TokenStream {
    let def = lowered.def;
    let name = type_ident(&def.name);
    let rules = rules::rules(def);

    // The fields with no count: every scalar and fixed array. A kept count
    // gets a value here too, and the valid mode replaces it below.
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
            let mut #id: #ty = Generate::generate(u, mode)?;
        });
    }

    let mut repairs = TokenStream::new();
    for rule in &rules {
        repairs.extend(repair(lowered, rule, &rules));
    }
    if !repairs.is_empty() {
        repairs = quote! {
            if valid {
                #repairs
            }
        };
    }

    // A count gets one length, and each array it controls takes it in the
    // valid mode. A count of a matrix is an order.
    let mut lengths = TokenStream::new();
    let mut maxima = std::collections::BTreeMap::new();
    for f in &lowered.fields {
        let Kind::Extent(extent) = &f.kind else {
            continue;
        };
        let max = extent_max(extent);
        let squares = lowered.fields.iter().any(
            |g| matches!(&g.kind, Kind::Value { shape: Shape::DynSquare(c), .. } if *c == f.name()),
        );
        let pick = if squares { quote!(order) } else { quote!(len) };
        maxima.insert(f.name(), (max.clone(), pick.clone()));
        let len = len_ident(f.name());
        let any = quote!(#pick(u, #max)?);
        let value = match valid_len(def, f.name(), &rules, &any) {
            Some(valid) => quote!(if valid { #valid } else { #any }),
            None => any,
        };
        lengths.extend(quote! {
            let #len: usize = #value;
        });
        if extent.kept {
            let id = ident(f.name());
            lengths.extend(quote! {
                if valid {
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
                let (max, pick) = &maxima[rows.count];
                arrays.extend(quote! {
                    let mut #id = {
                        let len = if valid { #count_len } else { #pick(u, #max)? };
                        boxed(u, len, mode)?
                    };
                });
            }
            continue;
        }
        let (count, build, keep) = match shape {
            Shape::Dyn(count) => (count, quote!(boxed(u, len, mode)?), quote!(present_array)),
            Shape::DynSquare(count) => {
                (count, quote!(matrix(u, len, mode)?), quote!(present_matrix))
            }
            _ => continue,
        };
        let id = ident(f.name());
        let count_len = len_ident(count);
        let (max, pick) = &maxima[count];
        let value = if *optional {
            quote! {
                if u.arbitrary::<bool>()? { #keep(#build, mode) } else { None }
            }
        } else {
            build
        };
        arrays.extend(quote! {
            let mut #id = {
                let len = if valid { #count_len } else { #pick(u, #max)? };
                #value
            };
        });
    }

    let mut pairs = TokenStream::new();
    for rule in &rules {
        if let Rule::Requires { field, needs } = rule {
            let (field, needs) = (ident(field), ident(needs));
            pairs.extend(quote! {
                if valid && #needs.is_none() {
                    #field = None;
                }
            });
        }
    }

    let constructed = lowered.member_names().map(ident);
    let row_impls = lowered.rows.iter().map(|rows| {
        let ty = ident(&row_name(def, rows));
        let columns = rows.members.iter().map(|m| ident(m));
        impls(
            &ty,
            quote! {
                Ok(Self { #(#columns: Generate::generate(u, mode)?),* })
            },
        )
    });
    let main = impls(
        &name,
        quote! {
            #plain
            #repairs
            #lengths
            #arrays
            #pairs
            Ok(Self { #(#constructed),* })
        },
    );
    quote! {
        #(#row_impls)*
        #main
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
                    #first = Some(Generate::generate(u, mode)?);
                }
            }
        }
        _ => TokenStream::new(),
    }
}

/// The length a count has in a valid value, where a rule gives one. `any`
/// picks a length with no rule.
fn valid_len(def: &Def, count: &str, rules: &[Rule], any: &TokenStream) -> Option<TokenStream> {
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
                let span = Literal::u64_unsuffixed(*max - *min);
                let min = Literal::usize_unsuffixed(*min as usize);
                return Some(quote!(#min + len(u, #span)?));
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
                    if #model == #enum_id::#none { 0 } else { #any }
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
