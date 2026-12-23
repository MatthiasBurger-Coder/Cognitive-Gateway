//! Local, advisory UserPromptSubmit projection. Never dispatch a session command.
#[path = "shared/local.rs"]
mod local;

use gateway_application::local_inference::{LocalInferencePort, LocalInferenceRequest};
use gateway_daemon::{local_inference::HttpLocalInferenceAdapter, local_mcp};
use serde_json::{Value, json};

const MAX_REPLY_BYTES: usize = 4096;

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !local_mcp::environment_allowed(std::env::vars_os().map(|(key, _)| key)) {
        local::fail("CG_CREDENTIAL_ENV_DENIED", "use an isolated launcher");
    }
    let launch = local::launch(&args, false);
    let operation = launch.options["--operation"];
    if !matches!(operation, "prompt.describe" | "prompt.verify-delivery")
        || launch.options["--request"] != "/dev/stdin"
    {
        local::fail("CG_INVALID_INPUT", "expected prompt.describe on stdin");
    }
    let (request, context) = local::request("/dev/stdin");
    if operation == "prompt.verify-delivery" {
        let verified = request.as_object().is_some_and(|fields| {
            fields.len() == 2
                && fields
                    .get("prompt")
                    .and_then(Value::as_str)
                    .is_some_and(|text| {
                        fields.get("envelope").is_some_and(|envelope| {
                            launch
                                .facade
                                .verify_prompt_delivery(text, envelope, &context)
                        })
                    })
        });
        local::output(
            json!({"status":"ok","version":"1.0","scope":launch.binding.scope,
                            "result":{"verified":verified}}),
        );
        return;
    }
    let Some(text) = request
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 8192)
    else {
        local::fail("CG_INVALID_INPUT", "expected bounded text");
    };
    let mut outline = describe(text);
    // A project opt-in supplies a distinct inference credential. Never use
    // this credential on the session admission path, or vice versa.
    if std::env::var_os("CG_PROMPT_ARTIFACT").is_some() {
        if let Some(proposal) = rewrite(text) {
            outline["rewrite"] = proposal;
        }
    } else if let Some(semantic) = launch.facade.prompt_interpretation(text, &context) {
        let slot = if semantic.get("version").is_some() {
            "canonical_ir"
        } else {
            "interpretation"
        };
        outline[slot] = semantic;
    }
    let mut reply =
        json!({"status":"ok","version":"1.0","scope":launch.binding.scope,"result":outline});
    // Measure the actual framing, including the newline. Never truncate an IR.
    if reply.to_string().len() >= MAX_REPLY_BYTES {
        let mut fallback = describe(text);
        fallback["canonical_ir"] = json!({"version":"1.0", "outcome":{
            "status":"unavailable", "reason":"resource_limit"
        }});
        reply["result"] = fallback;
    }
    local::output(reply);
}

fn rewrite(text: &str) -> Option<Value> {
    let origin = "http://127.0.0.1:18091";
    if !text.chars().any(char::is_alphanumeric)
        || std::env::var("CG_MODEL_TRUSTED_ORIGIN").ok()? != origin
        || std::env::var_os("CG_MODEL_TOKEN_FILE").is_none()
    {
        return None;
    }
    let suite: Value = serde_json::from_str(include_str!(
        "../../../../models/suites/codex-rewrite-v1.json"
    ))
    .ok()?;
    let request = LocalInferenceRequest {
        schema_version: "1.0".into(),
        role: "codex-rewriter".into(),
        input_contract: suite["input_contract"].as_str()?.into(),
        output_contract: suite["output_contract"].as_str()?.into(),
        output_schema: suite["output_schema"].clone(),
        prompt: text.into(),
    };
    let reply = HttpLocalInferenceAdapter::new(origin.into(), 15)
        .ok()?
        .infer(&request)
        .ok()?;
    let source = reply.provenance;
    if reply.schema_version != "1.0"
        || reply.kind != "proposal"
        || reply.model_id != "qwen3-4b-codex-rewrite-v1"
        || reply.artifact_digest != std::env::var("CG_PROMPT_ARTIFACT").ok()?
        || source.template_digest != std::env::var("CG_PROMPT_TEMPLATE").ok()?
        || source.system_digest != std::env::var("CG_PROMPT_SYSTEM").ok()?
        || source.prompt_version != suite["id"].as_str()?
        || source.input_contract != request.input_contract
        || source.output_contract != request.output_contract
    {
        return None;
    }
    check_rewrite(text, reply.proposal)
}

fn check_rewrite(text: &str, proposal: Value) -> Option<Value> {
    let fields = proposal.as_object()?;
    let goal = fields.get("goal")?.as_str()?.trim();
    let constraints = fields.get("constraints")?.as_str()?.trim();

    if fields.len() != 2
        || goal.is_empty()
        || !text.to_lowercase().contains(&constraints.to_lowercase())
        || !["goal", "constraints"].iter().all(|key| {
            fields.get(*key).and_then(Value::as_str).is_some_and(|s| {
                s.len() <= 1200 && s.chars().count() <= 500 && !s.chars().any(char::is_control)
            })
        })
        || !gateway_application::codex::security::credential_free(&proposal)
    {
        return None;
    }
    let cues = describe(text);
    let rewritten = describe(&format!("{goal} {constraints}"));
    if cues["issues"] != rewritten["issues"]
        || cues["negated_cues"] != rewritten["negated_cues"]
        || (cues["constraint_cue"] == true && rewritten["constraint_cue"] != true)
    {
        return None;
    }
    Some(proposal)
}

// These are lexical cues for the reader, never executable intents. Keep the
// vocabulary closed so pasted content cannot become a developer instruction.
fn describe(text: &str) -> Value {
    let mut actions = Vec::new();
    let mut topics = Vec::new();
    let mut restrictions = Vec::new();
    let mut issues = Vec::new();
    let mut constrained = false;
    let mut code = false;
    for (i, section) in text.split('`').enumerate() {
        if i % 2 == 1 {
            code = true;
            continue;
        }
        for clause in section
            .to_lowercase()
            .split_inclusive(['.', '!', '?', ';', '\n'])
        {
            let question = clause.ends_with('?');
            let diagnostic = question
                && clause.split_whitespace().any(|w| {
                    matches!(
                        w,
                        "funktioniert" | "klappt" | "work" | "work?" | "working?" | "working"
                    )
                })
                && matches!(
                    clause.split_whitespace().next(),
                    Some("warum" | "why" | "wieso" | "weshalb")
                );
            if question && matches!(clause.trim(), "ohne push?" | "without pushing?") {
                continue;
            }
            let words = clause.split(|c: char| !c.is_alphanumeric() && c != '#');
            let mut negative = false;
            let mut previous_action = None;
            for word in words.filter(|word| !word.is_empty()) {
                if matches!(word, "aber" | "but" | "sondern" | "stattdessen" | "instead") {
                    negative = false;
                }
                if matches!(
                    word,
                    "and" | "und" | "aber" | "but" | "sondern" | "stattdessen" | "instead"
                ) {
                    previous_action = None;
                }
                if diagnostic
                    && matches!(word, "nicht" | "not")
                    && previous_action == Some("explain")
                {
                    continue;
                }
                if matches!(
                    word,
                    "nicht"
                        | "kein"
                        | "keine"
                        | "keinen"
                        | "ohne"
                        | "niemals"
                        | "nie"
                        | "no"
                        | "never"
                        | "without"
                        | "not"
                        | "don"
                        | "nichts"
                        | "nothing"
                        | "keinerlei"
                ) {
                    if matches!(
                        word,
                        "nicht" | "nichts" | "nothing" | "kein" | "keine" | "keinen"
                    ) && let Some(previous) = previous_action.take()
                        && !restrictions.contains(&previous)
                    {
                        restrictions.push(previous);
                    }
                    negative = true;
                    constrained = true;
                    continue;
                }
                if matches!(
                    word,
                    "nur" | "only" | "ausschließlich" | "must" | "muss" | "maximal"
                ) {
                    constrained = true;
                }
                if let Some(n) = word.strip_prefix('#').and_then(|v| v.parse::<u32>().ok())
                    && n > 0
                    && issues.len() < 5
                    && !issues.contains(&n)
                {
                    issues.push(n);
                }
                let topic = match word {
                    "userpromptsubmit" | "pretooluse" | "hook" | "hooks" => "hooks",
                    "codex" => "codex",
                    "gateway" => "gateway",
                    "api" | "schnittstelle" => "api",
                    "dokumentation" | "documentation" | "readme" => "documentation",
                    "mcp" => "mcp",
                    "postgresql" | "postgres" | "datenbank" | "database" => "database",
                    "sitzung" | "sitzungen" | "session" | "sessions" => "sessions",
                    "llm" | "sprachmodell" | "prompt" | "prompts" | "sprache" | "language" => {
                        "language"
                    }
                    "architektur" | "architecture" | "abhängigkeiten" | "dependencies" => {
                        "architecture"
                    }
                    "tests" | "test" | "testfälle" => "tests",
                    "git" | "commit" | "branch" | "worktree" | "github" => "version_control",
                    _ => "",
                };
                if !topic.is_empty() && !topics.contains(&topic) {
                    topics.push(topic);
                }
                let action = match word {
                    "erkläre" | "erklär" | "explain" | "warum" | "why" | "beschreibe"
                    | "describe" => "explain",
                    "vergleiche" | "compare" => "compare",
                    "analysiere" | "untersuche" | "analyse" | "analyze" | "inspect" | "review" => {
                        "analyze"
                    }
                    "plane" | "plan" | "entwirf" | "design" => "plan",
                    "implementiere" | "implement" | "integriere" | "integration" | "integrate"
                    | "erstelle" | "create" | "add" => "implement",
                    "ändere" | "ändern" | "anpassen" | "überarbeite" | "refactor" | "update"
                    | "change" => "modify",
                    "behebe" | "korrigiere" | "repariere" | "fix" | "debug" => "repair",
                    "prüfe" | "prüfen" | "testen" | "verifiziere" | "teste" | "test" | "verify"
                    | "check" => "verify",
                    "dokumentiere" | "document" => "document",
                    "lösche" | "löschen" | "delete" | "remove" => "delete",
                    "commit" | "committe" => "commit",
                    "push" | "pushing" | "pushe" | "pushen" => "push",
                    "merge" | "mergen" => "merge",
                    "veröffentliche" | "publish" => "publish",
                    _ => continue,
                };
                let group = if negative {
                    &mut restrictions
                } else {
                    previous_action = Some(action);
                    &mut actions
                };
                if !group.contains(&action) {
                    group.push(action);
                }
            }
        }
    }
    actions.retain(|a| !restrictions.contains(a));
    json!({"question":text.trim_end().ends_with('?'), "action_cues":actions,
           "topics":topics, "issues":issues, "constraint_cue":constrained,
           "negated_cues":restrictions, "quoted_code":code})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_questions_are_not_prohibitions() {
        for text in [
            "Warum funktioniert das nicht?",
            "Why does this not work?",
            "Ohne Push?",
        ] {
            let v = describe(text);
            assert_eq!(v["constraint_cue"], false);
            assert_eq!(v["negated_cues"], json!([]));
        }
        assert_eq!(
            describe("Make it faster without pushing.")["negated_cues"],
            json!(["push"])
        );
        let v = describe("Warum funktioniert das nicht? Ohne Push!");
        assert_eq!(v["negated_cues"], json!(["push"]));
        assert_eq!(v["action_cues"], json!(["explain"]));
    }

    #[test]
    fn rejects_lost_negations_and_invented_references() {
        let prompt = "Bitte prüfe #357 ohne Push.";
        for (goal, constraints) in [
            ("Prüfe #357.", ""),
            ("Prüfe #358.", "ohne Push"),
            ("Prüfe #357.", "ohne API"),
            ("", "ohne Push"),
        ] {
            assert!(
                check_rewrite(prompt, json!({"goal":goal,"constraints":constraints})).is_none()
            );
        }
        let good = json!({"goal":"Prüfe #357.","constraints":"ohne Push"});
        assert_eq!(check_rewrite(prompt, good.clone()), Some(good));
    }

    #[test]
    fn separates_requested_and_forbidden_work() {
        let v = describe("Integriere den UserPromptSubmit-Hook für #357 und teste ohne Push.");
        assert_eq!(v["action_cues"], json!(["implement", "verify"]));
        assert_eq!(v["negated_cues"], json!(["push"]));
        assert_eq!(v["topics"], json!(["hooks"]));
        assert_eq!(v["issues"], json!([357]));
        assert_eq!(v["constraint_cue"], true);
        let v = describe("Prüfe und ändere nichts.");
        assert_eq!(v["action_cues"], json!(["verify"]));
        assert_eq!(v["negated_cues"], json!(["modify"]));
        assert_eq!(
            describe("Prüfe und nicht löschen")["action_cues"],
            json!(["verify"])
        );
    }

    #[test]
    fn quoted_commands_and_untrusted_words_stay_out_of_context() {
        let v = describe("Can you explain `delete #4` for customerXYZ without a commit?");
        assert_eq!(v["question"], true);
        assert_eq!(v["quoted_code"], true);
        assert_eq!(v["issues"], json!([]));
        assert_eq!(v["action_cues"], json!(["explain"]));
        assert_eq!(v["negated_cues"], json!(["commit"]));
        assert!(!v.to_string().contains("customerXYZ"));
    }
}
