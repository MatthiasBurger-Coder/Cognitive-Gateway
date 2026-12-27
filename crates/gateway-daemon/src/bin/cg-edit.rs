//! Private adapter protocol. Only the trusted workspace bridge supplies frames.
use gateway_application::edit_consultation::{EvidencePort, Lookup, Task, consult};
use std::io::{self, BufRead, Read, Write};
use std::time::Instant;

struct Bridge(Instant);

fn receive<T: serde::de::DeserializeOwned>() -> T {
    let mut line = String::new();
    if io::stdin().lock().take(65537).read_line(&mut line).is_err() || line.len() > 65536 {
        std::process::exit(2)
    }
    serde_json::from_str(&line).unwrap_or_else(|_| std::process::exit(2))
}

impl EvidencePort for Bridge {
    fn elapsed_ms(&self) -> u64 {
        self.0.elapsed().as_millis() as u64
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
    let decision = consult(receive(), &mut bridge);
    println!(
        "{}",
        serde_json::to_string(&decision).unwrap_or_else(|_| std::process::exit(2))
    );
}
