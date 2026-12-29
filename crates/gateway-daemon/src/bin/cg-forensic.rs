#![forbid(unsafe_code)]
use gateway_application::forensics::{ForensicPort, Gap};
use gateway_daemon::local_sessions::forensic::Snapshot;
use std::{env, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        eprintln!("usage: cg-forensic ABSOLUTE_PRIVATE_PROFILE");
        return ExitCode::from(2);
    };
    match Snapshot(Path::new(&path))
        .timeline()
        .and_then(|t| serde_json::to_string(&t).map_err(|_| Gap::Invalid))
    {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(gap) => {
            eprintln!("forensic gap {gap:?}");
            ExitCode::from(2)
        }
    }
}
