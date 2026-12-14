//! Which host a config may sign device challenges for.
//!
//! A host's challenge names its own id, and the device signs with the credential it enrolled
//! for that id. Nothing in the challenge proves that the server asking is that host: a server
//! the user added could fetch another host's challenge, relay its id and nonce, and replay the
//! signed answer to that host. So every signing path (the HTTP session exchange, `/ws` and the
//! direct `/terminal/ws`) first checks the challenge's host id against the host this config is
//! pinned to: the `<hostId>` of a `/v1/relay/<hostId>` base path, else the host id pinned on
//! the device layer for this base URL (the saved host the config was built for, or the host the
//! `/ws` link signed in to). A config with no pin signs as before (React's `expectedHostId:
//! null`): the first sign-in on a fresh route has nothing to compare against.

use crate::machine::Config;

/// The `<hostId>` in a Troupe Connect relay base URL (`…/v1/relay/<hostId>`).
#[must_use]
pub fn relay_host_id(base_url: &str) -> Option<String> {
    let rest = base_url.split_once("/v1/relay/")?.1;
    let id = rest.split(['/', '?', '#']).next()?;
    (!id.is_empty()).then(|| id.to_owned())
}

/// The host id `config` may sign challenges for, when it is known.
#[must_use]
pub fn expected_host_id(config: &Config) -> Option<String> {
    relay_host_id(&config.base_url)
        .or_else(|| config.device.as_ref()?.pinned_route_host(&config.base_url))
}

/// Whether a challenge naming `host_id` may be signed for `config`. A refusal is logged with
/// both ids and the route (`what` names the carrier); no secret is.
#[must_use]
pub fn admits(config: &Config, host_id: &str, what: &str) -> bool {
    match expected_host_id(config) {
        Some(expected) if expected != host_id => {
            log::warn!(
                "[client] {what} challenge names host {host_id}, but {} is pinned to host {expected}; not signing",
                crate::session::session_key(&config.base_url).unwrap_or_else(|| "this route".to_owned())
            );
            false
        }
        _ => true,
    }
}
