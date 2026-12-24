use chrono::Utc;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

use crate::audit::ApprovalAuditLogger;
use crate::cli::{CliPrompter, Tty};
use crate::slack_relay::SlackApprovalRelay;
use crate::types::{ApprovalDecision, ApprovalRequest, Approver, Outcome};

/// Dual-channel approval dispatcher that races CLI and Slack channels.
///
/// When a request arrives, it is sent to both channels simultaneously.
/// The first channel to respond wins, and the other is cancelled/updated.
/// Terminal prompts are shown one at a time, however many requests are in
/// flight.
pub struct DualChannelDispatcher<T: Tty + 'static> {
    /// CLI prompter for terminal-based approvals.
    pub cli: Arc<CliPrompter<T>>,
    /// Optional Slack relay for button-based approvals.
    pub slack: Option<Arc<SlackApprovalRelay>>,
    /// Audit logger for all approval events.
    pub audit: Arc<ApprovalAuditLogger>,
}

impl<T: Tty + 'static> DualChannelDispatcher<T> {
    /// Handle a single approval request.
    ///
    /// If Slack is configured, races CLI and Slack channels. If CLI-only,
    /// prompts on the terminal directly. The winning decision is sent
    /// back via the `respond` channel.
    pub async fn handle_one(
        &self,
        req: ApprovalRequest,
        respond: oneshot::Sender<ApprovalDecision>,
    ) {
        let request_id = req.request_id;

        // A request that cannot be recorded is not put in front of anyone.
        if let Err(e) = self.audit.log_request(&req).await {
            tracing::error!(%request_id, "Audit log write failed; denying request: {e}");
            let _ = respond.send(ApprovalDecision {
                request_id,
                outcome: Outcome::Deny,
                approver: Approver::System,
                reason: Some("audit log write failed; request denied".into()),
                decided_at: Utc::now(),
            });
            return;
        }

        match &self.slack {
            Some(slack) => {
                self.race_cli_and_slack(req, respond, slack.clone()).await;
            }
            None => {
                // CLI-only mode. The prompter enforces `expires_at`.
                let decision = self.cli.prompt(&req).await;
                let decision = self.audit.record_decision(decision).await;
                let _ = respond.send(decision);
            }
        }
    }

    /// Race CLI prompt against Slack buttons. First responder wins.
    async fn race_cli_and_slack(
        &self,
        req: ApprovalRequest,
        respond: oneshot::Sender<ApprovalDecision>,
        slack: Arc<SlackApprovalRelay>,
    ) {
        let request_id = req.request_id;

        // Create a oneshot for the Slack path
        let (slack_tx, slack_rx) = oneshot::channel::<ApprovalDecision>();

        // Post to Slack (non-blocking)
        let req_for_slack = req.clone();
        let slack_post = slack.clone();
        let audit_ref = self.audit.clone();
        let slack_post_task = tokio::spawn(async move {
            if let Err(e) = slack_post.post_request(req_for_slack, slack_tx).await {
                tracing::error!("Failed to post Slack approval: {e}");
                let _ = audit_ref
                    .log_error(request_id, &format!("slack post failed: {e}"))
                    .await;
            }
        });

        // Race: first response wins. Dropping the CLI prompt releases the
        // terminal for the next request, and a line the operator types for
        // this one afterwards names a request that is no longer on screen,
        // so it is ignored.
        let mut cli_prompt = Box::pin(self.cli.prompt(&req));
        let (cli_decision, slack_decision) = tokio::select! {
            decision = &mut cli_prompt => (Some(decision), None),
            // A closed Slack channel (the post failed) decides nothing.
            slack_result = slack_rx => (None, slack_result.ok()),
        };

        if let Some(decision) = slack_decision {
            // The Slack relay audits its own decisions before sending.
            drop(cli_prompt);
            self.cli
                .announce_resolved_elsewhere(&request_id, decision.outcome);
            let _ = respond.send(decision);
            return;
        }

        // Without Slack the terminal prompt stands alone; it enforces
        // `expires_at` itself.
        let decision = match cli_decision {
            Some(decision) => decision,
            None => cli_prompt.await,
        };
        // The audited decision is the one both channels report.
        let decision = self.audit.record_decision(decision).await;
        let outcome = decision.outcome;
        let approver_label = match &decision.approver {
            Approver::Cli { user } => user.clone(),
            _ => "CLI".into(),
        };
        let _ = respond.send(decision);

        // Update the Slack message to show the resolved state. The post may
        // still be in flight; wait for it so the message it registers is
        // taken out of the pending map and finalized instead of left behind.
        let _ = slack_post_task.await;
        if let Some((orig_req, ts)) = slack.take_channel_ts(&request_id) {
            slack
                .finalize_resolution(&orig_req, outcome, &approver_label, &Some(ts))
                .await;
        }
    }
}

/// Run the dispatcher loop, consuming requests from the channel.
///
/// Each request is handled in a spawned task for concurrency.
pub async fn run<T: Tty + 'static>(
    dispatcher: Arc<DualChannelDispatcher<T>>,
    mut rx: mpsc::Receiver<(ApprovalRequest, oneshot::Sender<ApprovalDecision>)>,
) {
    while let Some((req, respond)) = rx.recv().await {
        let d = dispatcher.clone();
        tokio::spawn(async move { d.handle_one(req, respond).await });
    }
    tracing::info!("Approval dispatcher channel closed, shutting down");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Tty;
    use async_trait::async_trait;
    use std::io;
    use std::sync::Mutex;
    use uuid::Uuid;

    /// TTY that answers the request currently on screen with a fixed verb.
    struct AnswerTty {
        verb: &'static str,
        prompt: Mutex<String>,
    }

    impl AnswerTty {
        fn new(verb: &'static str) -> Self {
            Self {
                verb,
                prompt: Mutex::new(String::new()),
            }
        }
    }

    #[async_trait]
    impl Tty for AnswerTty {
        fn print(&self, msg: &str) {
            *self.prompt.lock().unwrap() = msg.to_string();
        }
        fn println(&self, _msg: &str) {}
        fn read_line(&self) -> io::Result<String> {
            // The prompt reads: Type "approve <id>" or "deny <id>" >
            let prompt = self.prompt.lock().unwrap().clone();
            let id = prompt
                .split("\"approve ")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or_default();
            Ok(format!("{} {}\n", self.verb, id))
        }
    }

    /// TTY that never answers; reads fail once the test drops the sender.
    struct SilentTty(Mutex<std::sync::mpsc::Receiver<String>>);

    #[async_trait]
    impl Tty for SilentTty {
        fn print(&self, _msg: &str) {}
        fn println(&self, _msg: &str) {}
        fn read_line(&self) -> io::Result<String> {
            self.0
                .lock()
                .unwrap()
                .recv()
                .map_err(|_| io::Error::new(io::ErrorKind::UnexpectedEof, "closed"))
        }
    }

    fn sample_request() -> ApprovalRequest {
        ApprovalRequest {
            request_id: Uuid::new_v4(),
            context_id: "ctx-1".into(),
            agent_name: "test-agent".into(),
            tool: "test_tool".into(),
            args_redacted: serde_json::json!({}),
            target: "10.0.0.1".into(),
            risk_label: "high".into(),
            requested_at: Utc::now(),
            expires_at: Utc::now() + chrono::Duration::minutes(10),
        }
    }

    #[tokio::test]
    async fn cli_only_approve() {
        let dir = tempfile::tempdir().unwrap();
        let audit = Arc::new(ApprovalAuditLogger::new(dir.path().join("audit.jsonl")));
        let cli = Arc::new(CliPrompter::new(AnswerTty::new("approve"), "tester"));

        let dispatcher = Arc::new(DualChannelDispatcher {
            cli,
            slack: None,
            audit,
        });

        let (tx, rx_oneshot) = oneshot::channel();
        dispatcher.handle_one(sample_request(), tx).await;

        let decision = rx_oneshot.await.unwrap();
        assert!(decision.approved());
        assert!(matches!(decision.approver, Approver::Cli { ref user } if user == "tester"));
    }

    #[tokio::test]
    async fn cli_only_deny() {
        let dir = tempfile::tempdir().unwrap();
        let audit = Arc::new(ApprovalAuditLogger::new(dir.path().join("audit.jsonl")));
        let cli = Arc::new(CliPrompter::new(AnswerTty::new("deny"), "tester"));

        let dispatcher = Arc::new(DualChannelDispatcher {
            cli,
            slack: None,
            audit,
        });

        let (tx, rx_oneshot) = oneshot::channel();
        dispatcher.handle_one(sample_request(), tx).await;

        let decision = rx_oneshot.await.unwrap();
        assert!(!decision.approved());
        assert_eq!(decision.outcome, Outcome::Deny);
    }

    #[tokio::test]
    async fn cli_only_request_expires_without_an_answer() {
        let dir = tempfile::tempdir().unwrap();
        let audit = Arc::new(ApprovalAuditLogger::new(dir.path().join("audit.jsonl")));
        let (_keep_open, lines) = std::sync::mpsc::channel();
        let cli = Arc::new(CliPrompter::new(SilentTty(Mutex::new(lines)), "tester"));

        let dispatcher = Arc::new(DualChannelDispatcher {
            cli,
            slack: None,
            audit,
        });

        let mut req = sample_request();
        req.expires_at = Utc::now() + chrono::Duration::milliseconds(100);
        let (tx, rx_oneshot) = oneshot::channel();
        dispatcher.handle_one(req, tx).await;

        let decision = rx_oneshot.await.unwrap();
        assert_eq!(decision.outcome, Outcome::Expired);
    }

    #[tokio::test]
    async fn audit_failure_denies_an_approved_request() {
        let dir = tempfile::tempdir().unwrap();
        // The audit log's parent directory does not exist.
        let audit = Arc::new(ApprovalAuditLogger::new(
            dir.path().join("missing").join("audit.jsonl"),
        ));
        let cli = Arc::new(CliPrompter::new(AnswerTty::new("approve"), "tester"));

        let dispatcher = Arc::new(DualChannelDispatcher {
            cli,
            slack: None,
            audit,
        });

        let (tx, rx_oneshot) = oneshot::channel();
        dispatcher.handle_one(sample_request(), tx).await;

        let decision = rx_oneshot.await.unwrap();
        assert_eq!(decision.outcome, Outcome::Deny);
        assert!(matches!(decision.approver, Approver::System));
    }

    #[tokio::test]
    async fn failed_slack_post_leaves_the_terminal_prompt_in_charge() {
        let dir = tempfile::tempdir().unwrap();
        let audit_path = dir.path().join("audit.jsonl");
        let audit = Arc::new(ApprovalAuditLogger::new(&audit_path));
        let (answer, lines) = std::sync::mpsc::channel();
        let cli = Arc::new(CliPrompter::new(SilentTty(Mutex::new(lines)), "tester"));
        // A token that is not a valid header value fails the post before any
        // network use.
        let slack = Arc::new(SlackApprovalRelay::new(
            crate::config::ResolvedSlackConfig {
                bot_token: "bad\ntoken".into(),
                signing_secret: "test-secret".into(),
                channel_id: "C123".into(),
                callback_port: 3456,
                callback_bind: std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                approver_user_ids: vec!["U_APPROVER".into()],
            },
            audit.clone(),
        ));

        let dispatcher = Arc::new(DualChannelDispatcher {
            cli,
            slack: Some(slack),
            audit,
        });

        let req = sample_request();
        let id = crate::cli::prompt_id(&req.request_id);
        let (tx, rx_oneshot) = oneshot::channel();
        let handle = tokio::spawn(async move { dispatcher.handle_one(req, tx).await });

        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let log = tokio::fs::read_to_string(&audit_path)
                    .await
                    .unwrap_or_default();
                if log.contains("slack post failed") {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the Slack post failure is audited");
        // Let the dispatcher observe the closed Slack channel.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        answer.send(format!("approve {id}\n")).unwrap();
        let decision = rx_oneshot.await.unwrap();
        assert!(decision.approved());
        assert!(matches!(decision.approver, Approver::Cli { ref user } if user == "tester"));
        handle.await.unwrap();

        let log = tokio::fs::read_to_string(&audit_path).await.unwrap();
        assert!(!log.contains("Slack channel closed"));
    }

    #[tokio::test]
    async fn run_loop_processes_multiple_requests() {
        let dir = tempfile::tempdir().unwrap();
        let audit = Arc::new(ApprovalAuditLogger::new(dir.path().join("audit.jsonl")));
        let cli = Arc::new(CliPrompter::new(AnswerTty::new("approve"), "tester"));

        let dispatcher = Arc::new(DualChannelDispatcher {
            cli,
            slack: None,
            audit,
        });

        let (tx, rx) = mpsc::channel(16);

        // Spawn the run loop
        let d = dispatcher.clone();
        let handle = tokio::spawn(async move { run(d, rx).await });

        // Send two requests
        let (resp1_tx, resp1_rx) = oneshot::channel();
        let (resp2_tx, resp2_rx) = oneshot::channel();

        tx.send((sample_request(), resp1_tx)).await.unwrap();
        tx.send((sample_request(), resp2_tx)).await.unwrap();

        let d1 = resp1_rx.await.unwrap();
        let d2 = resp2_rx.await.unwrap();

        assert!(d1.approved());
        assert!(d2.approved());

        // Drop sender to close the loop
        drop(tx);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn audit_log_written_on_cli_decision() {
        let dir = tempfile::tempdir().unwrap();
        let audit_path = dir.path().join("audit.jsonl");
        let audit = Arc::new(ApprovalAuditLogger::new(&audit_path));
        let cli = Arc::new(CliPrompter::new(AnswerTty::new("approve"), "auditor"));

        let dispatcher = Arc::new(DualChannelDispatcher {
            cli,
            slack: None,
            audit,
        });

        let (tx, rx_oneshot) = oneshot::channel();
        dispatcher.handle_one(sample_request(), tx).await;

        let _ = rx_oneshot.await.unwrap();

        // Give the file system a moment
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let content = tokio::fs::read_to_string(&audit_path).await.unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert!(
            lines.len() >= 2,
            "Expected at least 2 audit lines, got {}",
            lines.len()
        );
    }
}
