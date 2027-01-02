//! Puts the texts of `lang/en.toml` into the code. They are looked up while the app is built, so
//! one that is missing doesn't compile, and nothing has to be read or shipped at run time.
//!
//! The code has the Korean text, which is also the key. `as` names the table to look in where the
//! same Korean is something else in English: `tr!("매수" as inline)`.
//!
//! Use these through `vs-core`, where the code that they make finds what it needs.

mod texts;

use proc_macro2::{Ident, TokenStream};
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{Error, LitStr, Result, Token, parse_macro_input};

/// A Korean text in the code, and the table it is in.
struct Text {
    korean: LitStr,
    table: Option<Ident>,
}

impl Parse for Text {
    fn parse(input: ParseStream) -> Result<Self> {
        let korean = input.parse()?;
        let table = match input.parse::<Option<Token![as]>>()? {
            Some(_) => Some(input.parse()?),
            None => None,
        };
        Ok(Self { korean, table })
    }
}

impl Text {
    /// It counts as written where the Korean one is, so values in it are found there too.
    fn english(&self) -> Result<LitStr> {
        let table = self.table.as_ref().map(Ident::to_string);
        let found = texts::english(table.as_deref(), &self.korean.value());
        let text = found.map_err(|why| Error::new(self.korean.span(), why))?;
        Ok(LitStr::new(text, self.korean.span()))
    }
}

/// One text, and nothing but a comma behind it.
struct Plain(Text);

impl Parse for Plain {
    fn parse(input: ParseStream) -> Result<Self> {
        let text: Text = input.parse()?;
        input.parse::<Option<Token![,]>>()?;
        if !input.is_empty() {
            return Err(input.error("values need `trf!`"));
        }
        Ok(Self(text))
    }
}

impl Plain {
    fn phrase(&self) -> Result<TokenStream> {
        let (korean, english) = (&self.0.korean, self.0.english()?);
        if [korean.value(), english.value()]
            .iter()
            .any(|t| t.contains('{'))
        {
            return Err(Error::new(korean.span(), "a text with values needs `trf!`"));
        }
        Ok(quote!(::vs_core::Phrase::of(#korean, #english)))
    }
}

/// A text with what `format!` takes behind it.
struct Filled {
    text: Text,
    values: TokenStream,
}

impl Parse for Filled {
    fn parse(input: ParseStream) -> Result<Self> {
        let text = input.parse()?;
        if !input.is_empty() {
            input.parse::<Token![,]>()?;
        }
        let values = input.parse()?;
        Ok(Self { text, values })
    }
}

impl Filled {
    fn format(&self) -> Result<TokenStream> {
        let (korean, english) = (&self.text.korean, self.text.english()?);
        let values = &self.values;
        Ok(quote! {
            match ::vs_core::language() {
                ::vs_core::Language::Korean => ::std::format!(#korean, #values),
                ::vs_core::Language::English => ::std::format!(#english, #values),
            }
        })
    }
}

fn made(code: Result<TokenStream>) -> proc_macro::TokenStream {
    code.unwrap_or_else(Error::into_compile_error).into()
}

/// `tr!("저장")` is the `&'static str` of the language that is spoken.
#[proc_macro]
pub fn tr(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let phrase = parse_macro_input!(input as Plain).phrase();
    made(phrase.map(|phrase| quote!(#phrase.get())))
}

/// `phrase!("저장")` is a `Phrase`, for constants.
#[proc_macro]
pub fn phrase(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    made(parse_macro_input!(input as Plain).phrase())
}

/// `trf!("{count}개")` is a `String`, written like `format!`.
#[proc_macro]
pub fn trf(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    made(parse_macro_input!(input as Filled).format())
}

/// `names!(sectors)` is a whole table as `&[(Korean, English)]` in the order of the Korean names,
/// for what comes from outside in Korean.
#[proc_macro]
pub fn names(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let table = parse_macro_input!(input as Ident);
    let found = texts::table(&table.to_string());
    let pairs = found.map_err(|why| Error::new(table.span(), why));
    made(pairs.map(|pairs| {
        let pairs = pairs
            .iter()
            .map(|(korean, english)| quote!((#korean, #english)));
        quote!(&[#(#pairs),*])
    }))
}
