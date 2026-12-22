use gateway_application::codex::{RequestContext, ScopeBinding};
use gateway_daemon::{codex_workspace::admit_local, local_mcp, local_sessions::LocalApplication};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::Read,
    time::{Duration, Instant},
};

pub fn fail(code: &str, action: &str) -> ! {
    eprintln!("{code}: {action}");
    std::process::exit(2)
}

pub struct Launch<'a> {
    pub binding: ScopeBinding,
    pub facade: LocalApplication,
    pub options: BTreeMap<&'a str, &'a str>,
}
pub fn launch(args: &[String], check: bool) -> Launch<'_> {
    let mut options = BTreeMap::new();
    if !args.len().is_multiple_of(2) {
        fail(
            "CG_INVALID_INPUT",
            "use cg-local --help; options require values",
        );
    }
    for pair in args.as_chunks::<2>().0 {
        if options.insert(pair[0].as_str(), pair[1].as_str()).is_some() {
            fail("CG_INVALID_INPUT", "use unique launch options");
        }
    }
    let required = [
        "--client-name",
        "--client-version",
        "--principal",
        "--workspace",
        "--project",
        "--binding",
        "--admission",
        "--cwd",
        "--repository",
        "--session",
    ];
    if required.iter().any(|key| !options.contains_key(key))
        || options.keys().any(|key| {
            !required.contains(key) && (check || !["--operation", "--request"].contains(key))
        })
        || (!check && (!options.contains_key("--operation") || !options.contains_key("--request")))
    {
        fail(
            "CG_INVALID_INPUT",
            "supply all launch options; use cg-local --help",
        );
    }
    if local_mcp::LaunchBinding::new(
        options["--client-name"],
        options["--client-version"],
        options["--principal"],
        options["--workspace"],
        options["--project"],
        options["--binding"],
    )
    .is_none()
    {
        fail(
            "CG_INVALID_INPUT",
            "use bounded noncredential identity tokens",
        );
    }
    let scope = json!({"workspace_id":options["--workspace"],"project_id":options["--project"],"binding_id":options["--binding"]});
    let (binding, facade) = admit_local(
        options["--admission"],
        options["--cwd"],
        options["--repository"],
        options["--session"],
        options["--principal"],
        &scope,
    )
    .unwrap_or_else(|error| {
        fail(
            error.code(),
            "check admission owner, mode 0600, trusted parents without symlinks, Unix filesystem, schema, absolute roots, unique mapping and matching identity/session",
        )
    });
    Launch {
        binding,
        facade,
        options,
    }
}
pub fn request(path: &str) -> (Value, RequestContext) {
    let file = std::fs::File::open(path)
        .unwrap_or_else(|_| fail("CG_INVALID_INPUT", "provide a readable request file"));
    let mut bytes = Vec::new();
    file.take(local_mcp::MAX_FRAME_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .unwrap_or_else(|_| fail("CG_INVALID_INPUT", "provide a UTF-8 JSON request"));
    let request = local_mcp::decode_request(&bytes).unwrap_or_else(|| {
        fail(
            "CG_INVALID_INPUT",
            "provide bounded JSON without duplicate keys or credential fields",
        )
    });
    let context = RequestContext::new(
        "local-cli-1".into(),
        Instant::now() + Duration::from_secs(30),
    );
    (request, context)
}
pub fn output(response: Value) {
    let output = response.to_string();
    if output.len() >= local_mcp::MAX_FRAME_BYTES {
        fail("CG_LIMIT_EXCEEDED", "reduce the admitted resource size");
    }
    println!("{output}");
    if response["status"] != "ok" {
        std::process::exit(1);
    }
}
