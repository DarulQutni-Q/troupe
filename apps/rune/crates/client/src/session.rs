//! Signed HTTP device sessions: React's `lib/device-session.ts`.
//!
//! A host that authenticates this client by its device key (`Config::device`, no legacy token,
//! no host-local credential) admits HTTP only with a short-lived session bearer. The client
//! asks `POST /api/auth/session/challenge`, signs the nonce with the same device key the `/ws`
//! sign-in uses (the `http` carrier transcript), and trades it at `POST /api/auth/session` for a
//! bearer the host keeps for five minutes. The bearer is cached by the origin that issued it,
//! reused until 30 s before it expires, and refreshed once when a request is refused with a 401
//! that is not a device-trust code; that request is then sent once more.
//!
//! A session is only ever sent to the origin that issued it: the cache is keyed by the
//! config's origin, and the exchange and the request both go to that origin. The bearer, the
//! credential and the signature are never logged.
//!
//! The flow is written once, as `async` over [`Exchange`]: the browser awaits real `fetch`es
//! and WebCrypto signing, while native's exchange is blocking, so its futures are always ready
//! and [`block_on`] drives them without an executor.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;

use serde_json::{Value, json};
use troupe_protocol::ws::AuthChallenge;

use crate::device::{
    DeviceKeyRecord, WEBCRYPTO_SIGNATURE_PENDING, device_refusal_kind, sign_device_challenge,
    transcript,
};
use crate::http::HttpError;
use crate::machine::Config;

pub const CHALLENGE_PATH: &str = "/api/auth/session/challenge";
pub const SESSION_PATH: &str = "/api/auth/session";
/// How long before its expiry a session is replaced (React's `REFRESH_MARGIN_MS`).
pub const REFRESH_MARGIN_MS: u64 = 30_000;
/// After an exchange fails for a reason other than device trust (a host without the session
/// routes, an expired Connect edge session, no credential for this host), requests go without
/// a session for this long instead of each asking again.
pub const EXCHANGE_BACKOFF_MS: u64 = 30_000;

/// One issued session. The bearer is a secret and never printed.
#[derive(Clone)]
struct Cached {
    bearer: String,
    refresh_at_ms: u64,
}

/// Sessions by the origin that issued them.
#[derive(Default)]
pub struct Sessions {
    by_origin: Mutex<HashMap<String, Cached>>,
    /// When each origin may be asked for a session again after a failed exchange.
    backoff: Mutex<HashMap<String, u64>>,
}

impl std::fmt::Debug for Sessions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sessions(..)")
    }
}

/// The process's sessions, shared by every request the transports send.
pub fn global() -> &'static Sessions {
    static SESSIONS: std::sync::OnceLock<Sessions> = std::sync::OnceLock::new();
    SESSIONS.get_or_init(Sessions::default)
}

/// The transport the exchange runs on, bound to one origin (and the Connect edge header on a
/// relay route).
pub trait Exchange {
    /// Held while one exchange runs, so concurrent native requests share one session.
    type Guard;
    fn guard(&self) -> Self::Guard;
    fn now_ms(&self) -> u64;
    /// `POST path` on the origin with a JSON body: `(status, body)`, or a network error.
    fn post(&self, path: &str, body: Option<String>) -> impl Future<Output = Result<(u16, Vec<u8>), String>>;
    /// Sign `transcript` with a non-extractable platform key (the browser's WebCrypto key).
    fn sign_external(&self, public_spki: &str, transcript: &str) -> impl Future<Output = Option<String>>;
}

/// Whether `config` authenticates HTTP with a device session: a device-authenticated host
/// with no legacy token and no host-local credential. Every other config keeps its headers.
#[must_use]
pub fn uses_session(config: &Config) -> bool {
    config.device.is_some() && config.token.is_none() && config.host_local.is_none()
}

/// A device-trust or administrator refusal: its handling stays with the caller, and a session
/// refresh would not change it (React's `isDeviceTrustErrorCode`).
#[must_use]
pub fn is_device_trust_code(code: &str) -> bool {
    code == "REMOTE_POLICY_OFF" || device_refusal_kind(code).is_some()
}

/// A 401 whose code is not a device-trust code: the one refusal a fresh session may fix.
#[must_use]
pub fn is_session_refusal(error: &HttpError) -> bool {
    matches!(error, HttpError::Refused { status: 401, code, .. } if !is_device_trust_code(code))
}

/// The `Authorization` header a session bearer goes in.
#[must_use]
pub fn authorization(bearer: &str) -> (String, String) {
    ("Authorization".to_owned(), format!("Bearer {bearer}"))
}

/// The `http(s)://host[:port]` origin of a base URL, `None` for another scheme or one with
/// credentials.
#[must_use]
pub fn origin_of(base_url: &str) -> Option<String> {
    let (scheme, rest) = base_url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{}", authority.to_ascii_lowercase()))
}

/// Send one request through `attempt`, which is handed the session bearer to send (or `None`
/// to send what the config carries). A device-session config gets a bearer first and, on a 401
/// that is not a device-trust code, one refreshed bearer and one more attempt.
pub async fn send<R, E, F, Fut>(
    sessions: &Sessions,
    config: &Config,
    exchange: &E,
    mut attempt: F,
) -> Result<R, HttpError>
where
    E: Exchange,
    F: FnMut(Option<String>) -> Fut,
    Fut: Future<Output = Result<R, HttpError>>,
{
    if !uses_session(config) {
        return attempt(None).await;
    }
    let Some(origin) = origin_of(&config.base_url) else {
        return attempt(None).await;
    };
    let Some(bearer) = sessions.bearer(config, &origin, exchange, None).await? else {
        return attempt(None).await;
    };
    let first = attempt(Some(bearer.clone())).await;
    let code = match &first {
        Err(error @ HttpError::Refused { code, .. }) if is_session_refusal(error) => code.clone(),
        Err(HttpError::Refused { code, .. }) if is_device_trust_code(code) => {
            sessions.forget(&origin, Some(&bearer));
            return first;
        }
        _ => return first,
    };
    log::info!("[client] HTTP device session refused ({code}); refreshing it once");
    match sessions.bearer(config, &origin, exchange, Some(&bearer)).await? {
        Some(next) => attempt(Some(next)).await,
        None => first,
    }
}

impl Sessions {
    fn cached(&self, origin: &str) -> Option<Cached> {
        self.lock().get(origin).cloned()
    }

    /// Drop `origin`'s session (only the one that failed, when given).
    pub fn forget(&self, origin: &str, failed: Option<&str>) {
        let mut sessions = self.lock();
        if failed.is_none_or(|bearer| sessions.get(origin).is_some_and(|c| c.bearer == bearer)) {
            sessions.remove(origin);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Cached>> {
        self.by_origin.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn backoffs(&self) -> std::sync::MutexGuard<'_, HashMap<String, u64>> {
        self.backoff.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn backing_off(&self, origin: &str, now_ms: u64) -> bool {
        self.backoffs().get(origin).is_some_and(|until| now_ms < *until)
    }

    /// A still-fresh session that is not `failed`.
    fn usable(&self, origin: &str, now_ms: u64, failed: Option<&str>) -> Option<String> {
        self.cached(origin)
            .filter(|c| now_ms < c.refresh_at_ms && failed.is_none_or(|f| f != c.bearer))
            .map(|c| c.bearer)
    }

    /// A session for `origin`: the cached one while fresh, else a new one. `Ok(None)` sends
    /// without a bearer (no enrolled credential, or the exchange failed for another reason);
    /// a device-trust refusal of the exchange is the request's refusal.
    async fn bearer<E: Exchange>(
        &self,
        config: &Config,
        origin: &str,
        exchange: &E,
        failed: Option<&str>,
    ) -> Result<Option<String>, HttpError> {
        if let Some(bearer) = self.usable(origin, exchange.now_ms(), failed) {
            return Ok(Some(bearer));
        }
        let Some(auth) = config.device.as_ref() else {
            return Ok(None);
        };
        if !auth.has_stored_credential() {
            return Ok(None);
        }
        let _guard = exchange.guard();
        // Another request may have refreshed it while this one waited.
        if let Some(bearer) = self.usable(origin, exchange.now_ms(), failed) {
            return Ok(Some(bearer));
        }
        if self.backing_off(origin, exchange.now_ms()) {
            return Ok(None);
        }
        let refresh = failed.is_some() || self.cached(origin).is_some();
        self.forget(origin, None);
        match self.issue(auth, origin, exchange).await {
            Ok(issued) => {
                log::info!(
                    "[client] HTTP device session {} for host {} on {origin}, expires at {}",
                    if refresh { "refreshed" } else { "issued" },
                    issued.host_id,
                    issued.expires_at_ms
                );
                let bearer = issued.cached.bearer.clone();
                self.lock().insert(origin.to_owned(), issued.cached);
                self.backoffs().remove(origin);
                Ok(Some(bearer))
            }
            Err(Failure::Refused(error)) => {
                if let HttpError::Refused { code, .. } = &error {
                    log::warn!("[client] HTTP device session refused on {origin}: {code}");
                }
                Err(error)
            }
            Err(Failure::Skipped(code)) => {
                log::warn!(
                    "[client] HTTP device session refresh failed on {origin}: {code}; retrying in {} s",
                    EXCHANGE_BACKOFF_MS / 1000
                );
                self.backoffs().insert(origin.to_owned(), exchange.now_ms() + EXCHANGE_BACKOFF_MS);
                Ok(None)
            }
            Err(Failure::NoCredential) => {
                self.backoffs().insert(origin.to_owned(), exchange.now_ms() + EXCHANGE_BACKOFF_MS);
                Ok(None)
            }
        }
    }

    async fn issue<E: Exchange>(
        &self,
        auth: &crate::DeviceAuth,
        origin: &str,
        exchange: &E,
    ) -> Result<Issued, Failure> {
        let reply = post_json(exchange, CHALLENGE_PATH, None).await?;
        let host_id = text(&reply, "hostId").ok_or(Failure::Skipped("SESSION_CHALLENGE_INVALID".into()))?;
        let nonce = text(&reply, "nonce").ok_or(Failure::Skipped("SESSION_CHALLENGE_INVALID".into()))?;
        let expires_at = reply
            .get("expiresAt")
            .and_then(Value::as_u64)
            .ok_or(Failure::Skipped("SESSION_CHALLENGE_INVALID".into()))?;
        let Some(record) = auth.enrolled_record(&host_id) else {
            log::info!("[client] no device credential for host {host_id} on {origin}; HTTP goes without a session");
            return Err(Failure::NoCredential);
        };
        let body = session_request(exchange, &record, &host_id, &nonce, expires_at).await?;
        let issued_at = exchange.now_ms();
        let reply = post_json(exchange, SESSION_PATH, Some(body.to_string())).await?;
        let bearer = text(&reply, "session").ok_or(Failure::Skipped("SESSION_REPLY_INVALID".into()))?;
        let expires_at_ms = reply
            .get("expiresAt")
            .and_then(Value::as_u64)
            .ok_or(Failure::Skipped("SESSION_REPLY_INVALID".into()))?;
        Ok(Issued {
            cached: Cached {
                bearer,
                refresh_at_ms: refresh_at(issued_at, expires_at_ms),
            },
            host_id,
            expires_at_ms,
        })
    }
}

/// When a session issued at `issued_at` is replaced: 30 s before it expires, or a fifth of
/// its life for a shorter one (React's `computeRefreshAt`).
#[must_use]
pub fn refresh_at(issued_at_ms: u64, expires_at_ms: u64) -> u64 {
    let lifetime = expires_at_ms.saturating_sub(issued_at_ms);
    expires_at_ms - REFRESH_MARGIN_MS.min(lifetime / 5)
}

struct Issued {
    cached: Cached,
    host_id: String,
    expires_at_ms: u64,
}

enum Failure {
    /// A device-trust refusal: the request reports it.
    Refused(HttpError),
    /// Any other failure, by code: the request goes without a session.
    Skipped(String),
    NoCredential,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

async fn post_json<E: Exchange>(exchange: &E, path: &str, body: Option<String>) -> Result<Value, Failure> {
    let (status, bytes) = exchange.post(path, body).await.map_err(|_| Failure::Skipped("NETWORK".into()))?;
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Ok(value);
    }
    let code = text(&value, "code").unwrap_or_else(|| format!("HTTP_{status}"));
    if is_device_trust_code(&code) {
        let message = text(&value, "error").unwrap_or_else(|| code.clone());
        return Err(Failure::Refused(HttpError::Refused { status, code, message }));
    }
    Err(Failure::Skipped(code))
}

/// The signed `POST /api/auth/session` body for one challenge.
async fn session_request<E: Exchange>(
    exchange: &E,
    record: &DeviceKeyRecord,
    host_id: &str,
    nonce: &str,
    expires_at: u64,
) -> Result<Value, Failure> {
    let (Some(credential), Some(device_id)) = (&record.credential, &record.device_id) else {
        return Err(Failure::NoCredential);
    };
    let challenge = AuthChallenge {
        version: 2,
        host_id: host_id.to_owned(),
        public_spki: record.host_public_spki.clone().unwrap_or_default(),
        nonce: nonce.to_owned(),
        expires_at,
        carrier: "http".to_owned(),
    };
    let mut signature = sign_device_challenge(record, &challenge, credential)
        .map_err(|e| Failure::Skipped(format!("SIGN_{e:?}")))?;
    if signature == WEBCRYPTO_SIGNATURE_PENDING {
        let text = transcript(&challenge, credential, &record.public_spki);
        signature = exchange
            .sign_external(&record.public_spki, &text)
            .await
            .ok_or(Failure::Skipped("SIGN_UNAVAILABLE".into()))?;
    }
    Ok(json!({
        "deviceId": device_id,
        "credential": credential,
        "publicSpki": record.public_spki,
        "signature": signature,
        "nonce": nonce,
    }))
}

/// Run a future whose every await is already ready (native's blocking exchange).
#[cfg(not(target_arch = "wasm32"))]
pub fn block_on<F: Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        std::thread::yield_now();
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
