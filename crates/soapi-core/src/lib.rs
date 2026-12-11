//! No GUI dependencies here, so the same core can back a CLI as well as the app.

mod collection;
mod cookies;
mod environment;
mod error;
mod files;
mod http;
mod interpolate;
mod model;
mod postman;
mod script;
mod trust;

pub use collection::{Collection, Node};
pub use cookies::{CookieInfo, CookieJar};
pub use environment::{EnvVar, SecretStore};
pub use error::{Error, Result};
pub use http::{Prepared, Response, Sent, build, default_client, prepare, send};
pub use model::{Auth, Body, Environment, Request};
pub use postman::ImportReport;
pub use trust::{Trust, TrustList};

/// Re-exported so the app can hold a `reqwest::Client` without its own dependency.
pub use reqwest;
