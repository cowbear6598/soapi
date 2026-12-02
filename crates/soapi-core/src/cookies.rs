use std::sync::RwLock;

use cookie_store::{CookieDomain, CookieExpiration, CookieStore, RawCookie};
use reqwest::Url;
use reqwest::header::HeaderValue;
use serde::Serialize;

/// The in-memory cookie jar behind the client. Unlike reqwest's own `Jar`, it can
/// list what it holds, so the app can show it. Nothing is written to disk.
#[derive(Debug, Default)]
pub struct CookieJar(RwLock<CookieStore>);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CookieInfo {
    pub domain: String,
    pub path: String,
    pub name: String,
    pub value: String,
    /// Unix seconds; `None` lasts until the app quits or the jar is cleared.
    pub expires: Option<i64>,
    pub secure: bool,
    pub http_only: bool,
}

impl CookieJar {
    /// Unexpired cookies, grouped by domain.
    pub fn list(&self) -> Vec<CookieInfo> {
        let store = self.0.read().unwrap();
        let mut list: Vec<CookieInfo> = store
            .iter_unexpired()
            .map(|c| CookieInfo {
                domain: match &c.domain {
                    CookieDomain::HostOnly(d) | CookieDomain::Suffix(d) => d.clone(),
                    _ => String::new(),
                },
                path: String::from(&c.path),
                name: c.name().to_string(),
                value: c.value().to_string(),
                expires: match &c.expires {
                    CookieExpiration::AtUtc(at) => Some(at.unix_timestamp()),
                    CookieExpiration::SessionEnd => None,
                },
                secure: c.secure().unwrap_or(false),
                http_only: c.http_only().unwrap_or(false),
            })
            .collect();
        list.sort_by(|a, b| (&a.domain, &a.path, &a.name).cmp(&(&b.domain, &b.path, &b.name)));
        list
    }

    pub fn remove(&self, domain: &str, path: &str, name: &str) {
        self.0.write().unwrap().remove(domain, path, name);
    }

    pub fn clear(&self) {
        self.0.write().unwrap().clear();
    }
}

impl reqwest::cookie::CookieStore for CookieJar {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let cookies = headers
            .filter_map(|v| std::str::from_utf8(v.as_bytes()).ok())
            .filter_map(|s| RawCookie::parse(s.to_string()).ok());
        self.0.write().unwrap().store_response_cookies(cookies, url);
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let store = self.0.read().unwrap();
        let header = store.get_request_values(url).map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; ");
        if header.is_empty() { None } else { HeaderValue::from_str(&header).ok() }
    }
}
