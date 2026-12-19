//! No-key boundary checks. Rejections replace the entire projection with fixed
//! diagnostics; canonical content, references and digests are never rewritten.
use serde_json::Value;

pub const MAX_TEXT_BYTES: usize = 1_048_576;
const MAX_SCAN_BYTES: usize = 8 * MAX_TEXT_BYTES;
const MAX_NODES: usize = 200_000;
/// Revision of the deterministic credential rules shared by output boundaries.
pub const CREDENTIAL_RULES_VERSION: u32 = 1;
pub const REDACTED: &str = "[REDACTED]";

/// Credential names are compared without punctuation or case. Never include a
/// rejected name/value in diagnostics. Authentication state belongs to the client.
pub fn credential_name(name: &str) -> bool {
    if name.len() >= MAX_TEXT_BYTES {
        return true;
    }
    let name: String = name
        .chars()
        .map(fold_width)
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_uppercase)
        .collect();
    canonical_credential_name(&name)
}

fn canonical_credential_name(name: &str) -> bool {
    [
        "APIKEY",
        "APITOKEN",
        "ACCESSTOKEN",
        "REFRESHTOKEN",
        "IDTOKEN",
        "AUTHTOKEN",
        "SESSIONTOKEN",
        "CLIENTSECRET",
        "PASSWORD",
        "PRIVATEKEY",
        "SECRETACCESSKEY",
    ]
    .iter()
    .any(|suffix| name.ends_with(suffix))
        || matches!(
            name,
            "CREDENTIALS"
                | "CODEXAUTH"
                | "AUTHJSON"
                | "GITHUBTOKEN"
                | "GHTOKEN"
                | "HFTOKEN"
                | "NPMTOKEN"
                | "JWTSECRET"
                | "DATABASEURL"
                | "AWSACCESSKEYID"
                | "AWSSESSIONTOKEN"
        )
}

fn fold_width(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

fn scan_text_view(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("\\u") && !text.chars().any(|c| fold_width(c) != c) {
        return text.into();
    }
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'u') {
            let mut probe = chars.clone();
            probe.next();
            let digits: String = probe.by_ref().take(4).collect();
            if digits.len() == 4
                && let Some(decoded) = u32::from_str_radix(&digits, 16)
                    .ok()
                    .and_then(char::from_u32)
            {
                output.push(fold_width(decoded));
                chars = probe;
                continue;
            }
        }
        output.push(fold_width(c));
    }
    output.into()
}

/// Recognizable credential material is refused even in identifiers/free text.
/// This supplements source classification; it cannot classify arbitrary strings.
pub fn credential_text(text: &str) -> bool {
    if text.len() >= MAX_TEXT_BYTES {
        return true;
    }
    let text = scan_text_view(text);
    let lower = text.to_ascii_lowercase();
    // Also cover assignments inside prose/encoded JSON, including duplicate
    // keys that a conventional JSON decoder could otherwise overwrite.
    text.char_indices().any(|(index, c)| {
        if c != ':' && c != '=' {
            return false;
        }
        let before = text[..index].trim_end().trim_end_matches(['"', '\'', '\\']);
        let name = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || "._-".contains(c)))
            .next()
            .unwrap_or("");
        let value = text[index + 1..].trim_start();
        (credential_name(name) && !value.is_empty())
            || (name.eq_ignore_ascii_case("authorization") && authorization(value))
    }) || ["bearer", "basic"].iter().any(|scheme| {
        lower.match_indices(scheme).any(|(index, _)| {
            let tail = &lower[index + scheme.len()..];
            (index == 0 || !lower.as_bytes()[index - 1].is_ascii_alphanumeric())
                && tail.starts_with(char::is_whitespace)
                && {
                    let length = tail
                        .trim_start()
                        .bytes()
                        .take_while(|b| b.is_ascii_alphanumeric() || b"._-/+=".contains(b))
                        .count();
                    if *scheme == "basic" {
                        length >= 16 && length % 4 == 0
                    } else {
                        length >= 12
                    }
                }
        })
    }) || lower.match_indices("-----begin ").any(|(index, header)| {
        lower[index + header.len()..]
            .split_once("-----")
            .is_some_and(|(label, _)| {
                !label.contains(['\r', '\n'])
                    && (label.ends_with("private key") || label == "pgp private key block")
            })
    }) || database_credentials(&lower)
        || text
            .split(|c: char| !(c.is_ascii_alphanumeric() || "._-".contains(c)))
            .any(|word| word.split('.').any(credential_token) || jwt(word))
}

fn authorization(value: &str) -> bool {
    let value = value.trim_start_matches(['"', '\'', '\\']);
    ["bearer", "basic"].iter().any(|scheme| {
        value
            .get(..scheme.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
            && value[scheme.len()..].starts_with(char::is_whitespace)
    })
}

fn credential_token(word: &str) -> bool {
    [
        ("sk-", 16),
        ("ghp_", 20),
        ("gho_", 20),
        ("ghu_", 20),
        ("ghs_", 20),
        ("ghr_", 20),
        ("github_pat_", 20),
        ("npm_", 20),
        ("hf_", 20),
    ]
    .iter()
    .any(|(prefix, minimum)| {
        word.match_indices(prefix).any(|(index, _)| {
            (index == 0 || !word.as_bytes()[index - 1].is_ascii_alphanumeric())
                && word.len() - index - prefix.len() >= *minimum
        })
    }) || (word.len() == 20
        && (word.starts_with("AKIA") || word.starts_with("ASIA"))
        && word
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()))
}

fn jwt(word: &str) -> bool {
    let mut parts = word.split('.');
    parts
        .next()
        .is_some_and(|head| head.starts_with("eyJ") && head.len() >= 8)
        && parts.next().is_some_and(|body| body.len() >= 8)
        && parts.next().is_some_and(|signature| signature.len() >= 8)
        && parts.next().is_none()
}

fn database_credentials(text: &str) -> bool {
    text.match_indices("://").any(|(index, _)| {
        let scheme = text[..index]
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c))
            .next()
            .unwrap_or("");
        let vendor = scheme.split('+').next().unwrap_or("");
        matches!(
            vendor,
            "postgres"
                | "postgresql"
                | "mysql"
                | "mariadb"
                | "mongodb"
                | "redis"
                | "rediss"
                | "mssql"
                | "sqlserver"
        ) && text[index + 3..]
            .split(|c: char| c.is_whitespace() || "/?#\"'<>".contains(c))
            .next()
            .and_then(|authority| authority.rsplit_once('@'))
            .is_some_and(|(user_info, _)| {
                user_info.contains('%')
                    || user_info
                        .split_once(':')
                        .is_some_and(|(_, password)| !password.is_empty())
            })
    })
}

/// Iterative and bounded, including JSON object keys and escaped JSON strings.
pub fn credential_free(value: &Value) -> bool {
    credential_free_values(std::iter::once(value))
}

pub fn credential_free_values<'a>(values: impl IntoIterator<Item = &'a Value>) -> bool {
    let mut budget = ScanBudget {
        bytes: MAX_SCAN_BYTES,
        nodes: MAX_NODES,
    };
    values.into_iter().all(|value| budget.check(value, 0))
}

/// Inspect text and, where present, its decoded JSON representation.
pub fn credential_free_payload(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    !credential_text(text)
        && serde_json::from_slice::<Value>(bytes).map_or(true, |value| credential_free(&value))
}

pub fn redact_diagnostic(input: &str) -> &str {
    if credential_text(input) {
        REDACTED
    } else {
        input
    }
}

struct ScanBudget {
    bytes: usize,
    nodes: usize,
}

impl ScanBudget {
    fn charge(&mut self, text: &str) -> bool {
        let Some(remaining) = self.bytes.checked_sub(text.len()) else {
            return false;
        };
        self.bytes = remaining;
        true
    }

    fn check(&mut self, value: &Value, encoded_depth: usize) -> bool {
        if encoded_depth > 8 {
            return false;
        }
        let mut pending = vec![(value, 0)];
        while let Some((value, depth)) = pending.pop() {
            if depth > 64 || self.nodes == 0 {
                return false;
            }
            self.nodes -= 1;
            match value {
                Value::Object(object) => {
                    if object.len() > self.nodes.saturating_sub(pending.len())
                        || object.iter().any(|(key, value)| {
                            !self.charge(key)
                                || credential_name(key)
                                || credential_text(key)
                                || (key.eq_ignore_ascii_case("authorization")
                                    && value
                                        .as_str()
                                        .is_some_and(|text| authorization(text.trim_start())))
                        })
                    {
                        return false;
                    }
                    pending.extend(object.values().map(|v| (v, depth + 1)));
                }
                Value::Array(values) => {
                    if values.len() > self.nodes.saturating_sub(pending.len()) {
                        return false;
                    }
                    pending.extend(values.iter().map(|v| (v, depth + 1)));
                }
                Value::String(text) => {
                    if !self.charge(text) || credential_text(text) {
                        return false;
                    }
                    // Encoded objects/arrays are refused wholesale when they carry
                    // credential fields. They never bypass the boundary as opaque text.
                    if text.trim_start().starts_with(['{', '[']) {
                        if let Ok(decoded) = serde_json::from_str::<Value>(text) {
                            if !self.check(&decoded, encoded_depth + 1) {
                                return false;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        true
    }
}

/// Explicitly classified payloads cannot become inline client content. Apply to
/// documents, not provenance: SECRET metadata may accompany an opaque reference.
pub fn inline_allowed(document: &Value) -> bool {
    let mut pending = vec![(document, 0)];
    let mut nodes = 0;
    while let Some((value, depth)) = pending.pop() {
        nodes += 1;
        if depth > 64 || nodes > 200_000 {
            return false;
        }
        match value {
            Value::Object(object) => {
                if object.get("sensitivity").is_some_and(|v| v == "SECRET")
                    || object.get("reference_only").is_some_and(|v| v == true)
                {
                    return false;
                }
                pending.extend(object.values().map(|v| (v, depth + 1)));
            }
            Value::Array(values) => pending.extend(values.iter().map(|v| (v, depth + 1))),
            _ => {}
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn credentials_in_fields_free_text_keys_and_encoded_json_fail_closed() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/codex-security/credentials.json"
        ))
        .unwrap();
        for name in fixture["names"].as_array().unwrap() {
            let name = name.as_str().unwrap();
            assert!(credential_name(name), "{name}");
            assert!(!credential_free(&json!({name:"OPAQUE_FAKE_CREDENTIAL"})));
        }
        for value in fixture["values"].as_array().unwrap() {
            assert!(credential_text(value.as_str().unwrap()));
            assert!(!credential_free(&json!({"nested":[{"note":value}]})));
            assert!(!credential_free(&json!({value.as_str().unwrap():true})));
        }
        assert!(!credential_free(
            &json!({"Authorization":"Basic RkFLRV9DUkVERU5USUFMOjAxMjM="})
        ));
        assert!(!credential_free(&json!({"Authorization":"Bearer x"})));
        assert!(!credential_free(&json!({"authorization":"Basic eA=="})));
        assert!(!credential_free(
            &json!({"text":"{\"api_key\":\"opaque\"}"})
        ));
        assert!(credential_text("prefix OPENAI_API_KEY=opaque suffix"));
        assert!(!credential_free(
            &json!({"text":"{\"x\":{\"api_key\":\"opaque\"},\"x\":{}}"})
        ));
        assert!(credential_free(
            &json!({"authorization":{"decision":"allow"},"reference":{"id":"task-1"},
            "provenance":[{"sensitivity":"CONFIDENTIAL"}],"text":"[broken", "json":"{\"ok\":true}", "values":[null,false,3]})
        ));
        assert!(!credential_text("sk-short is a task identifier"));
        assert!(!credential_text("task-architecture-analysis"));
        assert!(!credential_text(
            "Basic functionality and bearer tokens are described here."
        ));
    }

    #[test]
    fn hardening_corpus_covers_variations_malformed_payloads_and_aggregate_limits() {
        for sample in [
            "npm_token = synthetic",
            "jwt.secret: synthetic",
            "ＤＡＴＡＢＡＳＥ＿ＵＲＬ=postgresql://db.example.test/demo",
            r#"{"note":"\u0067hp_ThisIsOnlyASyntheticFixture123456""#,
            "AKIAZZZZZZZZZZZZZZZZ",
            "Authorization: Bearer\u{00a0}SYNTHETIC_0123456789",
            "-----BEGIN OPENSSH PRIVATE KEY-----\r\nfixture\r\n-----END OPENSSH PRIVATE KEY-----",
            "postgresql+driver://user:fixture@db.example.test:5432/demo",
            "redis://user%3Afixture@cache.example.test/1",
        ] {
            assert!(!credential_free_payload(sample.as_bytes()), "{sample}");
            assert_eq!(redact_diagnostic(sample), REDACTED);
        }
        assert!(!credential_free_payload(&[0xff]));
        assert!(!credential_free_payload(
            br#"{"note":"irrelevant","JWT_SECRET":"opaque","JWT_SECRET":null}"#
        ));
        for sample in [
            "Read the documentation about JWT and NPM tokens.",
            "postgresql://service@db.example.test:5432/demo",
            "postgresql://db.example.test/demo",
            "-----BEGIN PUBLIC KEY-----\nfixture",
            "ghp_short is a prefix example",
        ] {
            assert!(credential_free_payload(sample.as_bytes()), "{sample}");
            assert_eq!(redact_diagnostic(sample), sample);
        }
        let safe = Value::String("x".repeat(MAX_TEXT_BYTES - 1));
        assert!(credential_free_values([&safe; 8]));
        assert!(!credential_free_values([&safe; 9]));
    }

    #[test]
    fn scans_are_bounded_and_classified_documents_remain_opaque() {
        let mut deep = json!(null);
        for _ in 0..66 {
            deep = json!([deep]);
        }
        assert!(!credential_free(&deep));
        assert!(!inline_allowed(&deep));
        let wide = Value::Array(vec![Value::Null; 200_001]);
        assert!(!credential_free(&wide));
        assert!(!inline_allowed(&wide));
        assert!(!credential_free(&json!("x".repeat(1_048_576))));
        let mut encoded = json!({"ok":true});
        for _ in 0..10 {
            encoded = json!([encoded.to_string()]);
        }
        assert!(!credential_free(&encoded));
        for classification in [
            json!({"sensitivity":"SECRET","text":"OPAQUE"}),
            json!({"reference_only":true,"text":"OPAQUE"}),
        ] {
            assert!(!inline_allowed(&json!({"nested":[classification]})));
        }
        assert!(inline_allowed(
            &json!({"reference_only":false,"sensitivity":"CONFIDENTIAL","text":"allowed"})
        ));
    }
}
