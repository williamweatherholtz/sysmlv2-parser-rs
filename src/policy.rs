//! The policy a repository declares over the `SysML` v2 standard: which
//! directories hold what, which element kinds content may use, whether
//! metadata is allowed, and which connection types are approved edges.
//!
//! The policy is a TOML file. Every list is an allow-list: an empty or
//! absent list permits everything of that sort.

use crate::diag::{Code, Diagnostic};
use serde::Deserialize;

/// The whole policy file.
#[derive(Debug, Clone, Default, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// Which directories hold what.
    #[serde(default)]
    pub dirs: Dirs,
    /// Rules over library directories.
    #[serde(default)]
    pub library: LibraryRules,
    /// Rules over content directories.
    #[serde(default)]
    pub content: ContentRules,

    /// Rules over connections in content.
    #[serde(default)]
    pub connections: ConnectionRules,
    /// Rules over expressions in content: values, constraints, guards.
    #[serde(default)]
    pub expressions: ExpressionRules,
    /// Rules over names.
    #[serde(default)]
    pub naming: NamingRules,
    /// Which references the resolver checks.
    #[serde(default)]
    pub names: NameRules,
    /// How faults are reported.
    #[serde(default)]
    pub report: ReportRules,
    /// Coverage: every usage of a definition is the subject of a statement.
    #[serde(default, rename = "coverage")]
    pub coverage: Vec<Coverage>,
    /// The approved edges: `[[connection]]` tables.
    #[serde(default, rename = "connection")]
    pub approved: Vec<ApprovedConnection>,
}

/// Rules over expressions in content.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct ExpressionRules {
    /// Every name inside an expression must resolve to a declared feature,
    /// a body local, or a standard library element.
    #[serde(default = "yes")]
    pub names: bool,
    /// Operators content may use, as written: `+`, `and`, `..`, `istype`,
    /// `if`, `->`, `.{`, `.?{`, `#`, `[`, `new`, `all`, `{`. Empty allows all.
    #[serde(default)]
    pub operators: Vec<String>,
    /// Functions content may invoke, by written or qualified name. Empty allows all.
    #[serde(default)]
    pub functions: Vec<String>,
    /// The deepest expression tree allowed. 0 allows any depth.
    #[serde(default)]
    pub max_depth: usize,
    /// Every numeric literal in content carries a unit, as `5[kg]`, or is an index.
    #[serde(default)]
    pub literals_need_units: bool,
}

impl Default for ExpressionRules {
    fn default() -> Self {
        ExpressionRules {
            names: true,
            operators: vec![],
            functions: vec![],
            max_depth: 0,
            literals_need_units: false,
        }
    }
}

/// Which directories hold what.
#[derive(Debug, Clone, Default, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct Dirs {
    /// Directories whose files hold library packages only.
    #[serde(default)]
    pub library: Vec<String>,
    /// Directories whose files hold plain packages and no definition.
    #[serde(default)]
    pub content: Vec<String>,
    /// Files whose staged diff may add lines only.
    #[serde(default)]
    pub append_only: Vec<String>,
}

/// Rules over library directories.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct LibraryRules {
    /// `metadata def` allowed in a library directory.
    #[serde(default)]
    pub metadata: bool,
    /// Qualified names of metadata definitions allowed when `metadata` is false.
    #[serde(default)]
    pub metadata_exceptions: Vec<String>,
    /// Every `connection def` in a library must be an approved connection.
    #[serde(default = "yes")]
    pub connections_approved: bool,
}

impl Default for LibraryRules {
    fn default() -> Self {
        LibraryRules {
            metadata: false,
            metadata_exceptions: vec![],
            connections_approved: true,
        }
    }
}

/// Rules over content directories.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct ContentRules {
    /// Usage kind words content may hold. `""` stands for an inferred usage.
    #[serde(default)]
    pub usages: Vec<String>,
    /// Relationship keywords content may hold, such as `satisfy` or `allocate`.
    #[serde(default)]
    pub statements: Vec<String>,
    /// Metadata usages (`@X`, `#X`, `metadata m : X`) allowed in content.
    #[serde(default)]
    pub metadata: bool,
    /// Qualified names of metadata definitions allowed when `metadata` is false.
    #[serde(default)]
    pub metadata_exceptions: Vec<String>,
    /// Every usage in content carries a type. An untyped `part p;` is refused.
    #[serde(default)]
    pub typed: bool,
    /// Every type a content usage names lives in a library package: one of
    /// the repository's library directories or the standard library.
    #[serde(default)]
    pub typed_by_library: bool,
    /// Qualified names of the definitions content may type with, or
    /// specializations of them. Empty allows every definition.
    #[serde(default)]
    pub types: Vec<String>,
    /// `ref` usages allowed in content. False keeps every usage owned.
    #[serde(default = "yes")]
    pub references: bool,
    /// Every import in content names a library package or one of its members.
    #[serde(default)]
    pub imports_from_library: bool,
    /// Every requirement usage holds a constraint: `require`, `assume` or `constraint`.
    #[serde(default)]
    pub requirement_constraint: bool,
}

impl Default for ContentRules {
    fn default() -> Self {
        ContentRules {
            usages: vec![],
            statements: vec![],
            metadata: false,
            metadata_exceptions: vec![],
            typed: false,
            typed_by_library: false,
            types: vec![],
            references: true,
            imports_from_library: false,
            requirement_constraint: false,
        }
    }
}

/// Rules over connections in content.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct ConnectionRules {
    /// A `connect a to b` without a connection definition is allowed.
    #[serde(default)]
    pub untyped: bool,
    /// A `connection` usage in content must be typed by an approved connection.
    #[serde(default = "yes")]
    pub typed_by_approved: bool,
}

impl Default for ConnectionRules {
    fn default() -> Self {
        ConnectionRules {
            untyped: false,
            typed_by_approved: true,
        }
    }
}

/// Which references the resolver checks.
#[derive(Debug, Clone, Default, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct NameRules {
    /// A redefinition `:>>` or a subsetting `:>` must name a feature in
    /// scope or inherited. Off by default: an owner ruling. A redefinition
    /// under an element whose own typing failed is never reported twice.
    #[serde(default)]
    pub redefinitions: bool,
}

/// How faults are reported.
#[derive(Debug, Clone, Default, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct ReportRules {
    /// `never`: full triage, the parser recovers at the next member and
    /// every stage runs, so one run shows every fault. `first`: the gate
    /// stops at the first fault of any kind.
    #[serde(default)]
    pub stop: Stop,
}

/// When the gate stops.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stop {
    /// Report every fault.
    #[default]
    Never,
    /// Stop at the first fault.
    First,
}

/// Name forms. `any` accepts every name.
#[derive(Debug, Clone, Default, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct NamingRules {
    /// Form of a definition name: `UpperCamel`, `lowerCamel` or `any`.
    #[serde(default)]
    pub definitions: String,
    /// Form of a usage name.
    #[serde(default)]
    pub usages: String,
    /// Form of a package name.
    #[serde(default)]
    pub packages: String,
}

/// Every content usage typed by `every`, or a specialization of it, is the
/// first target of a `by` statement somewhere in content.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct Coverage {
    /// Qualified name of the definition.
    pub every: String,
    /// The statement keyword: `satisfy`, `verify`, `allocate`.
    pub by: String,
}

/// An approved edge: a connection definition and the definitions its ends may have.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct ApprovedConnection {
    /// Qualified name of the connection definition.
    #[serde(rename = "type")]
    pub def: String,
    /// Qualified name of the definition the first end must be typed by, or `*`.
    #[serde(default = "star")]
    pub from: String,
    /// Qualified name of the definition the second end must be typed by, or `*`.
    #[serde(default = "star")]
    pub to: String,
}

fn yes() -> bool {
    true
}
fn star() -> String {
    "*".into()
}

impl Policy {
    /// Read and parse a policy file. A file that does not read or does not
    /// parse is a `Code::Config` diagnostic, with the text of the operating
    /// system or of the TOML parser as a note.
    ///
    /// # Errors
    ///
    /// The file does not read, or its text is not a policy.
    pub fn load(path: &std::path::Path) -> Result<Policy, Box<Diagnostic>> {
        let fault = |e: String| {
            Box::new(
                Diagnostic::file(
                    Code::Config,
                    "",
                    format!("policy \"{}\" does not load", path.display()),
                )
                .note_verbatim(e),
            )
        };
        let text = std::fs::read_to_string(path).map_err(|e| fault(e.to_string()))?;
        toml::from_str(&text).map_err(|e| fault(e.to_string()))
    }

    /// Parse policy text. Text that is not a policy is a `Code::Config`
    /// diagnostic, with the text of the TOML parser as a note.
    ///
    /// # Errors
    ///
    /// The text is not a policy: a TOML fault, or a key no table has.
    pub fn parse(text: &str) -> Result<Policy, Box<Diagnostic>> {
        toml::from_str(text).map_err(|e| {
            Box::new(
                Diagnostic::file(Code::Config, "", "the policy text does not parse")
                    .note_verbatim(e.to_string()),
            )
        })
    }

    /// The approved connection whose definition is `def`, by qualified name.
    #[must_use]
    pub fn approved(&self, def: &str) -> Option<&ApprovedConnection> {
        self.approved.iter().find(|a| a.def == def)
    }
}
