//! Private adapter protocol. Only the trusted workspace bridge supplies frames.
use gateway_application::edit_consultation::{
    EvidencePort, Lookup, Mode, Outcome, Project, Task, consult, evaluate, resolve,
};
use serde::Deserialize;
use std::io::{self, BufRead, Read, Write};
use std::time::Instant;

struct Bridge(Instant);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    kind: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    mode: Mode,
    input_bytes: usize,
    context_bytes: usize,
    elapsed_ms: u64,
    lookup: String,
}

fn receive<T: serde::de::DeserializeOwned>() -> T {
    let mut line = String::new();
    if io::stdin().lock().take(65537).read_line(&mut line).is_err() || line.len() > 65536 {
        std::process::exit(2)
    }
    serde_json::from_str(&line).unwrap_or_else(|_| std::process::exit(2))
}

impl EvidencePort for Bridge {
    fn elapsed_ms(&self) -> u64 {
        self.0.elapsed().as_nanos().div_ceil(1_000_000) as u64
    }

    fn inspect(&mut self, _: &Task) -> Lookup {
        println!("lookup");
        if io::stdout().flush().is_err() {
            std::process::exit(2)
        }
        receive()
    }
}

fn main() {
    let mut bridge = Bridge(Instant::now());
    let response = match std::env::args().nth(1).as_deref() {
        Some("--resolve") => {
            let profile: Profile = receive();
            let project = match profile.kind.as_str() {
                "gateway" => Project::Gateway,
                "advisory" => Project::Other,
                _ => Project::Unknown,
            };
            serde_json::to_string(&resolve(project, profile.enabled))
        }
        // The isolated supervisor verifies the actual provider payload and
        // current receipt or visible advisory degradation first.
        Some("--delivered") => {
            let frame: Delivery = receive();
            let outcome = match frame.lookup.as_str() {
                "hit" => Outcome::DeliveredHit,
                "no_match" => Outcome::ValidatedNoMatch,
                "unassisted" => Outcome::OptionalUnavailable,
                _ => Outcome::Invalid,
            };
            let decision = evaluate(
                frame.mode,
                outcome,
                frame.input_bytes,
                frame.context_bytes,
                frame.elapsed_ms,
            );
            serde_json::to_string(&decision.map(|_| ()))
        }
        None => serde_json::to_string(&consult(receive(), &mut bridge)),
        _ => std::process::exit(2),
    };
    println!("{}", response.unwrap_or_else(|_| std::process::exit(2)));
}
