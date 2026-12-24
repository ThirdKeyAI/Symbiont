//! `symbi policy evaluate` — Cedar policy evaluation for tool inputs.
//!
//! Reads a JSON tool-call event from stdin, loads `.cedar` policy files from
//! a directory, evaluates the request through the `cedar-policy` crate, and
//! prints the decision on stdout (`allow` or `deny`) plus a human-readable
//! reason. Designed to be invoked from the symbi-claude-code plugin's
//! PreToolUse hook (see `scripts/policy-guard.sh`).
//!
//! ## Input format (Claude Code PreToolUse hook payload)
//!
//! ```json
//! { "tool_name": "Bash",
//!   "tool_input": { "command": "git push origin main" } }
//! ```
//!
//! ## Cedar request mapping
//!
//! - principal:  `Symbi::Agent::"claude-code"`
//! - action:     `Symbi::Action::"tool_call::<tool_name>"`
//! - resource:   `Symbi::Resource::"default"`
//! - context:    `{ tool_input: <tool_input as Cedar record> }`
//!
//! Policies can branch on `context.tool_input.command`, etc.
//!
//! ## Exit codes
//!
//! - `0`  — emitted decision (allow/deny). Hook reads stdout to decide.
//! - `2`  — invalid input or invalid policies (operator error).
//! - `3`  — built without `cedar` feature; the decision is `deny` because
//!   nothing can be enforced.
//!
//! ## Missing policies
//!
//! A missing policies directory, a directory with no `.cedar` files, and a
//! build without the `cedar` feature all produce `deny`. Operators who want
//! the permissive behavior for local development must opt in explicitly by
//! setting `SYMBI_POLICY_ALLOW_MISSING=1`.

/// Environment variable that opts in to `allow` when no policies can be
/// evaluated (directory absent, no `.cedar` files, or no `cedar` feature).
const ALLOW_MISSING_ENV: &str = "SYMBI_POLICY_ALLOW_MISSING";

use clap::ArgMatches;
use serde_json::json;
use std::io::Read;
use std::path::PathBuf;

pub async fn run(matches: &ArgMatches) {
    match matches.subcommand() {
        Some(("evaluate", sub)) => cmd_evaluate(sub),
        _ => {
            eprintln!("Usage: symbi policy evaluate --stdin --policies <DIR>");
            std::process::exit(2);
        }
    }
}

fn cmd_evaluate(matches: &ArgMatches) {
    let read_stdin = matches.get_flag("stdin");
    let input_file = matches.get_one::<String>("input").map(PathBuf::from);
    let policies_dir = matches
        .get_one::<String>("policies")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("./policies"));
    let json_only = matches.get_flag("json");

    if !read_stdin && input_file.is_none() {
        eprintln!("symbi policy evaluate requires --stdin or --input <FILE>");
        std::process::exit(2);
    }

    let input_raw = if read_stdin {
        let mut buf = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut buf) {
            eprintln!("policy evaluate: cannot read stdin: {}", e);
            std::process::exit(2);
        }
        buf
    } else {
        match std::fs::read_to_string(input_file.as_ref().unwrap()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "policy evaluate: cannot read input file {}: {}",
                    input_file.as_ref().unwrap().display(),
                    e
                );
                std::process::exit(2);
            }
        }
    };

    let event: serde_json::Value = match serde_json::from_str(&input_raw) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("policy evaluate: input is not valid JSON: {}", e);
            std::process::exit(2);
        }
    };

    let tool_name = event
        .get("tool_name")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let tool_input = event.get("tool_input").cloned().unwrap_or(json!({}));

    let allow_missing = std::env::var(ALLOW_MISSING_ENV).as_deref() == Ok("1");
    let decision = evaluate(tool_name, &tool_input, &policies_dir, allow_missing);

    let out = json!({
        "decision":     decision.verdict,
        "reason":       decision.reason,
        "tool":         tool_name,
        "policies_dir": policies_dir.display().to_string(),
    });
    let json_text = serde_json::to_string(&out).unwrap_or_else(|_| "{}".into());

    if json_only {
        // Caller wants structured output for programmatic consumption.
        println!("{}", json_text);
    } else {
        // Default: bare verdict on stdout (shell hooks do `[ "$D" = "deny" ]`),
        // structured detail on stderr (visible in logs, lost when hook redirects 2>/dev/null).
        println!("{}", decision.verdict);
        eprintln!("{}", json_text);
    }

    if !cfg!(feature = "cedar") && decision.verdict == "deny" {
        std::process::exit(3);
    }
}

/// Decision used when there is nothing to evaluate against. Deny unless the
/// operator explicitly opted in to the permissive behavior.
fn missing_policies_decision(allow_missing: bool, what: String) -> Decision {
    if allow_missing {
        Decision {
            verdict: "allow",
            reason: format!("{what}; allowing because {ALLOW_MISSING_ENV}=1 is set"),
        }
    } else {
        Decision {
            verdict: "deny",
            reason: format!("{what}; denying (set {ALLOW_MISSING_ENV}=1 to allow when no policies can be evaluated)"),
        }
    }
}

struct Decision {
    verdict: &'static str,
    reason: String,
}

#[cfg(feature = "cedar")]
fn evaluate(
    tool_name: &str,
    tool_input: &serde_json::Value,
    policies_dir: &std::path::Path,
    allow_missing: bool,
) -> Decision {
    use cedar_policy::{
        Authorizer, Context, Decision as CedarDecision, EntityUid, Policy, PolicyId, PolicySet,
        Request,
    };
    use std::str::FromStr;

    if !policies_dir.exists() {
        return missing_policies_decision(
            allow_missing,
            format!(
                "policies directory '{}' does not exist",
                policies_dir.display()
            ),
        );
    }

    let mut policy_set = PolicySet::new();
    let mut loaded_count = 0usize;
    let entries = match std::fs::read_dir(policies_dir) {
        Ok(e) => e,
        Err(e) => {
            return Decision {
                verdict: "deny",
                reason: format!(
                    "cannot read policies directory '{}': {}",
                    policies_dir.display(),
                    e
                ),
            };
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("cedar") {
            continue;
        }
        let source = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                return Decision {
                    verdict: "deny",
                    reason: format!("cannot read policy {}: {}", path.display(), e),
                };
            }
        };
        // Cedar can parse multiple policies from one file; assign deterministic
        // ids derived from the filename so a syntax error names the offender.
        let id_base = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("policy");
        match PolicySet::from_str(&source) {
            Ok(set) => {
                // `PolicySet::policies()` iterates in an unspecified order.
                // The parser names policies `policy0`, `policy1`, ... in
                // source order, so sort on that to keep ids stable.
                let mut parsed: Vec<&Policy> = set.policies().collect();
                parsed.sort_by_key(|p| {
                    let id = p.id().to_string();
                    let position = id
                        .strip_prefix("policy")
                        .and_then(|n| n.parse::<usize>().ok())
                        .unwrap_or(usize::MAX);
                    (position, id)
                });
                for (idx, p) in parsed.into_iter().enumerate() {
                    let new_id = PolicyId::from_str(&format!("{}_{}", id_base, idx))
                        .unwrap_or_else(|_| p.id().clone());
                    let pol = match Policy::parse(Some(new_id), p.to_string()) {
                        Ok(pol) => pol,
                        Err(e) => {
                            return Decision {
                                verdict: "deny",
                                reason: format!(
                                    "policy {}_{} in {} could not be loaded: {}",
                                    id_base,
                                    idx,
                                    path.display(),
                                    e
                                ),
                            };
                        }
                    };
                    if let Err(e) = policy_set.add(pol) {
                        return Decision {
                            verdict: "deny",
                            reason: format!("policy add failed for {}: {}", path.display(), e),
                        };
                    }
                    loaded_count += 1;
                }
            }
            Err(e) => {
                return Decision {
                    verdict: "deny",
                    reason: format!("Cedar parse error in {}: {}", path.display(), e),
                };
            }
        }
    }

    if loaded_count == 0 {
        return missing_policies_decision(
            allow_missing,
            format!(
                "no .cedar policies loaded from '{}'",
                policies_dir.display()
            ),
        );
    }

    let principal = match EntityUid::from_str(r#"Symbi::Agent::"claude-code""#) {
        Ok(u) => u,
        Err(e) => {
            return Decision {
                verdict: "deny",
                reason: format!("internal: failed to build principal: {}", e),
            };
        }
    };
    let action_str = format!(r#"Symbi::Action::"tool_call::{}""#, escape_eid(tool_name));
    let action = match EntityUid::from_str(&action_str) {
        Ok(u) => u,
        Err(e) => {
            return Decision {
                verdict: "deny",
                reason: format!("internal: failed to build action '{}': {}", action_str, e),
            };
        }
    };
    // A forbid written in the runtime's form (`Action::"tool_call::x"`) can
    // never match this request. Deny instead of ignoring it.
    if let Some(reason) =
        symbi_runtime::reasoning::cedar_gate::forbid_in_other_namespace(&policy_set, &action)
    {
        return Decision {
            verdict: "deny",
            reason,
        };
    }
    let resource = match EntityUid::from_str(r#"Symbi::Resource::"default""#) {
        Ok(u) => u,
        Err(e) => {
            return Decision {
                verdict: "deny",
                reason: format!("internal: failed to build resource: {}", e),
            };
        }
    };

    let context_value = json!({ "tool_input": tool_input });
    let context = match Context::from_json_value(context_value, None) {
        Ok(c) => c,
        Err(e) => {
            return Decision {
                verdict: "deny",
                reason: format!("internal: failed to build Cedar context: {}", e),
            };
        }
    };

    let request = match Request::new(principal, action, resource, context, None) {
        Ok(r) => r,
        Err(e) => {
            return Decision {
                verdict: "deny",
                reason: format!("internal: failed to build Cedar request: {}", e),
            };
        }
    };

    let entities = cedar_policy::Entities::empty();
    let response = Authorizer::new().is_authorized(&request, &policy_set, &entities);
    let determining: Vec<String> = response
        .diagnostics()
        .reason()
        .map(|p| p.to_string())
        .collect();

    // Cedar skips a policy that errors during evaluation. A skipped `forbid`
    // would let a broad `permit` win, so any evaluation error is a deny.
    let errors: Vec<String> = response
        .diagnostics()
        .errors()
        .map(|e| e.to_string())
        .collect();
    if !errors.is_empty() {
        return Decision {
            verdict: "deny",
            reason: format!("policy evaluation errors: {}", errors.join("; ")),
        };
    }

    match response.decision() {
        CedarDecision::Allow => Decision {
            verdict: "allow",
            reason: if determining.is_empty() {
                format!(
                    "allowed by default (no policies forbid this; {} loaded)",
                    loaded_count
                )
            } else {
                format!("allow policies matched: {}", determining.join(", "))
            },
        },
        CedarDecision::Deny => Decision {
            verdict: "deny",
            reason: if determining.is_empty() {
                format!(
                    "denied by default-deny ({} policies loaded, none allow this)",
                    loaded_count
                )
            } else {
                format!("deny policies matched: {}", determining.join(", "))
            },
        },
    }
}

#[cfg(not(feature = "cedar"))]
fn evaluate(
    _tool_name: &str,
    _tool_input: &serde_json::Value,
    _policies_dir: &std::path::Path,
    allow_missing: bool,
) -> Decision {
    eprintln!(
        "warning: symbi was built without the 'cedar' feature; policies cannot be evaluated. \
         Rebuild with `cargo build --features cedar` to enforce Cedar policies."
    );
    missing_policies_decision(
        allow_missing,
        "cedar feature disabled at build time".to_string(),
    )
}

#[cfg(feature = "cedar")]
fn escape_eid(s: &str) -> String {
    // Cedar EID strings live inside double quotes; we escape backslash and quote.
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_policies_deny_unless_opted_in() {
        let denied = missing_policies_decision(false, "no policies".to_string());
        assert_eq!(denied.verdict, "deny");
        assert!(denied.reason.contains(ALLOW_MISSING_ENV));

        let allowed = missing_policies_decision(true, "no policies".to_string());
        assert_eq!(allowed.verdict, "allow");
    }

    #[cfg(feature = "cedar")]
    fn write_policy(dir: &std::path::Path, name: &str, source: &str) {
        std::fs::write(dir.join(name), source).unwrap();
    }

    #[cfg(feature = "cedar")]
    #[test]
    fn absent_directory_denies_by_default() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("does-not-exist");

        let denied = evaluate("Bash", &json!({}), &missing, false);
        assert_eq!(denied.verdict, "deny");

        let allowed = evaluate("Bash", &json!({}), &missing, true);
        assert_eq!(allowed.verdict, "allow");
    }

    #[cfg(feature = "cedar")]
    #[test]
    fn directory_without_cedar_files_denies_by_default() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.txt"), "not a policy").unwrap();

        let denied = evaluate("Bash", &json!({}), dir.path(), false);
        assert_eq!(denied.verdict, "deny");

        let allowed = evaluate("Bash", &json!({}), dir.path(), true);
        assert_eq!(allowed.verdict, "allow");
    }

    #[cfg(feature = "cedar")]
    #[test]
    fn erroring_forbid_denies_despite_broad_permit() {
        let dir = tempfile::tempdir().unwrap();
        write_policy(
            dir.path(),
            "rules.cedar",
            r#"permit(principal, action, resource);
forbid(principal, action, resource) when { context.missing_field like "x" };"#,
        );

        let decision = evaluate("Bash", &json!({"command": "ls"}), dir.path(), false);
        assert_eq!(decision.verdict, "deny");
        assert!(
            decision.reason.contains("policy evaluation errors"),
            "{}",
            decision.reason
        );
        // Ids follow source order: the forbid is the second policy.
        assert!(decision.reason.contains("rules_1"), "{}", decision.reason);
    }

    #[cfg(feature = "cedar")]
    #[test]
    fn policy_ids_follow_source_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut source = String::new();
        for _ in 0..11 {
            source.push_str("permit(principal, action, resource) when { false };\n");
        }
        source.push_str(
            r#"forbid(principal, action, resource) when { context.tool_input.command like "rm*" };"#,
        );
        write_policy(dir.path(), "rules.cedar", &source);

        for _ in 0..5 {
            let decision = evaluate("Bash", &json!({"command": "rm -rf /"}), dir.path(), false);
            assert_eq!(decision.verdict, "deny");
            assert!(decision.reason.contains("rules_11"), "{}", decision.reason);
        }
    }
}
