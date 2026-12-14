//! The terminal sign-in method's login terminal (`use-agent-sign-in.ts` `runTerminalAuth`,
//! `spawn-acp-login-terminal.ts`, `login-terminal-sign-in-store.ts`): the agent's own binary
//! with the method's args and env opens as a terminal tab in the composer's folder, so its
//! login TUI runs interactively. Its exit drives the sign-in (`model::login_terminal`): exit 0
//! runs the ACP `authenticate` and reads the agent's models again, any other exit is a toast.
//! The record lives here, not in the selector, so closing the picker never drops it.
//!
//! The terminal store (`terminal.rs`) already keeps each session's spawn reply and exit, so
//! the tick below reads them from there: an exit that lands before this client noticed the
//! spawn is still seen, and a tab closed before its process ended is dropped.

use std::collections::{BTreeMap, BTreeSet};

use client::CallId;
use model::login_terminal::{LoginTerminals, Step};
use model::terminal::{DEFAULT_SIZE, Status};
use serde_json::Value;
use troupe_protocol::terminal::{TerminalKind, TerminalSpawnOptions, WebTerminalRequestType};

use crate::State;
use crate::composer::Host;

/// A login terminal's pending spawn and where its sign-in came from.
struct Run {
    /// The picker the press came from, to read the agent's models again after the sign-in.
    host: Host,
    config_id: String,
    project: String,
    program: String,
    /// The terminal sessions that existed before the spawn, to tell the new one.
    known: BTreeSet<String>,
    /// The `spawn` call, until its reply is seen.
    call: CallId,
}

/// The running login terminals and what their sign-ins need.
#[derive(Default)]
pub struct LoginTerminalUi {
    signs: LoginTerminals,
    runs: BTreeMap<String, Run>,
}

impl LoginTerminalUi {
    /// The method whose login terminal runs for `agent_id` (shown as signing in).
    pub(crate) fn method_of(&self, agent_id: &str) -> Option<&str> {
        self.signs.method_of(agent_id)
    }
}

/// `resolveAgentEnv`: a value `$NAME` reads the surrounding env's `NAME`; empty values drop.
fn resolve_agent_env(agent_env: Option<&Value>, surrounding: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (key, raw) in agent_env.and_then(Value::as_object).into_iter().flatten() {
        if key.trim().is_empty() {
            continue;
        }
        let raw = raw.as_str().unwrap_or_default();
        let value = match raw.strip_prefix('$') {
            Some(name) => surrounding.get(name).cloned().unwrap_or_default(),
            None => raw.to_owned(),
        };
        if !value.is_empty() {
            out.insert(key.clone(), value);
        }
    }
    out
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
}

impl State {
    /// A terminal method pressed (`runTerminalAuth`): its login terminal opens, once per agent.
    pub(crate) fn login_terminal_begin(&mut self, host: &Host, config_id: &str, agent_id: &str, method: &Value) {
        let Some(config) = self.session.composer.agents.iter().find(|a| a.id == config_id).map(|a| (a.name.clone(), a.raw.clone())) else {
            self.toast_error("Agent is not connected. Use Retry to reconnect, then sign in again.", "");
            return;
        };
        let (name, raw) = config;
        let cwd = self.selector_ctx(host).cwd;
        let Some(project) = self.project_of(host).filter(|_| !cwd.is_empty()) else {
            // A login terminal is a tab in a project's pane, run in its folder.
            self.toast_error(&format!("{name} signs in from a terminal, which needs a project. Sign in from a chat in a project first."), "");
            return;
        };
        let method_id = method.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        if !self.agent_auth.login.signs.begin(agent_id, &method_id, &name) {
            return log::info!("[agent-auth] a login terminal for the agent is already open; not opening another");
        }
        let program = raw.get("command").and_then(Value::as_str).unwrap_or_default().to_owned();
        // `AuthMethodTerminal.args` are appended to the agent's configured argv.
        let mut args = strings(raw.get("args"));
        args.extend(strings(method.get("args")));
        // Project env, then the agent config's env, then the method's own (it is the auth flow's
        // contract and wins).
        let mut env: BTreeMap<String, String> = self
            .session
            .projects
            .store
            .projects
            .iter()
            .find(|p| p.id == project)
            .and_then(|p| p.client.env_vars.as_ref())
            .into_iter()
            .flatten()
            .filter(|v| !v.key.trim().is_empty())
            .map(|v| (v.key.clone(), v.value.clone()))
            .collect();
        let agent_env = resolve_agent_env(raw.get("env"), &env);
        env.extend(agent_env);
        for (key, value) in method.get("env").and_then(Value::as_object).into_iter().flatten() {
            if let Some(value) = value.as_str() {
                env.insert(key.clone(), value.to_owned());
            }
        }
        let (cols, rows) = DEFAULT_SIZE;
        let options = TerminalSpawnOptions {
            cwd: Some(cwd),
            program: Some(program.clone()),
            args: Some(args),
            env: (!env.is_empty()).then_some(env),
            cols: Some(cols),
            rows: Some(rows),
            kind: Some(TerminalKind::Shell),
            project_id: Some(project.clone()),
            ..TerminalSpawnOptions::default()
        };
        let payload = serde_json::to_value(options).unwrap_or(Value::Null);
        let known = self.session.terms.sessions.sessions.keys().cloned().collect();
        let call = self.session.terms.session_request(WebTerminalRequestType::Spawn, payload);
        self.session.terms.sessions.spawn(call, &project, None);
        log::info!("[agent-auth] opening a login terminal for {agent_id} with method '{method_id}'");
        self.agent_auth.login.runs.insert(agent_id.to_owned(), Run { host: host.clone(), config_id: config_id.to_owned(), project, program, known, call });
    }

    /// Each poll: a spawned login terminal gets its tab name and is watched; one that
    /// exited signs the agent in or toasts; one whose tab closed is dropped.
    pub(crate) fn login_terminal_tick(&mut self) {
        for agent_id in self.agent_auth.login.signs.opening() {
            let Some(run) = self.agent_auth.login.runs.get(&agent_id) else {
                self.agent_auth.login.signs.abandon(&agent_id);
                continue;
            };
            if self.session.terms.sessions.spawning.contains_key(&run.call) {
                continue;
            }
            match self.login_terminal_spawned(run) {
                Some(pty) => {
                    let name = self.agent_auth.login.signs.get(&agent_id).map(|s| s.agent_name.clone()).unwrap_or_default();
                    self.session.terms.names.insert(pty.clone(), format!("Sign in \u{2014} {name}"));
                    let exit = match self.session.terms.sessions.get(&pty).map(|s| &s.status) {
                        Some(Status::Exited { code }) => Some(*code),
                        _ => None,
                    };
                    log::info!("[agent-auth] the login terminal for {agent_id} opened as {pty}");
                    let step = self.agent_auth.login.signs.attach(&agent_id, &pty, exit);
                    self.login_terminal_step(&agent_id, step);
                }
                None => {
                    // The reply was an error (the terminal link toasted it) or the project closed
                    // before the PTY started and it was released.
                    log::warn!("[agent-auth] the login terminal for {agent_id} did not open");
                    self.login_terminal_drop(&agent_id);
                }
            }
        }
        for (agent_id, pty) in self.agent_auth.login.signs.running() {
            match self.session.terms.sessions.get(&pty).map(|s| s.status.clone()) {
                Some(Status::Live) => {}
                Some(Status::Exited { code }) => {
                    log::info!("[agent-auth] the login terminal for {agent_id} exited with {code:?}");
                    let step = self.agent_auth.login.signs.exited(&agent_id, &pty, code);
                    self.login_terminal_step(&agent_id, step);
                }
                Some(Status::Lost { .. }) | None => {
                    log::info!("[agent-auth] the login terminal for {agent_id} closed before it finished");
                    self.login_terminal_drop(&agent_id);
                }
            }
        }
    }

    /// The new session the spawn of `run` made: the one running its program, else the only one.
    fn login_terminal_spawned(&self, run: &Run) -> Option<String> {
        let fresh: Vec<_> =
            self.session.terms.sessions.of_project(&run.project).filter(|s| !run.known.contains(&s.id) && !self.login_terminal_holds(&s.id)).collect();
        let basename = |path: &str| path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
        fresh
            .iter()
            .find(|s| basename(&s.shell) == basename(&run.program))
            .or(fresh.first())
            .map(|s| s.id.clone())
    }

    /// Whether a login sign-in already watches PTY `id`.
    fn login_terminal_holds(&self, id: &str) -> bool {
        self.agent_auth.login.signs.running().iter().any(|(_, pty)| pty == id)
    }

    fn login_terminal_drop(&mut self, agent_id: &str) {
        self.agent_auth.login.signs.abandon(agent_id);
        self.agent_auth.login.runs.remove(agent_id);
    }

    fn login_terminal_step(&mut self, agent_id: &str, step: Step) {
        match step {
            Step::Wait => {}
            Step::Failed { toast } => {
                log::warn!("[agent-auth] the login terminal for {agent_id} ended without a sign-in");
                self.agent_auth.login.runs.remove(agent_id);
                self.toast_error(&toast, "");
            }
            Step::Authenticate { method_id } => {
                // The login TUI writes credentials itself, so `authenticate` typically returns
                // at once; it also covers agents that gate on the explicit call. The record
                // stays until it settles, so a press in that window opens no second terminal.
                let advertised = self.session.chat.acp.agents.get(agent_id).and_then(|a| a.get("authMethods")).and_then(Value::as_array);
                let still = advertised.is_none_or(|m| m.is_empty() || m.iter().any(|m| m.get("id").and_then(Value::as_str) == Some(method_id.as_str())));
                self.acp_step(model::acp::Event::AuthenticateAgent(agent_id.to_owned(), method_id, None));
                if !still {
                    // The model refused without a request to settle.
                    self.login_terminal_settled(agent_id);
                }
            }
        }
    }

    /// The `authenticate` after the login terminal's exit 0 settled, either way (the credentials
    /// are already written): the agent's models are read again. Returns whether it was one.
    pub(crate) fn login_terminal_settled(&mut self, agent_id: &str) -> bool {
        if self.agent_auth.login.signs.settled(agent_id).is_none() {
            return false;
        }
        log::info!("[agent-auth] signed in through the login terminal for {agent_id}; reading its models again");
        if let Some(run) = self.agent_auth.login.runs.remove(agent_id) {
            self.selector_setup_prepare(&run.host, &run.config_id, true);
        }
        true
    }
}

#[cfg(test)]
#[path = "login_terminal_tests.rs"]
mod tests;
