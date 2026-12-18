//! A `SysML` v2 textual-notation parser, name resolver and model gate.
//!
//! `parse_file` turns one file into a tree of elements. `resolve::check`
//! resolves names across files. `gate::run` runs every check a pre-commit
//! hook needs, under a `policy::Policy`. `explain::explain` gives the long
//! form of a diagnostic code.

pub mod ast;
pub mod checks;
pub mod diag;
pub mod explain;
pub mod expr;
pub mod gate;
pub mod lexer;
pub mod parser;
pub mod policy;
pub mod render;
pub mod resolve;
pub mod stdlib;
pub mod wording;
#[rustfmt::skip]
#[allow(clippy::too_many_lines)]
mod stdlib_files;

pub use ast::{Element, Model, QName, Span};
pub use diag::{Applicability, Code, Diagnostic, Help, Note, Rule};
pub use parser::{parse_file, parse_file_all};
pub use render::render;
