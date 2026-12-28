//! Private line protocol for one trusted, serialized, in-memory client session.
use gateway_application::{
    edit_consultation::Project,
    runtime_adapters::SystemClock,
    turn_consultation::{
        Binding, Candidate, Client, Eligibility, Event, Read, Scope, Submission, TurnPort, Turns,
    },
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read as _, Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    session: String,
    client: String,
    mode: String,
    policy: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    turn: String,
    original: String,
    project: Option<ProjectScope>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectScope {
    workspace: String,
    project: String,
    revision: String,
}

fn receive<T: DeserializeOwned>() -> T {
    let mut line = String::new();
    if io::stdin().lock().take(65537).read_line(&mut line).is_err()
        || !line.ends_with('\n')
        || line.len() > 65536
    {
        std::process::exit(2)
    }
    serde_json::from_str(&line).unwrap_or_else(|_| std::process::exit(2))
}

fn send(value: Value) {
    if writeln!(io::stdout(), "{value}").is_err() || io::stdout().flush().is_err() {
        std::process::exit(2)
    }
}

struct Host;

impl TurnPort for Host {
    fn inspect(&mut self, binding: &Binding) -> Read {
        send(json!({"read": binding}));
        let response: Value = receive();
        if response["binding"] != json!(binding) {
            return Read::Stale;
        }
        match response["status"].as_str() {
            Some("hit") => Read::Hits(vec![Candidate {
                binding: binding.clone(),
                eligibility: match binding.scope {
                    Scope::Session => Eligibility::SessionFact,
                    Scope::Project { .. } => Eligibility::CurrentFact,
                },
                id: response["id"].as_str().unwrap_or_default().into(),
                excerpt: response["excerpt"].as_str().unwrap_or_default().into(),
            }]),
            Some("no_match") => Read::NoMatch(binding.clone()),
            Some("denied") => Read::Denied,
            Some("optional_unavailable") => Read::OptionalUnavailable,
            Some("dispatch_failed") => Read::DispatchFailed,
            _ => Read::Stale,
        }
    }

    fn stage(&mut self, binding: &Binding, _: &str, context: &str, warning: bool) -> bool {
        send(json!({"stage":binding,"context":context,"warning":warning}));
        receive::<bool>()
    }
}

fn main() {
    let start: Start = receive();
    let client = match start.client.as_str() {
        "codex" => Client::Codex,
        "pi" => Client::Pi,
        _ => std::process::exit(2),
    };
    let project = match start.mode.as_str() {
        "mandatory" => Project::Gateway,
        "advisory" => Project::Other,
        _ => std::process::exit(2),
    };
    let mut turns = Turns::new(client, start.session);
    loop {
        let Some(input) = receive::<Option<Input>>() else {
            return;
        };
        let scope = match input.project {
            Some(scope) => Scope::Project {
                workspace: scope.workspace,
                project: scope.project,
                revision: scope.revision,
                issue: None,
                targets: vec![],
            },
            None => Scope::Session,
        };
        let decision = turns.consult(
            Submission {
                event: Event::Human,
                turn: &input.turn,
                original: &input.original,
                scope: &scope,
                policy: &start.policy,
                project,
                enabled: true,
                admitted: true,
            },
            &SystemClock,
            &mut Host,
        );
        send(json!(decision));
    }
}
