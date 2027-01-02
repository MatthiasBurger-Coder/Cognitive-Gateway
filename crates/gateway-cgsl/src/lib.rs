//! Offline CGSL frontend. Compilation produces interpretation inputs, never execution authority.
#![cfg_attr(
    not(test),
    forbid(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)
)]
mod compiler;
mod parser;
mod serialization;
pub use compiler::*;
pub use parser::*;
pub use serialization::*;
