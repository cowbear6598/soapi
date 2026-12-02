use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// `unset_secrets` are declared as secrets but have no value on this machine,
    /// which needs a different fix than a variable that is not defined at all.
    #[error("{}", describe_missing(.undefined, .unset_secrets))]
    MissingVars { undefined: Vec<String>, unset_secrets: Vec<String> },

    #[error("import: {0}")]
    Import(String),

    #[error("secret store: {0}")]
    Secret(String),

    #[error("invalid path: {0}")]
    InvalidPath(String),

    #[error("{0} already exists")]
    AlreadyExists(String),

    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{path}: {message}")]
    Toml { path: PathBuf, message: String },

    #[error("invalid HTTP method: {0}")]
    InvalidMethod(String),

    #[error("invalid URL: {0}")]
    InvalidUrl(String),

    #[error("invalid header {name}: {message}")]
    InvalidHeader { name: String, message: String },

    #[error("pre-request script: {0}")]
    Script(String),

    #[error("request failed: {0}")]
    Http(String),
}

fn describe_missing(undefined: &[String], unset_secrets: &[String]) -> String {
    let mut parts = Vec::new();
    if !undefined.is_empty() {
        parts.push(format!("undefined variable(s): {}", undefined.join(", ")));
    }
    if !unset_secrets.is_empty() {
        parts.push(format!("secret(s) with no value on this machine: {}", unset_secrets.join(", ")));
    }
    parts.join("; ")
}
