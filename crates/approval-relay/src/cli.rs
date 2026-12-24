use async_trait::async_trait;
use chrono::Utc;
use std::io::{self, BufRead, Write};
use std::sync::Arc;
use uuid::Uuid;

use crate::types::{ApprovalDecision, ApprovalRequest, Approver, Outcome};

/// Trait abstracting terminal I/O for testing.
#[async_trait]
pub trait Tty: Send + Sync {
    /// Print a prompt to the terminal (no newline appended).
    fn print(&self, msg: &str);
    /// Print a line to the terminal (newline appended).
    fn println(&self, msg: &str);
    /// Read a line from the terminal (blocking, run on blocking thread).
    fn read_line(&self) -> io::Result<String>;
}

/// Default implementation using stdin/stdout.
pub struct StdinStdoutTty;

#[async_trait]
impl Tty for StdinStdoutTty {
    fn print(&self, msg: &str) {
        print!("{msg}");
        let _ = io::stdout().flush();
    }

    fn println(&self, msg: &str) {
        println!("{msg}");
    }

    fn read_line(&self) -> io::Result<String> {
        let stdin = io::stdin();
        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        Ok(line)
    }
}

/// Maximum number of bytes of a single request rendered on the terminal.
const MAX_DISPLAY_BYTES: usize = 64 * 1024;

/// Unrecognized answers tolerated before a request is denied.
const MAX_UNRECOGNIZED_ANSWERS: usize = 5;

/// Escape everything that is not printable ASCII so request fields cannot
/// move the cursor, recolor the screen, hide text behind bidirectional
/// controls, or draw a fake prompt.
pub fn escape_terminal(text: &str) -> String {
    use std::fmt::Write as _;
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_ascii_graphic() || ch == ' ' {
            escaped.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                let _ = write!(escaped, "\\u{unit:04x}");
            }
        }
    }
    escaped
}

/// Short identifier the operator must type to decide a request.
pub fn prompt_id(request_id: &Uuid) -> String {
    let mut id = request_id.simple().to_string();
    id.truncate(8);
    id
}

/// Parse an operator answer. Only `approve <id>` and `deny <id>` naming the
/// request currently on screen are accepted; bare `y`/`yes` is not.
fn parse_answer(line: &str, id: &str) -> Option<Outcome> {
    let mut words = line.split_whitespace();
    let verb = words.next()?;
    let answered_id = words.next()?;
    if words.next().is_some() || !answered_id.eq_ignore_ascii_case(id) {
        return None;
    }
    if verb.eq_ignore_ascii_case("approve") {
        Some(Outcome::Approve)
    } else if verb.eq_ignore_ascii_case("deny") {
        Some(Outcome::Deny)
    } else {
        None
    }
}

/// Owns the single thread that reads from the terminal.
///
/// A line is only read on demand, so nothing is consumed while no prompt is
/// on screen. When a prompt is abandoned mid-read (the request was resolved
/// on another channel) the read stays in flight; the next prompt receives
/// that line and discards it unless it names the new request.
struct LineReader {
    demand: std::sync::mpsc::Sender<()>,
    lines: tokio::sync::mpsc::Receiver<io::Result<String>>,
    in_flight: bool,
}

impl LineReader {
    fn spawn<T: Tty + 'static>(tty: Arc<T>) -> Self {
        let (demand, demand_rx) = std::sync::mpsc::channel::<()>();
        let (lines_tx, lines) = tokio::sync::mpsc::channel(1);
        let spawned = std::thread::Builder::new()
            .name("approval-cli-input".into())
            .spawn(move || {
                while demand_rx.recv().is_ok() {
                    let line = tty.read_line();
                    if lines_tx.blocking_send(line).is_err() {
                        break;
                    }
                }
            });
        if let Err(e) = spawned {
            // Both channel ends owned by the closure are gone, so every
            // prompt sees closed input and denies.
            tracing::error!("Failed to start approval input thread: {e}");
        }
        Self {
            demand,
            lines,
            in_flight: false,
        }
    }

    /// Next line from the terminal, or `None` once input is closed.
    async fn next_line(&mut self) -> Option<io::Result<String>> {
        if !self.in_flight {
            self.demand.send(()).ok()?;
            self.in_flight = true;
        }
        let line = self.lines.recv().await;
        self.in_flight = false;
        line
    }
}

/// CLI approval prompter that displays approval requests in the terminal.
///
/// Prompts are serialized: one request is on screen at a time, and the
/// operator must name it (`approve <id>` / `deny <id>`) to decide it.
pub struct CliPrompter<T: Tty> {
    tty: Arc<T>,
    user_label: String,
    /// Held for the whole lifetime of a prompt; serializes prompts.
    reader: tokio::sync::Mutex<LineReader>,
}

impl<T: Tty + 'static> CliPrompter<T> {
    /// Create a new CLI prompter with the given TTY and user label.
    pub fn new(tty: T, user_label: impl Into<String>) -> Self {
        let tty = Arc::new(tty);
        Self {
            reader: tokio::sync::Mutex::new(LineReader::spawn(tty.clone())),
            tty,
            user_label: user_label.into(),
        }
    }

    /// Display an approval request and block until the user responds.
    ///
    /// This is a blocking operation and must be run on a blocking thread
    /// (for example `tokio::task::spawn_blocking`) or outside a runtime; it
    /// panics when called directly from an async task. Prefer [`Self::prompt`].
    pub fn prompt_sync(&self, req: &ApprovalRequest) -> ApprovalDecision {
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => handle.block_on(self.prompt(req)),
            Err(_) => match tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
            {
                Ok(runtime) => runtime.block_on(self.prompt(req)),
                Err(e) => {
                    self.tty.println(&format!("  Error starting prompt: {e}"));
                    self.system_decision(
                        req.request_id,
                        Outcome::Deny,
                        "prompt runtime unavailable",
                    )
                }
            },
        }
    }

    /// Display an approval request and wait for the operator to decide it.
    ///
    /// The request is denied when input closes, and expires at
    /// `req.expires_at` whether or not the operator answered. Dropping the
    /// returned future abandons the prompt; a line typed afterwards is not
    /// applied to any other request.
    pub async fn prompt(&self, req: &ApprovalRequest) -> ApprovalDecision {
        let mut reader = self.reader.lock().await;
        let id = prompt_id(&req.request_id);

        if Utc::now() >= req.expires_at {
            return self.system_decision(
                req.request_id,
                Outcome::Expired,
                "request expired before it could be shown",
            );
        }

        let args = escape_terminal(
            &serde_json::to_string(&req.args_redacted).unwrap_or_else(|_| "<unprintable>".into()),
        );
        let fields = [
            ("Request:  ", id.clone()),
            ("Tool:     ", escape_terminal(&req.tool)),
            ("Agent:    ", escape_terminal(&req.agent_name)),
            ("Target:   ", escape_terminal(&req.target)),
            ("Risk:     ", escape_terminal(&req.risk_label)),
            ("Context:  ", escape_terminal(&req.context_id)),
            ("Expires:  ", req.expires_at.to_string()),
        ];
        let rendered_len = args.len() + fields.iter().map(|(_, v)| v.len()).sum::<usize>();
        if rendered_len > MAX_DISPLAY_BYTES {
            // Never ask for a decision on a request that was not shown in full.
            self.tty.println(&format!(
                "  Request {id} is too large to display in full; denied."
            ));
            return self.system_decision(
                req.request_id,
                Outcome::Deny,
                "request exceeds terminal display limit",
            );
        }

        self.tty.println("");
        self.tty
            .println("╔══════════════════════════════════════════╗");
        self.tty
            .println("║        APPROVAL REQUIRED                ║");
        self.tty
            .println("╠══════════════════════════════════════════╣");
        for (label, value) in &fields {
            self.tty.println(&format!("║ {label} {value}"));
        }
        self.tty.println("║");
        self.tty.println(&format!("║ Args: {args}"));
        self.tty
            .println("╚══════════════════════════════════════════╝");
        self.tty.println("");

        let mut unrecognized = 0usize;
        loop {
            self.tty
                .print(&format!("  Type \"approve {id}\" or \"deny {id}\" > "));

            let remaining = (req.expires_at - Utc::now())
                .to_std()
                .unwrap_or(std::time::Duration::ZERO);
            let line = tokio::select! {
                biased;
                _ = tokio::time::sleep(remaining) => {
                    self.tty.println("");
                    self.tty.println(&format!("  → EXPIRED ({id})"));
                    return self.system_decision(
                        req.request_id,
                        Outcome::Expired,
                        "request expired without a decision",
                    );
                }
                line = reader.next_line() => line,
            };

            let line = match line {
                Some(Ok(line)) if !line.is_empty() => line,
                Some(Err(e)) => {
                    self.tty.println(&format!("  Error reading input: {e}"));
                    return self.make_decision(req.request_id, Outcome::Deny, Some("input error"));
                }
                // A read of zero bytes is end of input.
                Some(Ok(_)) | None => {
                    self.tty.println("  Input closed.");
                    return self.make_decision(req.request_id, Outcome::Deny, Some("input closed"));
                }
            };

            if Utc::now() >= req.expires_at {
                self.tty.println(&format!("  → EXPIRED ({id})"));
                return self.system_decision(
                    req.request_id,
                    Outcome::Expired,
                    "decision arrived after expires_at",
                );
            }

            match parse_answer(&line, &id) {
                Some(outcome) => {
                    let reason = match outcome {
                        Outcome::Approve => None,
                        _ => Some("denied by operator"),
                    };
                    let decision = self.make_decision(req.request_id, outcome, reason);
                    let label = if decision.approved() {
                        "APPROVED"
                    } else {
                        "DENIED"
                    };
                    self.tty.println(&format!("  → {label} ({id})"));
                    return decision;
                }
                None => {
                    unrecognized += 1;
                    if unrecognized >= MAX_UNRECOGNIZED_ANSWERS {
                        self.tty.println(&format!("  → DENIED ({id})"));
                        return self.make_decision(
                            req.request_id,
                            Outcome::Deny,
                            Some("too many unrecognized answers"),
                        );
                    }
                    self.tty.println(&format!(
                        "  Not accepted. Answer for request {id} by typing its id."
                    ));
                }
            }
        }
    }

    /// Tell the operator that a request was decided on another channel, so a
    /// prompt that vanished from under them is not mistaken for a new one.
    pub fn announce_resolved_elsewhere(&self, request_id: &Uuid, outcome: Outcome) {
        self.tty.println("");
        self.tty.println(&format!(
            "  → request {} was resolved on another channel ({outcome:?}); terminal input for it is ignored",
            prompt_id(request_id)
        ));
    }

    fn system_decision(
        &self,
        request_id: Uuid,
        outcome: Outcome,
        reason: &str,
    ) -> ApprovalDecision {
        ApprovalDecision {
            request_id,
            outcome,
            approver: Approver::System,
            reason: Some(reason.to_string()),
            decided_at: Utc::now(),
        }
    }

    fn make_decision(
        &self,
        request_id: Uuid,
        outcome: Outcome,
        reason: Option<&str>,
    ) -> ApprovalDecision {
        ApprovalDecision {
            request_id,
            outcome,
            approver: Approver::Cli {
                user: self.user_label.clone(),
            },
            reason: reason.map(String::from),
            decided_at: Utc::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Test TTY that records output and returns canned input.
    struct MockTty {
        input: Mutex<Vec<String>>,
        output: Mutex<Vec<String>>,
    }

    impl MockTty {
        fn new(input_lines: Vec<&str>) -> Self {
            Self {
                input: Mutex::new(input_lines.into_iter().rev().map(String::from).collect()),
                output: Mutex::new(Vec::new()),
            }
        }

        fn output_lines(&self) -> Vec<String> {
            self.output.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl Tty for MockTty {
        fn print(&self, msg: &str) {
            self.output.lock().unwrap().push(msg.to_string());
        }
        fn println(&self, msg: &str) {
            self.output.lock().unwrap().push(format!("{msg}\n"));
        }
        fn read_line(&self) -> io::Result<String> {
            self.input
                .lock()
                .unwrap()
                .pop()
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "no more input"))
        }
    }

    fn sample_request() -> ApprovalRequest {
        ApprovalRequest {
            request_id: Uuid::new_v4(),
            context_id: "ctx-test".into(),
            agent_name: "test-agent".into(),
            tool: "dangerous_tool".into(),
            args_redacted: serde_json::json!({"flag": true}),
            target: "10.0.0.1".into(),
            risk_label: "critical".into(),
            requested_at: Utc::now(),
            expires_at: Utc::now() + chrono::Duration::minutes(10),
        }
    }

    fn answer(verb: &str, req: &ApprovalRequest) -> String {
        format!("{verb} {}\n", prompt_id(&req.request_id))
    }

    /// TTY whose reads block until the test supplies a line.
    struct ChannelTty {
        lines: Mutex<std::sync::mpsc::Receiver<String>>,
        output: Arc<Mutex<Vec<String>>>,
    }

    impl ChannelTty {
        fn open() -> (
            Self,
            std::sync::mpsc::Sender<String>,
            Arc<Mutex<Vec<String>>>,
        ) {
            let (tx, rx) = std::sync::mpsc::channel();
            let output = Arc::new(Mutex::new(Vec::new()));
            (
                Self {
                    lines: Mutex::new(rx),
                    output: output.clone(),
                },
                tx,
                output,
            )
        }
    }

    #[async_trait]
    impl Tty for ChannelTty {
        fn print(&self, msg: &str) {
            self.output.lock().unwrap().push(msg.to_string());
        }
        fn println(&self, msg: &str) {
            self.output.lock().unwrap().push(format!("{msg}\n"));
        }
        fn read_line(&self) -> io::Result<String> {
            self.lines
                .lock()
                .unwrap()
                .recv()
                .map_err(|_| io::Error::new(io::ErrorKind::UnexpectedEof, "closed"))
        }
    }

    #[test]
    fn prompt_approve() {
        let req = sample_request();
        let tty = MockTty::new(vec![answer("approve", &req).as_str()]);
        let prompter = CliPrompter::new(tty, "operator");
        let decision = prompter.prompt_sync(&req);

        assert!(decision.approved());
        assert!(matches!(decision.approver, Approver::Cli { ref user } if user == "operator"));
    }

    #[test]
    fn prompt_deny_explicit() {
        let req = sample_request();
        let tty = MockTty::new(vec![answer("deny", &req).as_str()]);
        let prompter = CliPrompter::new(tty, "operator");
        let decision = prompter.prompt_sync(&req);

        assert!(!decision.approved());
        assert_eq!(decision.outcome, Outcome::Deny);
    }

    #[test]
    fn bare_yes_does_not_approve() {
        let req = sample_request();
        let tty = MockTty::new(vec!["y\n", "yes\n", "approve\n", "\n"]);
        let prompter = CliPrompter::new(tty, "operator");
        let decision = prompter.prompt_sync(&req);

        assert!(!decision.approved());
    }

    #[test]
    fn answer_for_another_request_is_ignored() {
        let req = sample_request();
        let other = sample_request();
        let tty = MockTty::new(vec![
            answer("approve", &other).as_str(),
            answer("deny", &req).as_str(),
        ]);
        let prompter = CliPrompter::new(tty, "operator");
        let decision = prompter.prompt_sync(&req);

        assert_eq!(decision.outcome, Outcome::Deny);
        assert_eq!(decision.reason.as_deref(), Some("denied by operator"));
    }

    #[test]
    fn prompt_deny_on_io_error() {
        let tty = MockTty::new(vec![]); // no input lines = EOF
        let prompter = CliPrompter::new(tty, "operator");
        let decision = prompter.prompt_sync(&sample_request());

        assert!(!decision.approved());
    }

    #[test]
    fn prompt_deny_on_end_of_input() {
        // A zero-byte read is how stdin reports EOF.
        let tty = MockTty::new(vec![""]);
        let prompter = CliPrompter::new(tty, "operator");
        let decision = prompter.prompt_sync(&sample_request());

        assert_eq!(decision.outcome, Outcome::Deny);
    }

    #[test]
    fn prompt_displays_request_info() {
        let req = sample_request();
        let tty = MockTty::new(vec![answer("approve", &req).as_str()]);
        let prompter = CliPrompter::new(tty, "operator");
        prompter.prompt_sync(&req);

        let output = prompter.tty.output_lines().join("");
        assert!(output.contains("dangerous_tool"));
        assert!(output.contains("10.0.0.1"));
        assert!(output.contains("critical"));
        assert!(output.contains("test-agent"));
        assert!(output.contains("APPROVED"));
        assert!(output.contains(&prompt_id(&req.request_id)));
    }

    #[test]
    fn request_fields_are_escaped_for_the_terminal() {
        let mut req = sample_request();
        req.tool = "tool\u{1b}[2J\nApprove? [y/N]".into();
        req.target = "host\u{202e}txt.exe".into();
        req.args_redacted = serde_json::json!({"note": "caf\u{e9}\u{7}"});
        let tty = MockTty::new(vec![answer("deny", &req).as_str()]);
        let prompter = CliPrompter::new(tty, "operator");
        prompter.prompt_sync(&req);

        let output = prompter.tty.output_lines().join("");
        assert!(!output.contains('\u{1b}'));
        assert!(!output.contains('\u{202e}'));
        assert!(!output.contains('\u{7}'));
        assert!(output.contains("tool\\u001b[2J\\u000aApprove? [y/N]"));
        assert!(output.contains("host\\u202etxt.exe"));
    }

    #[test]
    fn already_expired_request_is_not_prompted() {
        let mut req = sample_request();
        req.expires_at = Utc::now() - chrono::Duration::seconds(1);
        let tty = MockTty::new(vec![answer("approve", &req).as_str()]);
        let prompter = CliPrompter::new(tty, "operator");
        let decision = prompter.prompt_sync(&req);

        assert_eq!(decision.outcome, Outcome::Expired);
        assert!(prompter.tty.output_lines().is_empty());
    }

    #[tokio::test]
    async fn unanswered_prompt_expires() {
        let (tty, _lines, _output) = ChannelTty::open();
        let prompter = CliPrompter::new(tty, "operator");
        let mut req = sample_request();
        req.expires_at = Utc::now() + chrono::Duration::milliseconds(100);

        let decision = prompter.prompt(&req).await;
        assert_eq!(decision.outcome, Outcome::Expired);
        assert!(matches!(decision.approver, Approver::System));
    }

    #[tokio::test]
    async fn abandoned_prompt_does_not_leak_input_into_next_request() {
        let (tty, lines, _output) = ChannelTty::open();
        let prompter = CliPrompter::new(tty, "operator");
        let first = sample_request();
        let second = sample_request();

        // The first request is resolved on another channel while its read is
        // still pending: the caller drops the prompt.
        let abandoned = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            prompter.prompt(&first),
        )
        .await;
        assert!(abandoned.is_err());

        // The operator's late answer for the first request must not decide
        // the second one.
        lines.send(answer("approve", &first)).unwrap();
        lines.send(answer("deny", &second)).unwrap();

        let decision = prompter.prompt(&second).await;
        assert_eq!(decision.request_id, second.request_id);
        assert_eq!(decision.outcome, Outcome::Deny);
        assert_eq!(decision.reason.as_deref(), Some("denied by operator"));
    }

    #[tokio::test]
    async fn concurrent_prompts_are_shown_one_at_a_time() {
        let (tty, lines, output) = ChannelTty::open();
        let prompter = Arc::new(CliPrompter::new(tty, "operator"));
        let first = sample_request();
        let second = sample_request();

        let handles: Vec<_> = [first.clone(), second.clone()]
            .into_iter()
            .map(|req| {
                let prompter = prompter.clone();
                tokio::spawn(async move { prompter.prompt(&req).await })
            })
            .collect();

        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        // Only one request is on screen while both are waiting.
        let shown = output
            .lock()
            .unwrap()
            .iter()
            .filter(|line| line.contains("APPROVAL REQUIRED"))
            .count();
        assert_eq!(shown, 1);

        // Whichever request is on screen ignores the answer for the other.
        for _ in 0..2 {
            lines.send(answer("approve", &first)).unwrap();
            lines.send(answer("approve", &second)).unwrap();
        }
        for handle in handles {
            assert!(handle.await.unwrap().approved());
        }
    }
}
