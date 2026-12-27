#![forbid(unsafe_code)]
use gateway_application::sessions::development::Outcome;
use std::{env, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        eprintln!("usage: cg-verify-development ABSOLUTE_PRIVATE_PROFILE");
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
