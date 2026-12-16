//! The policy a repository declares over the `SysML` v2 standard: which
//! directories hold what, which element kinds content may use, whether
//! metadata is allowed, and which connection types are approved edges.
//!
//! The policy is a TOML file. Every list is an allow-list: an empty or
//! absent list permits everything of that sort.

use serde::Deserialize;

/// The whole policy file.
#[derive(Debug, Clone, Default, Deserialize)]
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
    /// The approved edges: `[[connection]]` tables.
    #[serde(default, rename = "connection")]
    pub approved: Vec<ApprovedConnection>,
}

/// Rules over expressions in content.
#[derive(Debug, Clone, Deserialize)]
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
}

impl Default for ExpressionRules {
    fn default() -> Self {
        ExpressionRules {
            names: true,
            operators: vec![],
            functions: vec![],
            max_depth: 0,
        }
    }
}

/// Which directories hold what.
#[derive(Debug, Clone, Default, Deserialize)]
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
#[derive(Debug, Clone, Default, Deserialize)]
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
}

/// Rules over connections in content.
#[derive(Debug, Clone, Deserialize)]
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

/// An approved edge: a connection definition and the definitions its ends may have.
#[derive(Debug, Clone, Deserialize)]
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
    /// Read and parse a policy file.
    pub fn load(path: &std::path::Path) -> Result<Policy, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Policy::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Parse policy text.
    pub fn parse(text: &str) -> Result<Policy, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// The approved connection whose definition is `def`, by qualified name.
    #[must_use]
    pub fn approved(&self, def: &str) -> Option<&ApprovedConnection> {
        self.approved.iter().find(|a| a.def == def)
    }
}
