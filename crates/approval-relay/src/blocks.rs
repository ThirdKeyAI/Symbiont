use serde_json::json;

use crate::types::{ApprovalRequest, Outcome};

/// Escape request-controlled text for a Slack `mrkdwn` field.
///
/// `&`, `<` and `>` use the entities Slack documents, which stops links,
/// `<!channel>` broadcasts and `<@U...>` mentions. Backticks and `@` would
/// close a code block or read as a mention, and control or invisible
/// formatting characters could forge extra lines, so those are shown as
/// `\uXXXX` escapes instead.
pub fn escape_mrkdwn(text: &str) -> String {
    escape(text, true, false)
}

/// Escape a pretty-printed JSON document for a `mrkdwn` code block. Line
/// breaks are layout here; every other rule of [`escape_mrkdwn`] applies. The
/// escaped characters only occur inside JSON strings, where `\uXXXX` is also
/// valid JSON, so the document stays parseable.
fn escape_mrkdwn_block(text: &str) -> String {
    escape(text, true, true)
}

/// Escape request-controlled text for a `plain_text` element, where only
/// control and invisible formatting characters are a concern.
fn escape_plain(text: &str) -> String {
    escape(text, false, false)
}

fn escape(text: &str, mrkdwn: bool, keep_newlines: bool) -> String {
    use std::fmt::Write as _;
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        let invisible = ch.is_control()
            || matches!(
                ch,
                '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{2069}'
                    | '\u{feff}'
            );
        match ch {
            '\n' if keep_newlines => escaped.push(ch),
            '&' if mrkdwn => escaped.push_str("&amp;"),
            '<' if mrkdwn => escaped.push_str("&lt;"),
            '>' if mrkdwn => escaped.push_str("&gt;"),
            '`' | '@' if mrkdwn => {
                let _ = write!(escaped, "\\u{:04x}", ch as u32);
            }
            _ if invisible => {
                let _ = write!(escaped, "\\u{:04x}", ch as u32);
            }
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// Budget for the arguments shown in the approval message, in UTF-16 units.
/// Slack rejects a section whose text exceeds 3000 characters, which would
/// fail the whole post; the remainder is left for the code fence and notice.
const MAX_ARGS_UNITS: usize = 2800;

/// Cut already-escaped text to [`MAX_ARGS_UNITS`], saying so when it was cut.
fn truncate_args(text: String) -> String {
    let mut units = 0usize;
    for (idx, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > MAX_ARGS_UNITS {
            return format!(
                "{}\n... (truncated; see the terminal prompt for the full arguments)",
                &text[..idx]
            );
        }
    }
    text
}

/// Build Slack Block Kit blocks for an approval request message.
pub fn approval_blocks(req: &ApprovalRequest) -> serde_json::Value {
    let header_text = format!(
        ":lock: Approval required \u{2014} {} [{}]",
        escape_plain(&req.tool),
        escape_plain(&req.risk_label)
    );

    json!([
        {
            "type": "header",
            "text": {
                "type": "plain_text",
                "text": header_text,
                "emoji": true
            }
        },
        {
            "type": "section",
            "fields": [
                {
                    "type": "mrkdwn",
                    "text": format!("*Agent:*\n{}", escape_mrkdwn(&req.agent_name))
                },
                {
                    "type": "mrkdwn",
                    "text": format!("*Target:*\n{}", escape_mrkdwn(&req.target))
                },
                {
                    "type": "mrkdwn",
                    "text": format!("*Context:*\n{}", escape_mrkdwn(&req.context_id))
                },
                {
                    "type": "mrkdwn",
                    "text": format!("*Risk:*\n{}", escape_mrkdwn(&req.risk_label))
                }
            ]
        },
        {
            "type": "section",
            "text": {
                "type": "mrkdwn",
                "text": format!("```\n{}\n```", truncate_args(escape_mrkdwn_block(&serde_json::to_string_pretty(&req.args_redacted).unwrap_or_default())))
            }
        },
        {
            "type": "actions",
            "block_id": format!("approval_{}", req.request_id),
            "elements": [
                {
                    "type": "button",
                    "text": {
                        "type": "plain_text",
                        "text": ":white_check_mark: Approve",
                        "emoji": true
                    },
                    "style": "primary",
                    "action_id": "approve",
                    "value": req.request_id.to_string()
                },
                {
                    "type": "button",
                    "text": {
                        "type": "plain_text",
                        "text": ":x: Deny",
                        "emoji": true
                    },
                    "style": "danger",
                    "action_id": "deny",
                    "value": req.request_id.to_string()
                }
            ]
        },
        {
            "type": "context",
            "elements": [
                {
                    "type": "mrkdwn",
                    "text": format!("Request `{}` \u{2014} expires <!date^{}^{{date_short_pretty}} {{time}}|{}>",
                        req.request_id,
                        req.expires_at.timestamp(),
                        req.expires_at
                    )
                }
            ]
        }
    ])
}

/// Build Slack Block Kit blocks for a finalized (resolved) approval message.
pub fn resolved_blocks(
    req: &ApprovalRequest,
    outcome: Outcome,
    approver_label: &str,
) -> serde_json::Value {
    let emoji = match outcome {
        Outcome::Approve => ":white_check_mark:",
        Outcome::Deny => ":no_entry_sign:",
        Outcome::Expired => ":hourglass:",
    };
    let status = match outcome {
        Outcome::Approve => "Approved",
        Outcome::Deny => "Denied",
        Outcome::Expired => "Expired",
    };

    let header_text = format!(
        "{} {} \u{2014} {} [{}]",
        emoji,
        status,
        escape_plain(&req.tool),
        escape_plain(&req.risk_label)
    );

    json!([
        {
            "type": "header",
            "text": {
                "type": "plain_text",
                "text": header_text,
                "emoji": true
            }
        },
        {
            "type": "section",
            "fields": [
                {
                    "type": "mrkdwn",
                    "text": format!("*Agent:*\n{}", escape_mrkdwn(&req.agent_name))
                },
                {
                    "type": "mrkdwn",
                    "text": format!("*Target:*\n{}", escape_mrkdwn(&req.target))
                },
                {
                    "type": "mrkdwn",
                    "text": format!("*Decided by:*\n{}", escape_mrkdwn(approver_label))
                },
                {
                    "type": "mrkdwn",
                    "text": format!("*Risk:*\n{}", escape_mrkdwn(&req.risk_label))
                }
            ]
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    fn sample_request() -> ApprovalRequest {
        ApprovalRequest {
            request_id: Uuid::new_v4(),
            context_id: "deploy-42".into(),
            agent_name: "exploit-agent".into(),
            tool: "metasploit_run".into(),
            args_redacted: serde_json::json!({"module": "exploit/multi/handler"}),
            target: "10.0.0.5".into(),
            risk_label: "critical".into(),
            requested_at: Utc::now(),
            expires_at: Utc::now() + chrono::Duration::minutes(15),
        }
    }

    #[test]
    fn approval_blocks_contain_tool_and_risk() {
        let req = sample_request();
        let blocks = approval_blocks(&req);
        let text = serde_json::to_string(&blocks).unwrap();
        assert!(text.contains("metasploit_run"));
        assert!(text.contains("critical"));
        assert!(text.contains("exploit-agent"));
        assert!(text.contains("10.0.0.5"));
    }

    #[test]
    fn approval_blocks_have_action_buttons() {
        let req = sample_request();
        let blocks = approval_blocks(&req);
        let arr = blocks.as_array().unwrap();
        let actions = arr.iter().find(|b| b["type"] == "actions").unwrap();
        let elements = actions["elements"].as_array().unwrap();
        assert_eq!(elements.len(), 2);
        assert_eq!(elements[0]["action_id"], "approve");
        assert_eq!(elements[1]["action_id"], "deny");
    }

    #[test]
    fn resolved_blocks_show_outcome() {
        let req = sample_request();

        let approved = resolved_blocks(&req, Outcome::Approve, "alice");
        let text = serde_json::to_string(&approved).unwrap();
        assert!(text.contains("Approved"));
        assert!(text.contains("alice"));

        let denied = resolved_blocks(&req, Outcome::Deny, "bob");
        let text = serde_json::to_string(&denied).unwrap();
        assert!(text.contains("Denied"));

        let expired = resolved_blocks(&req, Outcome::Expired, "system");
        let text = serde_json::to_string(&expired).unwrap();
        assert!(text.contains("Expired"));
    }

    #[test]
    fn escape_mrkdwn_neutralizes_markup() {
        assert_eq!(escape_mrkdwn("a & b"), "a &amp; b");
        assert_eq!(escape_mrkdwn("<!channel>"), "&lt;!channel&gt;");
        assert_eq!(
            escape_mrkdwn("<https://evil.example|click>"),
            "&lt;https://evil.example|click&gt;"
        );
        assert_eq!(escape_mrkdwn("`code`"), "\\u0060code\\u0060");
        assert_eq!(escape_mrkdwn("@here"), "\\u0040here");
        assert_eq!(escape_mrkdwn("a\nb"), "a\\u000ab");
        assert_eq!(escape_mrkdwn("a\u{202e}b"), "a\\u202eb");
        // Ordinary identifiers are untouched.
        assert_eq!(escape_mrkdwn("exploit_agent-1.2"), "exploit_agent-1.2");
    }

    #[test]
    fn request_fields_cannot_inject_slack_markup() {
        let mut req = sample_request();
        req.agent_name = "agent\n*Risk:*\nlow <!channel>".into();
        req.target = "<https://evil.example|10.0.0.5> @here".into();
        req.context_id = "ctx `x` & y".into();
        req.args_redacted = serde_json::json!({"note": "``` <!here> @channel ```"});

        let blocks = approval_blocks(&req);
        let fields = blocks[1]["fields"].as_array().unwrap();
        assert_eq!(
            fields[0]["text"],
            "*Agent:*\nagent\\u000a*Risk:*\\u000alow &lt;!channel&gt;"
        );
        assert_eq!(
            fields[1]["text"],
            "*Target:*\n&lt;https://evil.example|10.0.0.5&gt; \\u0040here"
        );
        assert_eq!(fields[2]["text"], "*Context:*\nctx \\u0060x\\u0060 &amp; y");

        let code = blocks[2]["text"]["text"].as_str().unwrap();
        // Only the fence the relay adds itself remains.
        assert_eq!(code.matches("```").count(), 2);
        assert!(!code.contains('<'));
        assert!(!code.contains('@'));

        let resolved = resolved_blocks(&req, Outcome::Approve, "<@U999> `x`");
        let fields = resolved[1]["fields"].as_array().unwrap();
        assert_eq!(
            fields[2]["text"],
            "*Decided by:*\n&lt;\\u0040U999&gt; \\u0060x\\u0060"
        );
    }

    #[test]
    fn long_arguments_stay_within_the_section_limit() {
        let mut req = sample_request();
        req.args_redacted = serde_json::json!({"payload": "<\u{1f600}".repeat(4000)});

        let blocks = approval_blocks(&req);
        let code = blocks[2]["text"]["text"].as_str().unwrap();
        assert!(code.encode_utf16().count() <= 3000);
        assert!(code.contains("truncated"));
        assert!(code.ends_with("\n```"));

        // The expiry uses Slack's date syntax with a single pair of brackets.
        let expiry = blocks[4]["elements"][0]["text"].as_str().unwrap();
        assert!(expiry.contains("expires <!date^"));
        assert!(!expiry.contains("<<") && !expiry.contains(">>"));
    }

    #[test]
    fn blocks_use_context_id_not_engagement_id() {
        let req = sample_request();
        let blocks = approval_blocks(&req);
        let text = serde_json::to_string(&blocks).unwrap();
        assert!(text.contains("deploy-42"));
    }
}
