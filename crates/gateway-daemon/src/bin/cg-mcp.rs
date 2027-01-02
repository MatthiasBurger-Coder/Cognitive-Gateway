//! Dedicated private-stdio entrypoint; environment names only, no auth-store reads.
use gateway_daemon::codex_workspace::admit_local;
use gateway_daemon::local_mcp::{
    DiagnosticFormat, LaunchBinding, RuntimeLimits, Server, environment_allowed,
    transport::StdioTransport,
};
use std::io::Read;
use std::time::Duration;

fn main() {
    std::panic::set_hook(Box::new(|_| {
        // The observer emits a classified failure without formatting panic payloads.
    }));
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        eprintln!(
            "Optional --method-sample-every N (1..65535) with --method-log stderr only, without assignment."
        );
        eprintln!(
            "Optional --diagnostic-format json-v1 or --diagnostic-format console-v1 for stderr."
        );
        eprintln!(
            "cg-mcp --client-name NAME --client-version VERSION --principal ID --workspace ID --project ID --binding ID\nPrivate stdio MCP; trusted launcher arguments required. No provider credentials. Optional --runtime-limits FILE (bounded JSON); --diagnostics prints default limits. Optional --method-log stderr or --method-log ABSOLUTE_NEW_FILE (also mirrors stderr method events). Optional --method-assignment ABSOLUTE_PRIVATE_ASSIGNMENT_JSON with --method-log and admission. Optional admission: --admission FILE --cwd ABSOLUTE_PATH --repository ABSOLUTE_PATH --session ID."
        );
        return;
    }
    if args == ["--diagnostics"] {
        eprintln!(
            "{}",
            serde_json::json!({"limits":RuntimeLimits::default(),"max_in_flight":1,"queue_capacity":0,"automatic_retry":false})
        );
        return;
    }
    let mut limits = RuntimeLimits::default();
    if let Some(index) = args.iter().position(|arg| arg == "--runtime-limits") {
        if index % 2 != 0 || index + 1 >= args.len() {
            fail();
        }
        let file = std::fs::File::open(&args[index + 1]).unwrap_or_else(|_| fail());
        let mut text = String::new();
        file.take(4097)
            .read_to_string(&mut text)
            .unwrap_or_else(|_| fail());
        if text.len() > 4096 {
            fail();
        }
        limits = serde_json::from_str(&text).unwrap_or_else(|_| fail());
        limits.validate().unwrap_or_else(|_| fail());
        args.drain(index..index + 2);
    }
    if !environment_allowed(std::env::vars_os().map(|(name, _)| name)) {
        eprintln!("Local MCP credential environment denied; launch with a clean environment.");
        std::process::exit(2);
    }
    let mut format = DiagnosticFormat::Legacy;
    if let Some(pair) = args
        .as_chunks::<2>()
        .0
        .iter()
        .position(|p| p[0] == "--diagnostic-format")
    {
        let index = pair * 2;
        format = match args[index + 1].as_str() {
            "json-v1" => DiagnosticFormat::JsonV1,
            "console-v1" => DiagnosticFormat::ConsoleV1,
            _ => fail(),
        };
        args.drain(index..index + 2);
    }
    let method_log = args
        .as_chunks::<2>()
        .0
        .iter()
        .position(|pair| pair[0] == "--method-log")
        .map(|pair| {
            let index = pair * 2;
            let target = args.remove(index + 1);
            args.remove(index);
            if target != "stderr" && !std::path::Path::new(&target).is_absolute() {
                fail();
            }
            target
        });
    let assignment = args
        .as_chunks::<2>()
        .0
        .iter()
        .position(|pair| pair[0] == "--method-assignment")
        .map(|pair| {
            let index = pair * 2;
            let path = args.remove(index + 1);
            args.remove(index);
            if method_log.is_none() || !std::path::Path::new(&path).is_absolute() {
                fail()
            }
            path
        });
    let sample = args
        .as_chunks::<2>()
        .0
        .iter()
        .position(|pair| pair[0] == "--method-sample-every")
        .map(|pair| {
            if method_log.as_deref() != Some("stderr") || assignment.is_some() {
                fail();
            }
            let every = args
                .remove(pair * 2 + 1)
                .parse::<std::num::NonZeroU16>()
                .unwrap_or_else(|_| fail());
            args.remove(pair * 2);
            every
        });
    let keys = [
        "--client-name",
        "--client-version",
        "--principal",
        "--workspace",
        "--project",
        "--binding",
    ];
    let mut values = Vec::new();
    for key in keys {
        let matches: Vec<_> = args
            .chunks(2)
            .filter(|pair| pair.first().is_some_and(|value| value == key))
            .collect();
        if matches.len() != 1 || matches[0].len() != 2 {
            fail();
        }
        values.push(matches[0][1].as_str());
    }
    if args.len() != 12 && args.len() != 20 {
        fail();
    }
    let Some(binding) = LaunchBinding::new(
        values[0], values[1], values[2], values[3], values[4], values[5],
    ) else {
        fail();
    };
    let mut transport = StdioTransport::with_limits(
        std::io::stdin(),
        std::io::stdout(),
        limits.inbound_bytes(),
        limits.outbound_bytes(),
    );
    let mut admission = None;
    let mut server = if args.len() == 20 {
        let mut admission_values = Vec::new();
        for key in ["--admission", "--cwd", "--repository", "--session"] {
            let matches: Vec<_> = args.chunks(2).filter(|pair| pair[0] == key).collect();
            if matches.len() != 1 || matches[0].len() != 2 {
                fail();
            }
            admission_values.push(matches[0][1].as_str());
        }
        let (scope, facade) = admit_local(
            admission_values[0], admission_values[1], admission_values[2],
            admission_values[3], values[2],
            &serde_json::json!({"workspace_id":values[3],"project_id":values[4],"binding_id":values[5]}),
        ).unwrap_or_else(|_| fail());
        admission = Some(scope);
        Server::with_application(binding, Box::new(facade))
    } else {
        Server::new(binding)
    };
    let read_timeout = Duration::from_millis(limits.idle_timeout_ms);
    let write_timeout = Duration::from_millis(limits.write_timeout_ms);
    server = server.with_limits(limits).unwrap_or_else(|_| fail());
    if let Some(every) = sample {
        server = server.with_sampled_method_logging(every);
    } else if let Some(target) = method_log {
        let mirror = (target != "stderr").then(|| std::path::Path::new(&target));
        server = match assignment {
            Some(path) => server.with_method_assignment(
                mirror,
                admission.as_ref().unwrap_or_else(|| fail()),
                path.as_ref(),
            ),
            None => server.with_method_logging(mirror),
        };
    }
    server.set_diagnostic_format(format);
    if server
        .serve(&mut transport, read_timeout, write_timeout)
        .is_err()
    {
        std::process::exit(1);
    }
}
fn fail() -> ! {
    eprintln!("Invalid local MCP launch binding; use cg-mcp --help.");
    std::process::exit(2)
}
