#![forbid(unsafe_code)]
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(admission), Some(request), None) = (args.next(), args.next(), args.next()) else {
        eprintln!("usage: cg-learning-data ABSOLUTE_PRIVATE_ADMISSION ABSOLUTE_PRIVATE_REQUEST");
        return ExitCode::from(2);
    };
    match gateway_daemon::local_sessions::erasure::operate(&admission, &request) {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{}", error.code());
            ExitCode::from(2)
        }
    }
}
