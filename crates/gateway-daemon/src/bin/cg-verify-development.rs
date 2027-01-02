#![forbid(unsafe_code)]
use gateway_application::sessions::development::Outcome;
use std::{env, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let first = args.next();
    #[cfg(target_os = "linux")]
    if let Some(flag @ ("--observe-ci" | "--notify-ci")) = first.as_deref().and_then(|v| v.to_str())
    {
        let (Some(path), None) = (args.next(), args.next()) else {
            eprintln!("usage: cg-verify-development {flag} ABSOLUTE_PRIVATE_WATCH");
            return ExitCode::from(2);
        };
        let report = if flag == "--notify-ci" {
            gateway_daemon::development::notify_ci(Path::new(&path))
        } else {
            gateway_daemon::development::observe_ci(Path::new(&path))
        };
        return match report {
            Ok(report) => {
                println!("{report}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{}", error.code());
                ExitCode::from(2)
            }
        };
    }
    if let Some(flag @ ("--explain" | "--export-decision")) =
        first.as_deref().and_then(|v| v.to_str())
    {
        let (Some(path), None) = (args.next(), args.next()) else {
            eprintln!("usage: cg-verify-development {flag} ABSOLUTE_PRIVATE_PROFILE");
            return ExitCode::from(2);
        };
        return match gateway_daemon::development::decision_profile(
            Path::new(&path),
            flag == "--export-decision",
        ) {
            Ok(report) => {
                println!("{report}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{}", error.code());
                ExitCode::from(2)
            }
        };
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--status")) {
        let Some(profile) = args.next() else {
            eprintln!(
                "usage: cg-verify-development --status ABSOLUTE_PRIVATE_PROFILE [WINDOW_SECONDS]"
            );
            return ExitCode::from(2);
        };
        let window = args.next().and_then(|s| s.to_str()?.parse().ok());
        if args.next().is_some() {
            return ExitCode::from(2);
        }
        return match gateway_daemon::development::status_profile(Path::new(&profile), window) {
            Ok(report) => {
                println!("{report}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!(
                    "{}: check private profile and capture admission",
                    error.code()
                );
                ExitCode::from(2)
            }
        };
    }
    let (Some(path), None) = (first, args.next()) else {
        eprintln!("usage: cg-verify-development [--status] ABSOLUTE_PRIVATE_PROFILE");
        return ExitCode::from(2);
    };
    match gateway_daemon::development::verify_profile(Path::new(&path)) {
        Ok(receipt) => {
            println!("{} {:?}", receipt.key(), receipt.outcome());
            if receipt.outcome() == Outcome::Verified {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            eprintln!("{}", error.code());
            ExitCode::from(2)
        }
    }
}
