
use proc_macro2::TokenStream;

mod codegen;
mod parse;

pub use parse::*;

pub fn impl_kernel_map(kernel_map: KernelMap) -> syn::Result<TokenStream> {
    Ok(codegen::impl_map(kernel_map))
}
