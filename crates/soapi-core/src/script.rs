//! Scripts run in an embedded QuickJS with no network, file or app access, under
//! a time and memory limit. Request files can come from anyone (a cloned repo),
//! so a script can only read and set variables, log, and call the helpers below.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use rquickjs::context::EvalOptions;
use rquickjs::{CaughtError, Context, Ctx, Function, Object, Promise, Runtime};
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::{Error, Result};

pub(crate) const TIME_LIMIT: Duration = Duration::from_secs(5);
const MEMORY_LIMIT: usize = 64 * 1024 * 1024;
/// Names the user's code in stack traces.
const SCRIPT_FILE: &str = "pre-request";

pub struct ScriptRun {
    pub vars: HashMap<String, String>,
    pub logs: Vec<String>,
}

/// Builds the `vars`, `jwt`, `soapi` and `console` globals from the native functions.
/// Keep in sync with ui/src/lib/scriptComplete.ts.
const PRELUDE: &str = r#"
(() => {
  const n = globalThis.__native
  delete globalThis.__native
  const text = (v) => (typeof v === 'string' ? v : JSON.stringify(v))
  const show = (v) => (typeof v === 'string' ? v : v instanceof Error ? String(v) : JSON.stringify(v, null, 2) ?? String(v))
  globalThis.vars = Object.freeze({
    get: (name) => n.get(String(name)),
    has: (name) => n.get(String(name)) !== undefined,
    set: (name, value) => n.set(String(name), value == null ? '' : text(value)),
    unset: (name) => n.unset(String(name)),
  })
  globalThis.jwt = Object.freeze({
    /** HS256/384/512 take a secret; RS*, PS*, ES256/384 and EdDSA take a PEM private key. */
    sign(payload, key, options = {}) {
      // Usually `vars.get('secret')`: undefined means the variable isn't set, not a key named "undefined".
      if (key == null || key === '') throw new Error('jwt.sign: the key is empty; is the variable set in the selected environment?')
      const alg = options.alg ?? 'HS256'
      const header = { alg, typ: 'JWT', ...(options.header ?? {}) }
      return n.jwt(alg, String(key), text(header), text(payload))
    },
  })
  globalThis.soapi = Object.freeze({
    base64: (s) => n.base64(String(s), 'base64'),
    base64url: (s) => n.base64(String(s), 'base64url'),
    hash: (alg, data, encoding = 'hex') => n.hash(String(alg), String(data), String(encoding)),
    hmac: (alg, key, data, encoding = 'hex') => n.hmac(String(alg), String(key), String(data), String(encoding)),
    uuid: () => n.uuid(),
  })
  const log = (...args) => n.log(args.map(show).join(' '))
  globalThis.console = Object.freeze({ log, info: log, warn: log, error: log, debug: log })
})()
"#;

/// Runs `script` with `vars` and returns them as the script left them.
///
/// The script may add variables but not change or remove the ones in `vars`
/// (the environment's): otherwise a script in a shared request file could quietly
/// point `{{base_url}}` elsewhere while the URL bar still looks the same.
pub fn run(script: &str, vars: HashMap<String, String>) -> Result<ScriptRun> {
    let runtime = Runtime::new().map_err(|e| Error::Script(e.to_string()))?;
    runtime.set_memory_limit(MEMORY_LIMIT);
    runtime.set_max_stack_size(1024 * 1024);
    let deadline = Instant::now() + TIME_LIMIT;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));
    let context = Context::full(&runtime).map_err(|e| Error::Script(e.to_string()))?;

    let fixed: HashSet<String> = vars.keys().cloned().collect();
    let vars = Rc::new(RefCell::new(vars));
    let logs = Rc::new(RefCell::new(Vec::new()));

    context
        .with(|ctx| -> Result<()> {
            let caught = |e: rquickjs::Error| Error::Script(describe(&ctx, e, deadline));
            install_natives(&ctx, vars.clone(), Rc::new(fixed), logs.clone()).map_err(caught)?;
            ctx.eval::<(), _>(PRELUDE).map_err(caught)?;
            // Wrapped in an async function so `await` works at the top level.
            let wrapped = format!("(async () => {{\n{script}\n}})()");
            let mut options = EvalOptions::default();
            options.strict = false;
            options.filename = Some(SCRIPT_FILE.into());
            let promise: Promise = ctx.eval_with_options(wrapped, options).map_err(caught)?;
            match promise.finish::<()>() {
                Ok(()) => Ok(()),
                Err(rquickjs::Error::WouldBlock) => Err(Error::Script(
                    "the script is still waiting for something that never finishes (nothing here runs asynchronously)".into(),
                )),
                Err(e) => Err(caught(e)),
            }
        })
        .map_err(|e| with_logs(e, &logs.borrow()))?;

    Ok(ScriptRun { vars: vars.take(), logs: logs.take() })
}

/// Logs are the main way to debug a failing script, so they ride along with its error.
fn with_logs(e: Error, logs: &[String]) -> Error {
    match e {
        Error::Script(msg) if !logs.is_empty() => Error::Script(format!("{msg}\n\nconsole:\n{}", logs.join("\n"))),
        other => other,
    }
}

fn describe(ctx: &Ctx<'_>, e: rquickjs::Error, deadline: Instant) -> String {
    if Instant::now() > deadline {
        return format!("stopped after {} seconds", TIME_LIMIT.as_secs());
    }
    match CaughtError::from_error(ctx, e) {
        CaughtError::Exception(ex) => {
            let message = ex.message().unwrap_or_default();
            // Skip the prelude's frames: the line worth showing is in the user's script.
            let stack = ex.stack().unwrap_or_default();
            let at = stack.lines().find(|l| l.contains(&format!("({SCRIPT_FILE}:")));
            match at.and_then(script_line) {
                Some(line) => format!("{message} (line {line})"),
                None => message,
            }
        }
        CaughtError::Value(v) => format!("threw {v:?}"),
        CaughtError::Error(e) => e.to_string(),
    }
}

/// `at <anonymous> (pre-request:3:9)` → line 2 of the user's script (the wrapper adds a line above it).
fn script_line(frame: &str) -> Option<usize> {
    let mut parts = frame.trim().trim_end_matches(')').rsplit(':');
    let _column = parts.next()?;
    let line: usize = parts.next()?.parse().ok()?;
    line.checked_sub(1).filter(|l| *l > 0)
}

/// Evaluates `$body` with `$D` naming the digest `$alg` picks ("sha256" or "SHA-256", …);
/// `None` for any other name.
macro_rules! with_digest {
    ($alg:expr, $D:ident => $body:expr) => {
        match $alg.to_ascii_lowercase().replace('-', "").as_str() {
            "sha256" => { type $D = Sha256; Some($body) }
            "sha384" => { type $D = Sha384; Some($body) }
            "sha512" => { type $D = Sha512; Some($body) }
            _ => None,
        }
    };
}

fn install_natives<'js>(
    ctx: &Ctx<'js>,
    vars: Rc<RefCell<HashMap<String, String>>>,
    fixed: Rc<HashSet<String>>,
    logs: Rc<RefCell<Vec<String>>>,
) -> rquickjs::Result<()> {
    let n = Object::new(ctx.clone())?;
    let (get, set, unset) = (vars.clone(), vars.clone(), vars);
    let fixed_too = fixed.clone();
    n.set("get", Function::new(ctx.clone(), move |name: String| get.borrow().get(&name).cloned())?)?;
    n.set("set", Function::new(ctx.clone(), move |c: Ctx<'js>, name: String, value: String| {
        not_fixed(&c, &fixed, &name)?;
        set.borrow_mut().insert(name, value);
        Ok::<_, rquickjs::Error>(())
    })?)?;
    n.set("unset", Function::new(ctx.clone(), move |c: Ctx<'js>, name: String| {
        not_fixed(&c, &fixed_too, &name)?;
        unset.borrow_mut().remove(&name);
        Ok::<_, rquickjs::Error>(())
    })?)?;
    n.set("log", Function::new(ctx.clone(), move |line: String| logs.borrow_mut().push(line))?)?;
    n.set("uuid", Function::new(ctx.clone(), || uuid::Uuid::new_v4().to_string())?)?;
    n.set("base64", Function::new(ctx.clone(), |c: Ctx<'js>, s: String, enc: String| encoded(&c, s.as_bytes(), &enc))?)?;
    n.set("hash", Function::new(ctx.clone(), |c: Ctx<'js>, alg: String, data: String, enc: String| {
        let digest = with_digest!(alg, D => D::digest(data.as_bytes()).to_vec()).ok_or_else(|| unsupported(&c, &alg))?;
        encoded(&c, &digest, &enc)
    })?)?;
    n.set("hmac", Function::new(ctx.clone(), |c: Ctx<'js>, alg: String, key: String, data: String, enc: String| {
        let mac = with_digest!(alg, D => {
            let mut mac = <Hmac<D> as KeyInit>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
            mac.update(data.as_bytes());
            mac.finalize().into_bytes().to_vec()
        })
        .ok_or_else(|| unsupported(&c, &alg))?;
        encoded(&c, &mac, &enc)
    })?)?;
    n.set("jwt", Function::new(ctx.clone(), |c: Ctx<'js>, alg: String, key: String, header: String, claims: String| {
        sign_jwt(&alg, &key, &header, &claims).map_err(|msg| throw(&c, format!("jwt.sign: {msg}")))
    })?)?;
    ctx.globals().set("__native", n)
}

fn not_fixed(ctx: &Ctx<'_>, fixed: &HashSet<String>, name: &str) -> rquickjs::Result<()> {
    match fixed.contains(name) {
        true => Err(throw(ctx, format!("{name} comes from the environment and can't be changed by a script; set a different name"))),
        false => Ok(()),
    }
}

fn throw(ctx: &Ctx<'_>, message: String) -> rquickjs::Error {
    rquickjs::Exception::throw_message(ctx, &message)
}

fn unsupported(ctx: &Ctx<'_>, alg: &str) -> rquickjs::Error {
    throw(ctx, format!("unsupported algorithm {alg:?}; use sha256, sha384 or sha512"))
}

fn encoded(ctx: &Ctx<'_>, bytes: &[u8], encoding: &str) -> rquickjs::Result<String> {
    match encoding {
        "hex" => Ok(bytes.iter().map(|b| format!("{b:02x}")).collect()),
        "base64" => Ok(STANDARD.encode(bytes)),
        "base64url" => Ok(URL_SAFE_NO_PAD.encode(bytes)),
        _ => Err(throw(ctx, format!("unsupported encoding {encoding:?}; use hex, base64 or base64url"))),
    }
}

fn sign_jwt(alg: &str, key: &str, header: &str, claims: &str) -> std::result::Result<String, String> {
    use jsonwebtoken::{Algorithm, AlgorithmFamily, EncodingKey};
    let algorithm: Algorithm = alg.parse().map_err(|_| format!("unknown algorithm {alg:?}"))?;
    let key_bytes = key.as_bytes();
    let key = match algorithm.family() {
        AlgorithmFamily::Hmac => EncodingKey::from_secret(key_bytes),
        AlgorithmFamily::Rsa => EncodingKey::from_rsa_pem(key_bytes),
        AlgorithmFamily::Ec => EncodingKey::from_ec_pem(key_bytes),
        AlgorithmFamily::Ed => EncodingKey::from_ed_pem(key_bytes),
    }
    .map_err(|e| format!("invalid key for {alg}: {e}"))?;
    // Built by hand rather than with `jsonwebtoken::encode` so the header and claims keep the
    // script's key order and any extra header fields exactly as written.
    let message = format!("{}.{}", URL_SAFE_NO_PAD.encode(header), URL_SAFE_NO_PAD.encode(claims));
    let signature = jsonwebtoken::crypto::sign(message.as_bytes(), &key, algorithm).map_err(|e| e.to_string())?;
    Ok(format!("{message}.{signature}"))
}
