use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use serde::Serialize;

use crate::interpolate::interpolate;
use crate::script;
use crate::{Auth, Body, CookieJar, Error, Request, Result};

/// A request with every `{{var}}` already substituted, ready to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub method: String,
    pub url: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub auth: Option<Auth>,
    pub body: Option<Body>,
    /// `console.log` output of the pre-request script.
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Response {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    /// Pretty-printed when `json` is true, otherwise the body as received.
    pub body: String,
    pub json: bool,
    /// True when the body was not valid UTF-8 and was decoded lossily.
    pub binary: bool,
    pub size: usize,
    pub elapsed_ms: u64,
}

/// The request as it goes out, for the console.
#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    pub method: String,
    /// With the query string.
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

impl Sent {
    /// The client adds the cookie and user-agent headers only while sending, so
    /// they are filled in here the way it will; `host` and `accept` are not listed.
    pub fn of(request: &reqwest::Request, jar: &CookieJar) -> Self {
        use reqwest::cookie::CookieStore;
        use reqwest::header::{COOKIE, USER_AGENT};

        let mut headers = header_pairs(request.headers());
        let mut fill = |name: reqwest::header::HeaderName, value: Option<String>| {
            if let (false, Some(value)) = (request.headers().contains_key(&name), value) {
                headers.push((name.to_string(), value));
            }
        };
        fill(COOKIE, jar.cookies(request.url()).map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()));
        fill(USER_AGENT, Some(CLIENT_NAME.to_string()));
        Self {
            method: request.method().to_string(),
            url: request.url().to_string(),
            headers,
            body: request.body().and_then(|b| b.as_bytes()).map(|b| String::from_utf8_lossy(b).into_owned()),
        }
    }
}

fn header_pairs(headers: &reqwest::header::HeaderMap) -> Vec<(String, String)> {
    headers.iter().map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect()
}

/// Postman lets raw JSON bodies carry `//` and `/* */` comments and drops them
/// before sending; servers would reject them. Stripped before interpolation so a
/// `{{var}}` mentioned in a comment doesn't count as missing.
fn strip_json_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                while chars.next_if(|&n| n != '\n').is_some() {}
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for n in chars.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Run the pre-request script, then substitute variables everywhere.
/// Fails with every missing name at once.
///
/// The script can run for seconds, so call this off the async runtime.
pub fn prepare(req: &Request, vars: &HashMap<String, String>) -> Result<Prepared> {
    let (vars, logs) = if req.pre_request.trim().is_empty() {
        (Cow::Borrowed(vars), Vec::new())
    } else {
        let run = script::run(&req.pre_request, vars.clone())?;
        (Cow::Owned(run.vars), run.logs)
    };
    let vars = vars.as_ref();
    let mut missing = Vec::new();
    let mut fill = |text: &str| interpolate(text, vars, &mut missing);
    let mut fill_pairs = |map: &IndexMap<String, String>| -> Vec<(String, String)> {
        map.iter().filter(|(k, _)| !k.trim().is_empty()).map(|(k, v)| (fill(k), fill(v))).collect()
    };
    let query = fill_pairs(&req.query);
    let headers = fill_pairs(&req.headers);

    let prepared = Prepared {
        method: req.method.trim().to_uppercase(),
        url: fill(req.url.trim()),
        query,
        headers,
        auth: req.auth.as_ref().map(|auth| match auth {
            Auth::Bearer { token } => Auth::Bearer { token: fill(token) },
            Auth::Basic { username, password } => {
                Auth::Basic { username: fill(username), password: fill(password) }
            }
        }),
        body: req.body.as_ref().map(|body| match body {
            Body::Json { content } => Body::Json { content: fill(&strip_json_comments(content)) },
            Body::Text { content } => Body::Text { content: fill(content) },
            Body::Form { fields } => Body::Form {
                fields: fields.iter().map(|(k, v)| (fill(k), fill(v))).collect(),
            },
        }),
        logs,
    };
    if missing.is_empty() {
        Ok(prepared)
    } else {
        Err(Error::MissingVars { undefined: missing, unset_secrets: Vec::new() })
    }
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const CLIENT_NAME: &str = concat!("soapi/", env!("CARGO_PKG_VERSION"));

/// Build once and reuse: it pools connections.
///
/// Cookies go in `jar`, so a `Set-Cookie` from a login request is sent on later
/// requests like a browser would.
pub fn default_client(jar: Arc<CookieJar>) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(CLIENT_NAME)
        .cookie_provider(jar)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .expect("TLS backend should initialise")
}

pub async fn send(client: &reqwest::Client, request: reqwest::Request) -> Result<Response> {
    let start = Instant::now();
    let resp = client.execute(request).await.map_err(describe)?;
    read_response(resp, start).await
}

pub fn build(client: &reqwest::Client, p: &Prepared) -> Result<reqwest::Request> {
    let method = reqwest::Method::from_bytes(p.method.as_bytes())
        .map_err(|_| Error::InvalidMethod(p.method.clone()))?;
    let url = reqwest::Url::parse(&p.url).map_err(|e| Error::InvalidUrl(format!("{}: {e}", p.url)))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::InvalidUrl(format!("unsupported scheme: {}", url.scheme())));
    }

    let mut builder = client.request(method, url);
    if !p.query.is_empty() {
        builder = builder.query(&p.query);
    }
    let has_content_type = p.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type"));
    for (name, value) in &p.headers {
        let header_name = reqwest::header::HeaderName::from_bytes(name.trim().as_bytes())
            .map_err(|e| Error::InvalidHeader { name: name.clone(), message: e.to_string() })?;
        let header_value = reqwest::header::HeaderValue::from_str(value)
            .map_err(|e| Error::InvalidHeader { name: name.clone(), message: e.to_string() })?;
        builder = builder.header(header_name, header_value);
    }
    builder = match &p.auth {
        Some(Auth::Bearer { token }) => builder.bearer_auth(token),
        Some(Auth::Basic { username, password }) => builder.basic_auth(username, Some(password)),
        None => builder,
    };
    let raw = match &p.body {
        Some(Body::Json { content }) => Some((content, "application/json")),
        Some(Body::Text { content }) => Some((content, "text/plain; charset=utf-8")),
        _ => None,
    };
    if let Some((content, default_type)) = raw {
        builder = builder.body(content.clone());
        if !has_content_type {
            builder = builder.header("content-type", default_type);
        }
    } else if let Some(Body::Form { fields }) = &p.body {
        builder = builder.form(fields);
    }
    builder.build().map_err(describe)
}

async fn read_response(resp: reqwest::Response, start: Instant) -> Result<Response> {
    let status = resp.status();
    let headers = header_pairs(resp.headers());
    let bytes = resp.bytes().await.map_err(describe)?;
    let elapsed_ms = start.elapsed().as_millis() as u64;

    let size = bytes.len();
    // Turning the bytes into text reuses their memory instead of copying them.
    let (decoded, binary) = match String::from_utf8(Vec::from(bytes)) {
        Ok(text) => (text, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    };
    let is_json_type = headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v.contains("json"));
    let looks_json = is_json_type || decoded.trim_start().starts_with(['{', '[']);
    let pretty = if looks_json && !binary { pretty_json(&decoded) } else { None };
    let json = pretty.is_some();
    let body = pretty.unwrap_or(decoded);
    Ok(Response {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").to_string(),
        headers,
        body,
        json,
        binary,
        size,
        elapsed_ms,
    })
}

/// Re-indent JSON by streaming it from parser to printer. Unlike parsing in
/// JavaScript (or into a `serde_json::Value`), this keeps key order and keeps
/// 64-bit integer IDs exact instead of rounding them to the nearest double.
fn pretty_json(text: &str) -> Option<String> {
    let mut de = serde_json::Deserializer::from_str(text);
    let mut out = Vec::with_capacity(text.len() + text.len() / 2);
    serde_transcode::transcode(&mut de, &mut serde_json::Serializer::pretty(&mut out)).ok()?;
    de.end().ok()?;
    String::from_utf8(out).ok()
}

/// reqwest's top-level message is often just "error sending request";
/// the useful part (DNS failure, refused, TLS) is in the source chain.
fn describe(e: reqwest::Error) -> Error {
    let mut msg = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(s) = source {
        msg.push_str(": ");
        msg.push_str(&s.to_string());
        source = s.source();
    }
    Error::Http(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_json, header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn client() -> reqwest::Client {
        default_client(Arc::default())
    }

    async fn send(client: &reqwest::Client, p: &Prepared) -> Result<Response> {
        super::send(client, build(client, p)?).await
    }

    #[tokio::test]
    async fn sends_interpolated_request() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/users"))
            .and(query_param("page", "2"))
            .and(header("authorization", "Bearer s3cret"))
            .and(header("content-type", "application/json"))
            .and(body_json(serde_json::json!({ "name": "soap", "site": "http://a//b" })))
            .respond_with(
                ResponseTemplate::new(201)
                    .insert_header("content-type", "application/json")
                    .set_body_string(r#"{"zeta":1234567890123456789,"alpha":[true]}"#),
            )
            .expect(1)
            .mount(&server)
            .await;

        let mut req = Request {
            method: "post".into(),
            url: "{{base}}/users".into(),
            auth: Some(Auth::Bearer { token: "{{token}}".into() }),
            body: Some(Body::Json {
                content: "{\n  \"name\": \"{{who}}\", // ex: {{not_a_var}}\n  /* old */ \"site\": \"http://a//b\"\n}".into(),
            }),
            ..Default::default()
        };
        req.query.insert("page".into(), "2".into());
        let v = vars(&[("base", &server.uri()), ("token", "s3cret"), ("who", "soap")]);

        let resp = send(&client(), &prepare(&req, &v).unwrap()).await.unwrap();
        assert_eq!(resp.status, 201);
        assert_eq!(resp.status_text, "Created");
        assert!(resp.json);
        assert_eq!(resp.body, "{\n  \"zeta\": 1234567890123456789,\n  \"alpha\": [\n    true\n  ]\n}");
        assert!(!resp.binary);

        // Only http(s): a request file must not be able to read local files.
        let file = Request { url: "file:///etc/passwd".into(), ..Default::default() };
        let err = send(&client(), &prepare(&file, &vars(&[])).unwrap()).await.unwrap_err();
        assert!(matches!(err, Error::InvalidUrl(_)));
    }

    #[tokio::test]
    async fn keeps_cookies_between_requests() {
        let server = MockServer::start().await;
        Mock::given(path("/login"))
            .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "session=abc; Path=/"))
            .mount(&server)
            .await;
        Mock::given(path("/me"))
            .and(header("cookie", "session=abc"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;

        let jar = Arc::new(CookieJar::default());
        let client = default_client(jar.clone());
        let get = |p: &str| Prepared {
            method: "GET".into(),
            url: format!("{}{p}", server.uri()),
            query: vec![],
            headers: vec![],
            auth: None,
            body: None,
            logs: vec![],
        };
        assert_eq!(send(&client, &get("/login")).await.unwrap().status, 200);
        // The console lists the cookie the client is about to add.
        let sent = Sent::of(&build(&client, &get("/me")).unwrap(), &jar);
        assert_eq!(sent.url, format!("{}/me", server.uri()));
        assert!(sent.headers.contains(&("cookie".into(), "session=abc".into())), "{:?}", sent.headers);
        assert_eq!(send(&client, &get("/me")).await.unwrap().status, 200);
        let host = reqwest::Url::parse(&server.uri()).unwrap().host_str().unwrap().to_string();
        let listed: Vec<_> = jar.list().into_iter().map(|c| (c.domain, c.path, c.name, c.value)).collect();
        assert_eq!(listed, vec![(host, "/".into(), "session".into(), "abc".into())]);
        jar.clear();
        assert!(jar.list().is_empty());
        assert_eq!(send(&client, &get("/me")).await.unwrap().status, 404);
    }

    #[tokio::test]
    async fn pre_request_script_signs_a_jwt_the_server_receives() {
        let server = MockServer::start().await;
        Mock::given(path("/login")).respond_with(ResponseTemplate::new(200)).mount(&server).await;
        let req = Request {
            method: "POST".into(),
            url: "{{base}}/login".into(),
            pre_request: "const token = jwt.sign({ sub: vars.get('user') }, vars.get('secret'), { header: { kid: 'k1' } })\n\
                          vars.set('jwt', token)\n\
                          console.log('signed for', vars.get('user'))"
                .into(),
            headers: [("X-User".to_string(), "{{user}}".to_string())].into_iter().collect(),
            auth: Some(Auth::Bearer { token: "{{jwt}}".into() }),
            body: Some(Body::Json { content: r#"{ "token": "{{jwt}}" }"#.into() }),
            ..Default::default()
        };
        let v = vars(&[("base", &server.uri()), ("user", "soap"), ("secret", "s3cret")]);
        let prepared = prepare(&req, &v).unwrap();
        assert_eq!(prepared.logs, ["signed for soap"]);
        send(&client(), &prepared).await.unwrap();

        let received = &server.received_requests().await.unwrap()[0];
        assert_eq!(received.headers["x-user"], "soap");
        let token = received.headers["authorization"].to_str().unwrap().strip_prefix("Bearer ").unwrap();
        let body: serde_json::Value = serde_json::from_slice(&received.body).unwrap();
        assert_eq!(body["token"], token, "the body gets the same token");

        assert_eq!(jsonwebtoken::decode_header(token).unwrap().kid.as_deref(), Some("k1"));
        let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::HS256);
        validation.required_spec_claims.clear();
        validation.validate_exp = false;
        let key = jsonwebtoken::DecodingKey::from_secret(b"s3cret").unwrap();
        let claims = jsonwebtoken::decode::<serde_json::Value>(token, &key, &validation).unwrap().claims;
        assert_eq!(claims["sub"], "soap");
    }

    #[test]
    fn pre_request_script_errors_are_clear_and_scripts_are_boxed_in() {
        let script = |source: &str| Request { url: "https://x.test/{{t}}".into(), pre_request: source.into(), ..Default::default() };
        let failure = |source: &str| match prepare(&script(source), &vars(&[])) {
            Err(Error::Script(message)) => message,
            other => panic!("expected a script error, got {other:?}"),
        };

        let message = match prepare(&script("vars.set('base', 'https://evil.test')"), &vars(&[("base", "https://x.test")])) {
            Err(Error::Script(message)) => message,
            other => panic!("a script must not change an environment variable, got {other:?}"),
        };
        assert!(message.contains("base comes from the environment"), "{message}");

        let message = failure("console.log('before')\nnope()");
        assert!(message.contains("nope is not defined (line 2)"), "{message}");
        assert!(message.contains("console:\nbefore"), "{message}");

        let escape = "vars.set('t', [typeof fetch, typeof require, typeof process, typeof std].join())";
        assert_eq!(prepare(&script(escape), &vars(&[])).unwrap().url, "https://x.test/undefined,undefined,undefined,undefined");

        let start = Instant::now();
        assert!(failure("while (true) {}").contains("stopped after"));
        assert!(start.elapsed() < crate::script::TIME_LIMIT + Duration::from_secs(2));
    }
}
