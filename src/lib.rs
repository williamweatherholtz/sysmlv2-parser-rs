//! A `SysML` v2 textual-notation parser, name resolver and model gate.
//!
//! `parse_file` turns one file into a tree of elements. `resolve::check`
//! resolves names across files. `gate::run` runs every check a pre-commit
//! hook needs, under a `policy::Policy`. `explain::explain` gives the long
//! form of a diagnostic code.
//!
//! ```
//! use scanml::{parse_file, resolve};
//!
//! let model = parse_file("car.sysml", "package Car { part axle : Wheel; }")?;
//! let faults = resolve::check(&[model]);
//! assert_eq!(faults.len(), 1);
//! assert_eq!(faults[0].code.id(), "N003");
//! assert_eq!(
//!     faults[0].to_string(),
//!     "car.sysml:1:27: [N003] unresolved name \"Wheel\""
//! );
//! # Ok::<(), scanml::parser::ParseError>(())
//! ```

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
pub use parser::MAX_DEPTH;
pub use parser::{parse_file, parse_file_all};
pub use render::render;
use std::sync::Mutex;

/// The stack a thread needs to parse `MAX_DEPTH` levels in a debug build,
/// with room to spare. Reserved, not committed: only the pages a parse
/// touches cost memory.
pub const STACK_SIZE: usize = 64 * 1024 * 1024;

/// Run `f` on a thread with `STACK_SIZE` of stack. The parser is recursive,
/// and the main thread of a Windows process has one mebibyte, which a
/// nesting of about 150 levels fills. `scanml` runs every command through
/// this, and a test that nests deep does the same.
///
/// The thread is scoped, so `f` may borrow from the caller. When the
/// operating system refuses the thread, `f` runs on the calling thread.
///
/// # Panics
///
/// Panics when `f` panics, with the same payload.
pub fn with_stack<T, F>(f: F) -> T
where
    F: FnOnce() -> T + Send,
    T: Send,
{
    // The closure sits in a slot both threads can reach. The spawned
    // thread takes it. When no thread starts, the slot still holds it and
    // the caller takes it.
    let slot = Mutex::new(Some(f));
    let out = std::thread::scope(|s| {
        let handle = std::thread::Builder::new()
            .name("scanml".into())
            .stack_size(STACK_SIZE)
            .spawn_scoped(s, || {
                slot.lock().ok().and_then(|mut g| g.take()).map(|f| f())
            });
        match handle {
            Ok(h) => match h.join() {
                Ok(v) => v,
                Err(payload) => std::panic::resume_unwind(payload),
            },
            Err(_) => None,
        }
    });
    match out {
        Some(v) => v,
        None => match slot.into_inner() {
            Ok(Some(f)) => f(),
            // The slot is empty only when a thread took the closure, and
            // that thread returned a value.
            _ => unreachable!("the closure ran on no thread and the slot is empty"),
        },
    }
}
