// These types and methods are used by the TUI tasks that follow this scaffold.
#![allow(dead_code)]

use crate::commands::{self, CommandResult};
use crate::completion;
use crate::fleet_runner::FleetRunnerFactory;
use crate::orchestrator::{Orchestrator, OrchestratorResponse};
use crate::session;
use repl_core::{ReplEngine, RuntimeBridge};
use std::sync::Arc;
use throbber_widgets_tui::ThrobberState;
use tokio::sync::oneshot;

/// The two input modes for the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    /// Bare text goes to orchestrator agent.
    Orchestrator,
    /// Bare text is evaluated as DSL.
    Dsl,
}

/// Scrollable conversation entry.
#[derive(Debug, Clone)]
pub struct OutputEntry {
    /// Who produced this entry.
    pub source: EntrySource,
    /// Rendered text content.
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntrySource {
    User,
    System,
    Agent(String),
    Error,
    /// Dimmed per-turn metadata line (tokens / iterations / duration)
    /// emitted immediately after an agent reply.
    Meta,
    /// A tool invocation inside the ORGA loop — rendered as a card
    /// with `●` header, `⎿`-indented output, and (for edit-shaped
    /// tools) a diff view. The `ToolCallEntry` carries everything
    /// needed to render without a separate state table.
    ToolCall(ToolCallEntry),
    /// Out-of-band agent / runtime notification — e.g. an agent
    /// spawned, a cron job fired, a policy denial from elsewhere in
    /// the runtime, a channel message arrived. Rendered as a dim
    /// single-line banner with an icon keyed on `NoticeKind`.
    Notice {
        kind: NoticeKind,
        /// Short label shown before the content (e.g. "cron:daily",
        /// "agent:writer", "policy").
        source_label: String,
    },
}

/// Notice severity → icon + color in the feed. Mirrors tracing's
/// Info/Warn/Error plus a dedicated Success for completed-work events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Rendering state for a single tool invocation.
#[derive(Debug, Clone)]
pub struct ToolCallEntry {
    /// Stable id used to pair live-stream updates with the existing
    /// entry (see the journal polling path).
    pub call_id: String,
    /// Tool name.
    pub name: String,
    /// Short one-line summary of the arguments.
    pub args_summary: String,
    /// Raw JSON arguments — kept for diff rendering on edit tools.
    pub args: String,
    /// Observation body. Empty while the tool is still running.
    pub output: String,
    /// True when the tool has returned.
    pub done: bool,
    /// True when the observation indicates an error.
    pub is_error: bool,
    /// True when the card should render as a file diff instead of
    /// plain output.
    pub is_edit: bool,
    /// Whether the user has expanded this card via Ctrl+O. Cards start
    /// collapsed and truncate to a bounded number of visible lines.
    pub expanded: bool,
    /// Wall-clock at which the card was first pushed in-progress.
    /// Used to compute `duration_ms` when the observation arrives.
    /// `None` for cards that appear post-hoc with no streaming.
    pub started_at: Option<std::time::Instant>,
    /// Wall-clock duration of the tool call in milliseconds, once
    /// known. Populated at finalize from `started_at.elapsed()`.
    pub duration_ms: Option<u64>,
}

// Instant makes this type non-Eq/Hash; callers that need equality
// should compare on (call_id, done) or similar semantic fields.
impl PartialEq for ToolCallEntry {
    fn eq(&self, other: &Self) -> bool {
        self.call_id == other.call_id
            && self.name == other.name
            && self.args_summary == other.args_summary
            && self.args == other.args
            && self.output == other.output
            && self.done == other.done
            && self.is_error == other.is_error
            && self.is_edit == other.is_edit
            && self.expanded == other.expanded
            && self.duration_ms == other.duration_ms
    }
}
impl Eq for ToolCallEntry {}

/// Format an `OrchestratorResponse` as the per-turn meta line.
///
/// Shape: `⎿ 1,273 tokens · 2 iter · 4.2s`. The tokens count is
/// thousands-separated; iteration suffix is `iter` (singular) when the
/// value is 1; duration is seconds with one decimal when ≥1 s,
/// milliseconds otherwise.
pub fn format_response_meta(response: &OrchestratorResponse) -> String {
    let tokens = format_thousands(response.tokens_used);
    // Fixed "iter" label regardless of count — keeps the meta line
    // visually stable as iterations tick up mid-turn.
    let duration = if response.duration_ms >= 1_000 {
        format!("{:.1}s", response.duration_ms as f64 / 1000.0)
    } else {
        format!("{}ms", response.duration_ms)
    };
    let mut meta = format!(
        "⎿ {} tokens · {} iter · {}",
        tokens, response.iterations, duration
    );
    if let Some(audit) = &response.audit {
        meta.push_str(&format!(" · audit {}", audit.run_id));
    }
    meta
}

/// Parse an `@<agent> <message>` mention into `(agent, message)`.
///
/// Returns `None` when either the agent name or the message is empty,
/// so the caller can surface a usage hint. The leading `@` is required.
pub fn parse_mention(text: &str) -> Option<(String, String)> {
    let rest = text.strip_prefix('@')?;
    let mut it = rest.splitn(2, char::is_whitespace);
    let name = it.next().unwrap_or("").trim().to_string();
    let msg = it.next().unwrap_or("").trim().to_string();
    if name.is_empty() || msg.is_empty() {
        return None;
    }
    Some((name, msg))
}

fn format_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out.chars().rev().collect()
}

/// One resolution bound to the request reviewed before dispatch.
struct PendingGateResolution {
    id: String,
    approve: bool,
    rx: oneshot::Receiver<Result<(), String>>,
}

/// Top-level application state.
pub struct App {
    /// Current input mode.
    pub mode: InputMode,
    /// Text currently in the input line.
    pub input: String,
    /// Cursor position within input.
    pub cursor: usize,
    /// Conversation history.
    pub output: Vec<OutputEntry>,
    /// Input history for up/down recall.
    pub history: Vec<String>,
    /// Current position in history (-1 = current input).
    pub history_index: Option<usize>,
    /// Whether the sidebar is visible.
    pub sidebar_visible: bool,
    /// Whether to show memory in the sidebar (toggle with Ctrl+M).
    pub sidebar_show_memory: bool,
    /// Cached memory.md content for sidebar display.
    pub memory_content: Option<String>,
    /// Whether the app should quit.
    pub should_quit: bool,
    /// Active agent count (for footer).
    pub active_agents: usize,
    /// Synchronous mirror of the loaded agent fleet (name + description), shared
    /// with the orchestrator executor for the `delegate` tool description.
    pub agent_cards: std::sync::Arc<tokio::sync::RwLock<Vec<crate::agents::AgentCard>>>,
    /// Current model name (for footer).
    pub model_name: String,
    /// Token usage this session (for footer).
    pub tokens_used: u64,
    /// DSL evaluation engine.
    pub engine: ReplEngine,
    /// Shared handle to the runtime bridge. Cloned before the bridge is
    /// moved into `engine` so fleet management commands (`/agents load`)
    /// can register agents against the same registry.
    runtime_bridge: Arc<RuntimeBridge>,
    /// Completion popup state.
    pub completion_candidates: Vec<completion::Candidate>,
    /// Selected index in completion popup.
    pub completion_index: usize,
    /// Whether completion popup is visible.
    pub completion_visible: bool,
    /// Completion replacement start position.
    pub completion_start: usize,
    /// Known entities for @mention completion (name, kind).
    pub entities: Vec<(String, String)>,
    /// Orchestrator agent (None if no inference provider configured).
    pub orchestrator: Option<Arc<tokio::sync::Mutex<Orchestrator>>>,
    /// Remote connection to a running symbi up instance (when attached).
    pub remote: Option<crate::remote::RemoteConnection>,
    /// In-process held-action escalation queue. When set, the Gate panel
    /// approves/denies the orchestrator's own escalations locally (the SAME
    /// `Arc` is wired into the reasoning `EscalationGate` in `main.rs`), so no
    /// runtime attach is needed for HITL approval of `edit_file` / `shell`.
    pub escalation_queue: Option<std::sync::Arc<symbi_runtime::escalation::EscalationQueue>>,
    /// Scroll offset for content area (0 = bottom/latest).
    pub scroll_offset: u16,
    /// Throbber state for loading animation.
    pub throbber_state: ThrobberState,
    /// Pending async result from orchestrator.
    pending_result: Option<oneshot::Receiver<Result<OrchestratorResponse, String>>>,
    /// Label shown next to the throbber while busy.
    pub busy_label: String,
    /// Stable UUID for this shell run. Shown in the resume hint on
    /// exit, and used as the filename for the auto-save snapshot.
    pub session_id: String,
    /// Highest journal sequence number we've already consumed for
    /// live-streaming tool-call cards into the feed. Anything ≤ this
    /// has already been rendered; we scan entries > this on each
    /// async tick and push in-progress `ToolCall` cards when we see
    /// a `ReasoningComplete` event whose actions include tool calls.
    pub journal_seen: u64,
    pub turn_audit: Option<Arc<crate::turn_audit::TurnAudit>>,
    active_turn_started: Option<chrono::DateTime<chrono::Utc>>,
    /// Index into `output` marking the first entry that has NOT yet
    /// been flushed into the terminal scrollback via `insert_before`.
    /// Bumped by `drain_unflushed()` each frame. Enables the inline
    /// viewport model: historical entries live in terminal scrollback,
    /// the viewport only paints the input line + popup + footer.
    pub output_flushed: usize,
    /// Whether the Gate panel (held-action escalation queue) is shown.
    pub gate_visible: bool,
    /// Held actions currently displayed in the Gate panel.
    pub gate_items: Vec<crate::ui::widgets::gate_panel::HeldActionView>,
    /// Index of the selected held action in the Gate panel.
    pub gate_selected: usize,
    /// The complete request explicitly opened for review, independent of row order.
    pub gate_review: Option<crate::ui::widgets::gate_panel::HeldActionView>,
    pub gate_detail_scroll: usize,
    pub gate_message: String,
    gate_resolution: Option<PendingGateResolution>,
    /// In-flight poll of `GET /api/v1/approvals`, resolved on tick.
    gate_poll: Option<
        tokio::sync::oneshot::Receiver<
            Result<Vec<crate::ui::widgets::gate_panel::HeldActionView>, String>,
        >,
    >,
    /// Wall-clock of the last Gate poll dispatch, used to throttle
    /// re-polling to ~1s (the tick rate is far faster).
    gate_last_poll: Option<std::time::Instant>,
    /// Active direct addressee; None = ORCH. Set via `/agent use`.
    pub focus_agent: Option<String>,
    /// Per-agent governed runners, built lazily on first `@name` use.
    pub agent_runners: std::collections::HashMap<String, Arc<tokio::sync::Mutex<Orchestrator>>>,
    /// Pending async result from a direct agent turn: (agent name, receiver).
    pub pending_agent: Option<(
        String,
        tokio::sync::oneshot::Receiver<Result<OrchestratorResponse, String>>,
    )>,
    /// Factory for building per-agent governed runners.
    fleet_factory: Option<FleetRunnerFactory>,
    /// Whether a Cedar policy is present for fleet agents (used for warnings).
    pub policy_present: bool,
    /// Whether the missing-policy hint has already been shown this session.
    policy_hint_shown: bool,
}

impl App {
    pub fn new(
        runtime_bridge: Arc<RuntimeBridge>,
        orchestrator: Option<Orchestrator>,
        agent_cards: std::sync::Arc<tokio::sync::RwLock<Vec<crate::agents::AgentCard>>>,
        fleet_factory: Option<FleetRunnerFactory>,
    ) -> Self {
        let runtime_bridge_handle = Arc::clone(&runtime_bridge);
        let engine = ReplEngine::new(runtime_bridge);
        let model_name = orchestrator
            .as_ref()
            .map(|o| o.model_name().to_string())
            .unwrap_or_else(|| "none".to_string());
        let turn_audit = orchestrator.as_ref().map(|o| o.audit_display());
        let orchestrator = orchestrator.map(|o| Arc::new(tokio::sync::Mutex::new(o)));
        let welcome = if orchestrator.is_some() {
            "Welcome to symbi shell. Type /help for commands, or just talk to the orchestrator."
        } else {
            "Welcome to symbi shell. No inference provider configured — orchestrator disabled.\nSet ANTHROPIC_API_KEY, OPENAI_API_KEY, or OPENROUTER_API_KEY to enable.\nType /help for commands, or /dsl for raw DSL mode."
        };
        Self {
            mode: InputMode::Orchestrator,
            input: String::new(),
            cursor: 0,
            output: vec![OutputEntry {
                source: EntrySource::System,
                content: welcome.to_string(),
            }],
            history: Vec::new(),
            history_index: None,
            sidebar_visible: false,
            sidebar_show_memory: false,
            memory_content: None,
            should_quit: false,
            active_agents: 0,
            agent_cards,
            model_name,
            tokens_used: 0,
            engine,
            runtime_bridge: runtime_bridge_handle,
            completion_candidates: Vec::new(),
            completion_index: 0,
            completion_visible: false,
            completion_start: 0,
            entities: Vec::new(),
            orchestrator,
            remote: None,
            escalation_queue: None,
            scroll_offset: 0,
            throbber_state: ThrobberState::default(),
            pending_result: None,
            busy_label: String::new(),
            session_id: uuid::Uuid::new_v4().to_string(),
            journal_seen: 0,
            turn_audit,
            active_turn_started: None,
            output_flushed: 0,
            gate_visible: false,
            gate_items: Vec::new(),
            gate_selected: 0,
            gate_review: None,
            gate_detail_scroll: 0,
            gate_message: String::new(),
            gate_resolution: None,
            gate_poll: None,
            gate_last_poll: None,
            focus_agent: None,
            agent_runners: std::collections::HashMap::new(),
            pending_agent: None,
            fleet_factory,
            policy_present: false,
            policy_hint_shown: false,
        }
    }

    /// Kick off an async poll of the runtime's held-action queue. The
    /// result is consumed in `on_tick`. No-op when not attached.
    pub fn gate_refresh(&mut self) {
        if self.gate_poll.is_some() {
            return;
        }
        // Local-first: when the in-process escalation queue is wired
        // (orchestrator HITL gate), poll it directly. The Gate panel then
        // approves/denies the orchestrator's own held actions in-process,
        // no runtime attach required.
        if let Some(queue) = self.escalation_queue.clone() {
            let (tx, rx) = oneshot::channel();
            self.gate_poll = Some(rx);
            self.gate_last_poll = Some(std::time::Instant::now());
            tokio::spawn(async move {
                let pending = queue.list_pending_async().await;
                let views: Vec<crate::ui::widgets::gate_panel::HeldActionView> = pending
                    .iter()
                    .filter_map(|action| {
                        let json = serde_json::to_value(action).ok()?;
                        crate::ui::widgets::gate_panel::HeldActionView::from_json(&json)
                    })
                    .collect();
                let _ = tx.send(Ok(views));
            });
            return;
        }

        let remote = match self.remote.clone() {
            Some(r) => r,
            None => return,
        };
        let (tx, rx) = oneshot::channel();
        self.gate_poll = Some(rx);
        self.gate_last_poll = Some(std::time::Instant::now());
        tokio::spawn(async move {
            let res = remote
                .list_approvals()
                .await
                .map_err(|e| e.to_string())
                .and_then(|value| crate::ui::widgets::gate_panel::parse_pending(&value));
            let _ = tx.send(res);
        });
    }

    pub fn gate_reset_connection(&mut self) -> Result<(), String> {
        if self.gate_resolution.is_some() {
            return Err(
                "Wait for the pending approval resolution before changing connections.".into(),
            );
        }
        self.gate_poll = None;
        self.gate_items.clear();
        self.gate_review = None;
        self.gate_selected = 0;
        self.gate_detail_scroll = 0;
        self.gate_last_poll = None;
        self.gate_message.clear();
        Ok(())
    }

    pub fn gate_open_selected(&mut self) {
        if self.gate_resolution.is_some() {
            return;
        }
        match self.gate_items.get(self.gate_selected) {
            Some(item) if item.reviewable() => {
                self.gate_review = Some(item.clone());
                self.gate_detail_scroll = 0;
                self.gate_message =
                    "Complete escaped JSON; review the exact arguments before deciding.".into();
            }
            Some(_) => {
                self.gate_message = "This request is expired or too large to review here.".into()
            }
            None => self.gate_message = "No pending request selected.".into(),
        }
    }

    fn gate_update_items(&mut self, items: Vec<crate::ui::widgets::gate_panel::HeldActionView>) {
        let selected_id = self
            .gate_items
            .get(self.gate_selected)
            .map(|item| item.id.clone());
        self.gate_selected = selected_id
            .and_then(|id| items.iter().position(|item| item.id == id))
            .unwrap_or(0);
        if let Some(review) = &self.gate_review {
            if !items
                .iter()
                .any(|item| item.same_request(review) && item.reviewable())
            {
                self.gate_review = None;
                self.gate_detail_scroll = 0;
                if self.gate_resolution.is_none() {
                    self.gate_message =
                        "Reviewed request changed, expired or disappeared; open a fresh review."
                            .into();
                }
            }
        }
        self.gate_items = items;
    }

    /// Resolve only the immutable request explicitly opened for review. Keep the
    /// request visible until an actual resolution outcome is received.
    pub fn gate_resolve_selected(&mut self, approve: bool) {
        if self.gate_resolution.is_some() {
            return;
        }
        let Some(review) = &self.gate_review else {
            self.gate_message = "Press Enter to review the complete request first.".into();
            return;
        };
        if !review.reviewable() || !self.gate_items.iter().any(|item| item.same_request(review)) {
            self.gate_review = None;
            self.gate_message =
                "Reviewed request is no longer pending; refresh and review again.".into();
            return;
        }
        let id = review.id.clone();
        let queue = self.escalation_queue.clone();
        let remote = self.remote.clone();
        if queue.is_none() && remote.is_none() {
            self.gate_message = "No approval queue is connected.".into();
            return;
        }
        let (tx, rx) = oneshot::channel();
        self.gate_resolution = Some(PendingGateResolution {
            id: id.clone(),
            approve,
            rx,
        });
        self.gate_message = format!("Resolving {id}...");
        tokio::spawn(async move {
            let result = tokio::time::timeout(std::time::Duration::from_secs(30), async {
                if let Some(queue) = queue {
                    use symbi_runtime::escalation::{Approver, Decision, Surface};
                    let decision = if approve {
                        Decision::Approve { reason: None }
                    } else {
                        Decision::Deny { reason: None }
                    };
                    queue
                        .resolve_async(
                            &id,
                            decision,
                            Approver {
                                surface: Surface::Tui,
                                id: "local".into(),
                                display: "Local operator".into(),
                            },
                        )
                        .await
                        .map_err(|error| error.to_string())
                } else if let Some(remote) = remote {
                    if approve {
                        remote.approve_held(&id, None).await
                    } else {
                        remote.deny_held(&id, None).await
                    }
                    .map(|_| ())
                    .map_err(|error| error.to_string())
                } else {
                    Err("No approval queue is connected".into())
                }
            })
            .await
            .unwrap_or_else(|_| {
                Err(
                    "Resolution timed out; outcome is unknown. Refresh before any further action."
                        .into(),
                )
            });
            let _ = tx.send(result);
        });
    }

    fn gate_poll_resolution(&mut self) {
        let result =
            self.gate_resolution
                .as_mut()
                .and_then(|pending| match pending.rx.try_recv() {
                    Ok(result) => Some(result),
                    Err(oneshot::error::TryRecvError::Closed) => {
                        Some(Err("Resolution task closed; outcome is unknown.".into()))
                    }
                    Err(oneshot::error::TryRecvError::Empty) => None,
                });
        if let Some(result) = result {
            let PendingGateResolution { id, approve, .. } = self
                .gate_resolution
                .take()
                .expect("resolution receiver exists");
            let message = match result {
                Ok(()) => {
                    self.gate_items.retain(|item| item.id != id);
                    format!("{} {id}.", if approve { "Approved" } else { "Denied" })
                }
                Err(error) => format!("Resolution not confirmed for {id}: {error}"),
            };
            self.gate_review = None;
            self.gate_poll = None; // A snapshot dispatched before resolution may be stale.
            self.gate_message = message.clone();
            self.output.push(OutputEntry {
                source: EntrySource::System,
                content: crate::ui::widgets::gate_panel::safe_label(&message),
            });
            self.gate_refresh();
        }
    }

    /// Borrow the entries that have accumulated since the last flush
    /// and advance the flush cursor. The caller (the main loop) is
    /// expected to immediately render these into the terminal's
    /// scrollback via `Terminal::insert_before`.
    ///
    /// An in-progress tool-call card (`done == false`) is a hard
    /// boundary — nothing at or after it flushes until the card
    /// becomes `done`. This lets the inline viewport "hold" a
    /// still-running tool card in its live region until the
    /// observation lands, then release the card + everything after
    /// it to scrollback in order.
    pub fn drain_unflushed(&mut self) -> Vec<OutputEntry> {
        if self.output_flushed >= self.output.len() {
            return Vec::new();
        }
        let stop = self.output[self.output_flushed..]
            .iter()
            .position(|e| matches!(&e.source, EntrySource::ToolCall(c) if !c.done))
            .map(|idx| self.output_flushed + idx)
            .unwrap_or(self.output.len());
        if stop == self.output_flushed {
            return Vec::new();
        }
        let pending: Vec<OutputEntry> = self.output[self.output_flushed..stop].to_vec();
        self.output_flushed = stop;
        pending
    }

    /// Return the still-unflushed tail. The main loop renders these
    /// inside the inline viewport (above the input line) so users see
    /// in-progress tool cards live before they settle into scrollback.
    pub fn live_tail(&self) -> &[OutputEntry] {
        &self.output[self.output_flushed..]
    }

    /// Reset the flush cursor — used when `/clear` / `/new` wipes the
    /// visible transcript so subsequent entries stream fresh into
    /// scrollback.
    pub fn reset_flush_cursor(&mut self) {
        self.output_flushed = 0;
    }

    /// Access the DSL evaluation engine.
    pub fn engine(&self) -> &ReplEngine {
        &self.engine
    }

    /// Clone the shared runtime-bridge handle. Used by fleet management
    /// commands (`/agents load|reload`) to register agents against the
    /// same registry the engine and orchestrator share.
    pub fn runtime_bridge_handle(&self) -> Arc<RuntimeBridge> {
        Arc::clone(&self.runtime_bridge)
    }

    /// Insert or update a tool-call card keyed on `call_id`.
    ///
    /// On the live-streaming path we push cards while tools are still
    /// running (empty output, `done=false`); when the turn completes
    /// and the post-hoc walk yields the finalized record, this matches
    /// the existing entry and updates it in place. When no card exists
    /// yet (streaming disabled or this is the first observation), a new
    /// entry is appended.
    pub fn upsert_tool_call_card(&mut self, record: &crate::orchestrator::ToolCallRecord) {
        if let Some(existing) = self.output.iter_mut().find_map(|e| match &mut e.source {
            EntrySource::ToolCall(card) if card.call_id == record.call_id => Some(card),
            _ => None,
        }) {
            existing.output = record.output.clone();
            existing.done = true;
            existing.is_error = record.is_error;
            existing.is_edit = record.is_edit;
            // Finalize per-tool duration if we streamed an in-progress
            // card when the tool started. Post-hoc-only cards stay
            // `None`; the renderer falls back to showing the body.
            if let Some(start) = existing.started_at.take() {
                existing.duration_ms = Some(start.elapsed().as_millis() as u64);
            }
            // Keep the user's expand/collapse preference.
            return;
        }
        self.output.push(OutputEntry {
            source: EntrySource::ToolCall(ToolCallEntry {
                call_id: record.call_id.clone(),
                name: record.name.clone(),
                args_summary: record.args_summary.clone(),
                args: record.args.clone(),
                output: record.output.clone(),
                done: true,
                is_error: record.is_error,
                is_edit: record.is_edit,
                expanded: false,
                started_at: None,
                duration_ms: None,
            }),
            content: String::new(),
        });
    }

    /// Toggle the expanded state of the most recent tool-call card.
    /// Returns true when a card was found and toggled.
    pub fn toggle_last_tool_card(&mut self) -> bool {
        for entry in self.output.iter_mut().rev() {
            if let EntrySource::ToolCall(card) = &mut entry.source {
                card.expanded = !card.expanded;
                return true;
            }
        }
        false
    }

    /// Drain new `JournalEntry`s from the orchestrator's buffered
    /// journal and surface them in the feed.
    ///
    /// The most interesting event for UX is `ReasoningComplete`, which
    /// carries the assistant's proposed actions *before* tools execute.
    /// Every `ProposedAction::ToolCall` from a new iteration becomes an
    /// in-progress `ToolCall` card — when the turn completes, the
    /// post-hoc walk in `upsert_tool_call_card` finalizes them with
    /// the observation output.
    pub async fn stream_journal_events(&mut self) {
        let Some(audit) = self.turn_audit.as_ref() else {
            return;
        };
        let journal = audit.display.clone();
        let entries = journal.entries().await;
        if entries.is_empty() {
            return;
        }

        for entry in &entries {
            if entry.sequence <= self.journal_seen {
                continue;
            }
            self.journal_seen = entry.sequence;

            use symbi_runtime::reasoning::loop_types::LoopEvent;
            match &entry.event {
                LoopEvent::ReasoningComplete { actions, .. }
                    if self.is_busy()
                        && self
                            .active_turn_started
                            .is_some_and(|started| entry.timestamp >= started) =>
                {
                    for action in actions {
                        if let Some(card) = action_to_inprogress_card(action) {
                            self.push_inprogress_card(card);
                        }
                    }
                }
                LoopEvent::RecoveryTriggered {
                    tool_name, error, ..
                } => {
                    // Surface tool-level recovery attempts as notices
                    // so users see the orchestrator is re-trying.
                    self.output.push(OutputEntry {
                        source: EntrySource::Notice {
                            kind: NoticeKind::Warning,
                            source_label: format!("tool:{}", tool_name),
                        },
                        content: format!("retrying after error: {}", error),
                    });
                }
                _ => {}
            }
        }
    }

    /// Push an out-of-band notice into the feed.
    ///
    /// Use this for events the orchestrator didn't generate —
    /// background agent lifecycle, cron triggers, inbound channel
    /// messages, etc. — that the user should see interleaved with the
    /// conversation but not attributed to the model.
    pub fn push_notice(
        &mut self,
        kind: NoticeKind,
        source_label: impl Into<String>,
        content: impl Into<String>,
    ) {
        self.output.push(OutputEntry {
            source: EntrySource::Notice {
                kind,
                source_label: source_label.into(),
            },
            content: content.into(),
        });
        self.scroll_to_bottom();
    }

    /// Add an in-progress `ToolCall` card iff a card for the same
    /// `call_id` isn't already in the feed.
    fn push_inprogress_card(&mut self, card: ToolCallEntry) {
        if self.output.iter().any(|e| {
            matches!(
                &e.source,
                EntrySource::ToolCall(c) if c.call_id == card.call_id
            )
        }) {
            return;
        }
        self.output.push(OutputEntry {
            source: EntrySource::ToolCall(card),
            content: String::new(),
        });
        self.scroll_to_bottom();
    }

    /// Build a `ShellSession` snapshot of current state, ready to hand
    /// to `session::save_session`. Includes the orchestrator's full
    /// conversation so `/resume` restores model memory, not just the
    /// visible transcript.
    pub fn build_session_snapshot(&self, name: &str) -> session::ShellSession {
        let conversation = self.orchestrator.as_ref().and_then(|arc| {
            arc.try_lock()
                .ok()
                .and_then(|o| serde_json::to_value(o.conversation()).ok())
        });
        session::ShellSession {
            version: session::SESSION_SCHEMA_VERSION,
            name: name.to_string(),
            session_id: self.session_id.clone(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            mode: format!("{:?}", self.mode),
            model_name: Some(self.model_name.clone()),
            output: self
                .output
                .iter()
                .map(session::SerializedEntry::from)
                .collect(),
            input_history: self.history.clone(),
            tokens_used: self.tokens_used,
            conversation,
        }
    }

    /// Restore app state from a saved `ShellSession`. Takes ownership of
    /// the session so it can hand the `conversation` JSON off to the
    /// orchestrator without an extra clone.
    pub fn restore_from_session(
        &mut self,
        shell_session: session::ShellSession,
    ) -> anyhow::Result<()> {
        // Visible transcript + input history + token counter.
        self.output = shell_session
            .output
            .iter()
            .map(|e| e.to_output_entry())
            .collect();
        self.history = shell_session.input_history;
        self.tokens_used = shell_session.tokens_used;
        if !shell_session.session_id.is_empty() {
            self.session_id = shell_session.session_id;
        }
        // All restored entries are considered "already printed" —
        // they flush to scrollback on the next frame so the user sees
        // their previous transcript above the viewport immediately.
        self.output_flushed = 0;
        self.scroll_to_bottom();

        // Orchestrator memory, when the file carries it and we actually
        // have an orchestrator to accept it.
        if let (Some(orch), Some(conv_json)) =
            (self.orchestrator.as_ref(), shell_session.conversation)
        {
            let conversation: symbi_runtime::reasoning::conversation::Conversation =
                serde_json::from_value(conv_json).map_err(|e| {
                    anyhow::anyhow!("saved conversation failed to deserialise: {}", e)
                })?;
            // Best-effort: if the mutex is contended we can't restore
            // synchronously; log and move on with the visible
            // transcript alone.
            if let Ok(mut guard) = orch.try_lock() {
                guard.set_conversation(conversation);
            } else {
                tracing::warn!("orchestrator busy — skipped restoring conversation memory");
            }
        }
        Ok(())
    }

    /// Whether the app is waiting for an async operation.
    pub fn is_busy(&self) -> bool {
        self.pending_result.is_some() || self.pending_agent.is_some()
    }

    fn finish_unresolved_cards(&mut self, message: &str) {
        for entry in &mut self.output {
            if let EntrySource::ToolCall(card) = &mut entry.source {
                if !card.done {
                    card.done = true;
                    card.is_error = true;
                    card.output = message.into();
                    if let Some(start) = card.started_at.take() {
                        card.duration_ms = Some(start.elapsed().as_millis() as u64);
                    }
                }
            }
        }
    }

    /// Closing the response channel cancels the caller; the turn owner retains
    /// cleanup and terminal audit responsibilities.
    pub fn cancel_pending(&mut self) {
        let cancelled = self.pending_result.take().is_some() | self.pending_agent.take().is_some();
        if cancelled {
            self.active_turn_started = None;
            self.busy_label.clear();
            self.gate_visible = false;
            self.gate_review = None;
            self.finish_unresolved_cards(
                "Cancellation requested; inspect /audit for the final outcome.",
            );
            self.output.push(OutputEntry {
                source: EntrySource::System,
                content: "Cancellation requested; cleanup and terminal audit are pending.".into(),
            });
        }
    }

    pub async fn shutdown_pending(&mut self) -> Result<(), String> {
        self.cancel_pending();
        if let Some(audit) = &self.turn_audit {
            audit.close().await?;
        }
        Ok(())
    }

    /// Called on each tick (~100ms) to advance animations, check pending
    /// results, and stream live journal events (in-progress tool cards).
    pub async fn on_tick(&mut self) {
        self.throbber_state.calc_next();
        self.stream_journal_events().await;

        // Check if a pending result has arrived
        if let Some(ref mut rx) = self.pending_result {
            match rx.try_recv() {
                Ok(Ok(response)) => {
                    self.tokens_used += response.tokens_used;
                    let meta = format_response_meta(&response);

                    // Replace any live-streamed in-progress cards for
                    // this turn with their finalized versions (the
                    // post-hoc walk knows the tool output, the stream
                    // only knew that the tool had started). When no
                    // in-progress card exists for a call_id, we push
                    // the finalized card fresh.
                    for record in &response.tool_calls {
                        self.upsert_tool_call_card(record);
                    }

                    self.output.push(OutputEntry {
                        source: EntrySource::Agent("orchestrator".to_string()),
                        content: response.content,
                    });
                    self.output.push(OutputEntry {
                        source: EntrySource::Meta,
                        content: meta,
                    });
                    self.pending_result = None;
                    self.busy_label.clear();
                    self.scroll_to_bottom();
                }
                Ok(Err(e)) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: format!("Orchestrator error: {}", e),
                    });
                    self.pending_result = None;
                    self.busy_label.clear();
                }
                Err(oneshot::error::TryRecvError::Empty) => {
                    // Still waiting
                }
                Err(oneshot::error::TryRecvError::Closed) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: "Request was dropped".to_string(),
                    });
                    self.pending_result = None;
                    self.busy_label.clear();
                }
            }
        }

        // Check if a pending direct-agent result has arrived. Mirrors the
        // orchestrator poll above: oneshot try_recv, render on the
        // EntrySource::Agent feed, clear busy_label to stop the spinner.
        if let Some((name, rx)) = self.pending_agent.as_mut() {
            let name = name.clone();
            match rx.try_recv() {
                Ok(Ok(response)) => {
                    self.tokens_used += response.tokens_used;
                    let meta = format_response_meta(&response);
                    for record in &response.tool_calls {
                        self.upsert_tool_call_card(record);
                    }
                    self.output.push(OutputEntry {
                        source: EntrySource::Agent(name),
                        content: response.content,
                    });
                    self.output.push(OutputEntry {
                        source: EntrySource::Meta,
                        content: meta,
                    });
                    self.pending_agent = None;
                    self.busy_label.clear();
                    self.scroll_to_bottom();
                }
                Ok(Err(e)) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: format!("Agent '{}' error: {}", name, e),
                    });
                    self.pending_agent = None;
                    self.busy_label.clear();
                }
                Err(oneshot::error::TryRecvError::Empty) => {
                    // Still waiting
                }
                Err(oneshot::error::TryRecvError::Closed) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: "Request was dropped".to_string(),
                    });
                    self.pending_agent = None;
                    self.busy_label.clear();
                }
            }
        }

        if !self.is_busy() {
            self.active_turn_started = None;
            self.finish_unresolved_cards(
                "Turn ended without a final observation; inspect /audit for recorded effects.",
            );
        }

        self.gate_poll_resolution();

        // Consume a completed Gate poll, then re-arm the poll while the
        // panel stays open so the queue + countdown refresh ~each second.
        if let Some(rx) = self.gate_poll.as_mut() {
            match rx.try_recv() {
                Ok(Ok(items)) => {
                    self.gate_update_items(items);
                    self.gate_poll = None;
                }
                Ok(Err(error)) => {
                    self.gate_poll = None;
                    self.gate_review = None;
                    self.gate_items.clear();
                    self.gate_message = format!("Approval refresh failed: {error}");
                }
                Err(oneshot::error::TryRecvError::Closed) => {
                    self.gate_poll = None;
                    self.gate_review = None;
                    self.gate_items.clear();
                    self.gate_message = "Approval refresh closed; review is unavailable.".into();
                }
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if self.gate_visible
            && self.gate_poll.is_none()
            && self
                .gate_last_poll
                .map(|t| t.elapsed() >= std::time::Duration::from_secs(1))
                .unwrap_or(true)
        {
            self.gate_refresh();
        }
    }

    /// Scroll up in the content area.
    pub fn scroll_up(&mut self, lines: u16) {
        self.scroll_offset = self.scroll_offset.saturating_add(lines);
    }

    /// Scroll down in the content area (towards latest).
    pub fn scroll_down(&mut self, lines: u16) {
        self.scroll_offset = self.scroll_offset.saturating_sub(lines);
    }

    /// Reset scroll to bottom (latest output).
    pub fn scroll_to_bottom(&mut self) {
        self.scroll_offset = 0;
    }

    /// Toggle memory display in sidebar and reload content.
    pub fn toggle_sidebar_memory(&mut self) {
        self.sidebar_show_memory = !self.sidebar_show_memory;
        if self.sidebar_show_memory {
            self.reload_memory();
            if !self.sidebar_visible {
                self.sidebar_visible = true;
            }
        }
    }

    /// Reload memory.md content from disk.
    pub fn reload_memory(&mut self) {
        // Look for memory in common locations
        let paths = [
            "data/agents/orchestrator/memory.md",
            ".symbiont/memory.md",
            ".symbi/memory.md",
        ];
        for path in &paths {
            if let Ok(content) = std::fs::read_to_string(path) {
                self.memory_content = Some(content);
                return;
            }
        }
        self.memory_content = None;
    }

    /// Toggle between Orchestrator and DSL modes.
    pub fn toggle_dsl_mode(&mut self) {
        self.mode = match self.mode {
            InputMode::Orchestrator => InputMode::Dsl,
            InputMode::Dsl => InputMode::Orchestrator,
        };
        let msg = match self.mode {
            InputMode::Dsl => "Entered DSL mode. Type /dsl or /exit to return.",
            InputMode::Orchestrator => "Returned to orchestrator mode.",
        };
        self.output.push(OutputEntry {
            source: EntrySource::System,
            content: msg.to_string(),
        });
    }

    /// Push user input into history and return it.
    pub fn submit_input(&mut self) -> String {
        let text = std::mem::take(&mut self.input);
        self.cursor = 0;
        self.history_index = None;
        if !text.is_empty() {
            self.history.push(text.clone());
        }
        text
    }

    /// Get the prompt string for the current mode.
    pub fn prompt(&self) -> &str {
        match self.mode {
            InputMode::Orchestrator => "> ",
            InputMode::Dsl => "dsl> ",
        }
    }

    /// Handle submitted input: dispatch to /command or record as DSL/orchestrator input.
    pub async fn handle_input(&mut self, text: &str) {
        // Auto-scroll to bottom on new input
        self.scroll_to_bottom();

        // Record user input in output
        self.output.push(OutputEntry {
            source: EntrySource::User,
            content: text.to_string(),
        });

        // Special case: /exit in DSL mode returns to orchestrator
        if self.mode == InputMode::Dsl && text == "/exit" {
            self.toggle_dsl_mode();
            return;
        }

        // /command dispatch
        if text.starts_with('/') {
            let (cmd, args) = match text.find(' ') {
                Some(pos) => (&text[..pos], text[pos + 1..].trim()),
                None => (text, ""),
            };
            match commands::dispatch(self, cmd, args) {
                Some(CommandResult::Output(msg)) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::System,
                        content: msg,
                    });
                }
                Some(CommandResult::Error(msg)) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: msg,
                    });
                }
                Some(CommandResult::Handled) => {}
                None => {
                    self.output.push(OutputEntry {
                        source: EntrySource::System,
                        content: format!(
                            "Unknown command: {}. Type /help for available commands.",
                            cmd
                        ),
                    });
                }
            }
            return;
        }

        // DSL mode: evaluate expression
        if self.mode == InputMode::Dsl {
            let rt = match tokio::runtime::Handle::try_current() {
                Ok(handle) => handle,
                Err(_) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: "No async runtime available".to_string(),
                    });
                    return;
                }
            };
            let result = tokio::task::block_in_place(|| rt.block_on(self.engine.evaluate(text)));
            match result {
                Ok(output) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::System,
                        content: output,
                    });
                }
                Err(e) => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: e.to_string(),
                    });
                }
            }
            return;
        }

        // Direct @mention: route to a fleet agent over its own thread.
        if text.starts_with('@') {
            match parse_mention(text) {
                Some((name, msg)) => {
                    self.send_to_agent(&name, &msg);
                }
                None => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: "Usage: @<agent> <message>".to_string(),
                    });
                }
            }
            return;
        }

        // Focus mode: plain text goes to the focused agent (set via `/agent use`).
        if let Some(name) = self.focus_agent.clone() {
            self.send_to_agent(&name, text);
            return;
        }

        // Orchestrator mode: send to LLM (async, non-blocking)
        self.send_to_orchestrator(text, "Thinking...");
    }

    /// Send a message to the orchestrator asynchronously.
    /// The response will arrive via `on_tick()` polling the pending_result channel.
    /// Returns false if no orchestrator is configured.
    pub fn send_to_orchestrator(&mut self, message: &str, busy_label: &str) -> bool {
        let orchestrator = match self.orchestrator.as_ref() {
            Some(o) => Arc::clone(o),
            None => {
                self.output.push(OutputEntry {
                    source: EntrySource::Error,
                    content: "No inference provider configured. Set ANTHROPIC_API_KEY, OPENAI_API_KEY, or OPENROUTER_API_KEY.\nUse /dsl for raw DSL mode.".to_string(),
                });
                return false;
            }
        };

        let (tx, rx) = oneshot::channel();
        let message = message.to_string();
        self.busy_label = busy_label.to_string();
        self.pending_result = Some(rx);

        self.active_turn_started = Some(chrono::Utc::now());
        tokio::spawn(async move {
            let mut tx = tx;
            let result = tokio::select! {
                biased;
                _ = tx.closed() => return,
                result = async {
                    let mut orch = orchestrator.lock().await;
                    orch.send(&message).await.map_err(|e| e.to_string())
                } => result,
            };
            let _ = tx.send(result);
        });
        true
    }

    /// Send a message directly to a fleet agent over a governed, per-agent
    /// orchestrator. The reply arrives via `on_tick()` polling
    /// `pending_agent`. Returns false if no provider is configured or the
    /// agent is unknown.
    pub fn send_to_agent(&mut self, name: &str, message: &str) -> bool {
        if self.orchestrator.is_none() || self.fleet_factory.is_none() {
            self.output.push(OutputEntry {
                source: EntrySource::Error,
                content: "No inference provider configured. Set ANTHROPIC_API_KEY, OPENAI_API_KEY, or OPENROUTER_API_KEY.".to_string(),
            });
            return false;
        }
        let name = name.to_string();

        if !self.agent_runners.contains_key(&name) {
            // Look up the agent's manifest tools from the card mirror.
            let tools = self.agent_cards.try_read().ok().and_then(|cards| {
                cards
                    .iter()
                    .find(|c| c.name == name)
                    .map(|c| c.tools.clone())
            });
            let tools = match tools {
                Some(t) => t,
                None => {
                    let fleet = self
                        .agent_cards
                        .try_read()
                        .map(|c| {
                            c.iter()
                                .map(|a| a.name.clone())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: format!("No agent '{name}'. Loaded: {fleet}"),
                    });
                    return false;
                }
            };
            let factory = self.fleet_factory.as_ref().unwrap();
            let built = tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(factory.build(&name, &tools))
            });
            match built {
                Some(orch) => {
                    self.agent_runners
                        .insert(name.clone(), Arc::new(tokio::sync::Mutex::new(orch)));
                }
                None => {
                    self.output.push(OutputEntry {
                        source: EntrySource::Error,
                        content: format!("No agent '{name}'."),
                    });
                    return false;
                }
            }
            // One-time missing-policy hint (Task 5).
            self.maybe_warn_missing_policy(&tools);
        }

        let runner = Arc::clone(self.agent_runners.get(&name).unwrap());
        let message = message.to_string();
        let (tx, rx) = oneshot::channel();
        self.busy_label = format!("Asking {name}...");
        self.pending_agent = Some((name.clone(), rx));
        self.active_turn_started = Some(chrono::Utc::now());
        tokio::spawn(async move {
            let mut tx = tx;
            let result = tokio::select! {
                biased;
                _ = tx.closed() => return,
                result = async {
                    let mut guard = runner.lock().await;
                    guard.send(&message).await.map_err(|e| e.to_string())
                } => result,
            };
            let _ = tx.send(result);
        });
        true
    }

    /// Emit a one-time hint when tools are unavailable purely because no
    /// `policies/shell/orchestrator.cedar` exists (the gate fails closed). Only
    /// fires for tool-bearing interactions, once per session.
    fn maybe_warn_missing_policy(&mut self, tools: &[String]) {
        if self.policy_present || self.policy_hint_shown || tools.is_empty() {
            return;
        }
        self.policy_hint_shown = true;
        self.output.push(OutputEntry {
            source: EntrySource::Meta,
            content: "Note: no policies/shell/orchestrator.cedar found, so the policy gate fails closed and tool calls are denied. Create that file to grant tools (e.g. read_file, search). See https://docs.symbiont.dev/symbi-shell/#agent-orchestration".to_string(),
        });
    }

    /// Navigate input history upward.
    pub fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let idx = match self.history_index {
            None => self.history.len() - 1,
            Some(0) => return,
            Some(i) => i - 1,
        };
        self.history_index = Some(idx);
        self.input = self.history[idx].clone();
        self.cursor = self.input.len();
    }

    /// Navigate input history downward.
    pub fn history_down(&mut self) {
        match self.history_index {
            None => (),
            Some(i) if i >= self.history.len() - 1 => {
                self.history_index = None;
                self.input.clear();
                self.cursor = 0;
            }
            Some(i) => {
                self.history_index = Some(i + 1);
                self.input = self.history[i + 1].clone();
                self.cursor = self.input.len();
            }
        }
    }

    /// Trigger completion based on current input.
    pub fn trigger_completion(&mut self) {
        // Refresh entities (DSL builtins + loaded fleet) so `@`-completion sees
        // agents loaded/reloaded this session. ponytail: per-trigger refresh of
        // an in-memory list — cache on fleet-change if it ever shows up in a profile.
        self.refresh_entities();
        let dsl_mode = self.mode == InputMode::Dsl;
        let (start, candidates) =
            completion::complete(&self.input, self.cursor, &self.entities, dsl_mode);
        self.completion_start = start;
        self.completion_candidates = candidates;
        self.completion_index = 0;
        self.completion_visible = !self.completion_candidates.is_empty();
    }

    /// Accept the currently selected completion.
    pub fn accept_completion(&mut self) {
        if let Some(candidate) = self.completion_candidates.get(self.completion_index) {
            let replacement = candidate.replacement.clone();
            self.input
                .replace_range(self.completion_start..self.cursor, &replacement);
            self.cursor = self.completion_start + replacement.len();
        }
        self.dismiss_completion();
    }

    /// Returns true when accepting the currently highlighted completion
    /// would leave the input unchanged — i.e. the user has already typed
    /// the full suggestion. The Enter handler uses this to decide whether
    /// to submit the line or "accept" a no-op completion first.
    ///
    /// Without this check, typing `/exit` + Enter required pressing Enter
    /// twice: the first press would "accept" `/exit` (no-op, but still
    /// dismisses the popup), and the second would actually submit.
    pub fn completion_accept_is_noop(&self) -> bool {
        if !self.completion_visible {
            return false;
        }
        let Some(candidate) = self.completion_candidates.get(self.completion_index) else {
            return true; // Nothing highlighted → accepting changes nothing.
        };
        // Guard against an out-of-range window (shouldn't happen, but we
        // don't want to index-panic from a stale completion_start/cursor).
        let start = self.completion_start;
        let end = self.cursor;
        if start > end || end > self.input.len() {
            return false;
        }
        self.input[start..end] == candidate.replacement
    }

    /// Move selection up in the completion popup.
    pub fn completion_up(&mut self) {
        if !self.completion_candidates.is_empty() {
            if self.completion_index > 0 {
                self.completion_index -= 1;
            } else {
                self.completion_index = self.completion_candidates.len() - 1;
            }
        }
    }

    /// Move selection down in the completion popup.
    pub fn completion_down(&mut self) {
        if !self.completion_candidates.is_empty() {
            if self.completion_index < self.completion_candidates.len() - 1 {
                self.completion_index += 1;
            } else {
                self.completion_index = 0;
            }
        }
    }

    /// Dismiss the completion popup.
    pub fn dismiss_completion(&mut self) {
        self.completion_visible = false;
        self.completion_candidates.clear();
    }

    /// Refresh entity list from engine.
    pub fn refresh_entities(&mut self) {
        let rt = match tokio::runtime::Handle::try_current() {
            Ok(h) => h,
            Err(_) => return,
        };
        let cards = self.agent_cards.clone();
        let (items, fleet) = tokio::task::block_in_place(|| {
            rt.block_on(async {
                let items = self.engine.completion_items().await;
                let fleet: Vec<(String, String)> = cards
                    .read()
                    .await
                    .iter()
                    .map(|c| (c.name.clone(), "agent".to_string()))
                    .collect();
                (items, fleet)
            })
        });
        self.entities = items
            .into_iter()
            .map(|(name, kind)| (name, kind.to_string()))
            .chain(fleet)
            .collect();
    }
}

/// Convert a proposed action from the reasoning loop into an
/// in-progress `ToolCallEntry` (no observation yet). Non-tool actions
/// return `None` — `Respond` / `Delegate` / `Terminate` are already
/// surfaced through the regular orchestrator response path.
fn action_to_inprogress_card(
    action: &symbi_runtime::reasoning::loop_types::ProposedAction,
) -> Option<ToolCallEntry> {
    use symbi_runtime::reasoning::loop_types::ProposedAction;
    let ProposedAction::ToolCall {
        name,
        arguments,
        call_id,
    } = action
    else {
        return None;
    };
    let args_string = arguments.to_string();
    let args_summary = crate::orchestrator::summarise_tool_args(name, &args_string);
    let is_edit = crate::orchestrator::looks_like_edit_tool(name, &args_string);
    Some(ToolCallEntry {
        call_id: call_id.clone(),
        name: name.clone(),
        args_summary,
        args: args_string,
        output: String::new(),
        done: false,
        is_error: false,
        is_edit,
        expanded: false,
        started_at: Some(std::time::Instant::now()),
        duration_ms: None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn test_app() -> App {
        App::new(
            Arc::new(RuntimeBridge::new_permissive_for_dev()),
            None,
            Arc::new(tokio::sync::RwLock::new(Vec::new())),
            None,
        )
    }

    pub(crate) fn busy_app() -> (App, oneshot::Sender<Result<OrchestratorResponse, String>>) {
        let mut app = test_app();
        let (tx, rx) = oneshot::channel();
        app.pending_result = Some(rx);
        (app, tx)
    }

    #[tokio::test]
    async fn refresh_errors_invalidate_review_and_report_the_failure() {
        use crate::ui::widgets::gate_panel::{tests::request, HeldActionView};
        let mut app = test_app();
        app.gate_update_items(vec![HeldActionView::from_json(&request(
            "0000000000000001",
        ))
        .unwrap()]);
        app.gate_open_selected();
        let (tx, rx) = oneshot::channel();
        app.gate_poll = Some(rx);
        tx.send(Err("HTTP 403".into())).unwrap();
        app.on_tick().await;
        assert!(app.gate_review.is_none() && app.gate_items.is_empty());
        assert!(app.gate_message.contains("HTTP 403"));
    }

    #[test]
    fn changing_connections_discards_review_and_waits_for_resolution() {
        use crate::ui::widgets::gate_panel::{tests::request, HeldActionView};
        let mut app = test_app();
        app.gate_update_items(vec![HeldActionView::from_json(&request(
            "0000000000000001",
        ))
        .unwrap()]);
        app.gate_open_selected();
        let (_tx, rx) = oneshot::channel();
        app.gate_resolution = Some(PendingGateResolution {
            id: "0000000000000001".into(),
            approve: true,
            rx,
        });
        assert!(app.gate_reset_connection().is_err());
        app.gate_resolution = None;
        app.gate_reset_connection().unwrap();
        assert!(app.gate_review.is_none() && app.gate_items.is_empty());
    }

    #[test]
    fn reviewed_request_survives_reordering_but_not_changed_arguments() {
        use crate::ui::widgets::gate_panel::{tests::request, HeldActionView};
        let a = HeldActionView::from_json(&request("0000000000000001")).unwrap();
        let mut b_json = request("0000000000000002");
        let b = HeldActionView::from_json(&b_json).unwrap();
        let mut app = test_app();
        app.gate_update_items(vec![a.clone(), b.clone()]);
        app.gate_selected = 1;
        app.gate_open_selected();
        app.gate_update_items(vec![b, a]);
        assert_eq!(app.gate_selected, 0);
        assert_eq!(app.gate_review.as_ref().unwrap().id, "0000000000000002");
        b_json["context_snapshot"]["invocation"]["arguments"]["path"] = "substituted".into();
        app.gate_update_items(vec![HeldActionView::from_json(&b_json).unwrap()]);
        assert!(app.gate_review.is_none());
        assert!(app.gate_message.contains("changed"));
        app.gate_resolve_selected(true);
        assert!(app.gate_resolution.is_none());
    }

    #[test]
    fn removal_revokes_the_open_review() {
        use crate::ui::widgets::gate_panel::{tests::request, HeldActionView};
        let mut app = test_app();
        app.gate_update_items(vec![HeldActionView::from_json(&request(
            "0000000000000001",
        ))
        .unwrap()]);
        app.gate_open_selected();
        app.gate_update_items(vec![]);
        assert!(app.gate_review.is_none());
        app.gate_resolve_selected(true);
        assert!(app.gate_resolution.is_none());
    }

    #[test]
    fn resolution_failure_is_visible_and_does_not_claim_success() {
        use crate::ui::widgets::gate_panel::{tests::request, HeldActionView};
        let mut app = test_app();
        app.gate_update_items(vec![HeldActionView::from_json(&request(
            "0000000000000001",
        ))
        .unwrap()]);
        app.gate_open_selected();
        let (tx, rx) = oneshot::channel();
        app.gate_resolution = Some(PendingGateResolution {
            id: "0000000000000001".into(),
            approve: true,
            rx,
        });
        tx.send(Err("HTTP 403: authorization denied".into()))
            .unwrap();
        app.gate_poll_resolution();
        assert_eq!(app.gate_items.len(), 1);
        assert!(app.gate_message.contains("HTTP 403"));
        assert!(app.gate_review.is_none());
        assert!(app.output.last().unwrap().content.contains("not confirmed"));
    }

    #[test]
    fn test_new_app_starts_in_orchestrator_mode() {
        let app = test_app();
        assert_eq!(app.mode, InputMode::Orchestrator);
        assert_eq!(app.prompt(), "> ");
    }

    #[test]
    fn test_toggle_dsl_mode() {
        let mut app = test_app();
        app.toggle_dsl_mode();
        assert_eq!(app.mode, InputMode::Dsl);
        assert_eq!(app.prompt(), "dsl> ");
        app.toggle_dsl_mode();
        assert_eq!(app.mode, InputMode::Orchestrator);
    }

    #[test]
    fn test_submit_input_clears_and_records_history() {
        let mut app = test_app();
        app.input = "hello world".to_string();
        app.cursor = 11;
        let text = app.submit_input();
        assert_eq!(text, "hello world");
        assert!(app.input.is_empty());
        assert_eq!(app.cursor, 0);
        assert_eq!(app.history, vec!["hello world"]);
    }

    #[test]
    fn test_submit_empty_input_not_added_to_history() {
        let mut app = test_app();
        let text = app.submit_input();
        assert_eq!(text, "");
        assert!(app.history.is_empty());
    }

    #[tokio::test]
    async fn test_handle_input_quit() {
        let mut app = test_app();
        app.handle_input("/quit").await;
        assert!(app.should_quit);
    }

    #[tokio::test]
    async fn local_gate_approves_in_process_held_action() {
        use std::time::Duration;
        use symbi_runtime::escalation::{
            Decision, EscalationQueue, EscalationRequest, HeldActionKind,
        };

        let queue = Arc::new(EscalationQueue::new());
        let mut app = test_app();
        app.escalation_queue = Some(queue.clone());

        // Enqueue a held action in the background; this blocks until the
        // local Gate panel resolves it (mirrors the EscalationGate path).
        let q2 = queue.clone();
        let held = tokio::spawn(async move {
            q2.enqueue(
                EscalationRequest {
                    agent_id: "orch".to_string(),
                    kind: HeldActionKind::ToolCall,
                    summary: "tool_call edit_file".to_string(),
                    reason: "policy requires human approval".to_string(),
                    context_snapshot: None,
                },
                Duration::from_secs(5),
            )
            .await
        });

        // Wait until it is actually pending in the queue.
        loop {
            if !queue.list_pending_async().await.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        // Local-first refresh dispatches an async poll of the in-process
        // queue; drain it via on_tick (same path the live loop uses).
        app.gate_refresh();
        for _ in 0..200 {
            app.on_tick().await;
            if !app.gate_items.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(app.gate_items.len(), 1, "one held action should be listed");

        // Approve the selected action; the blocked enqueue should resolve.
        app.gate_selected = 0;
        app.gate_open_selected();
        app.gate_resolve_selected(true);

        let decision = held.await.unwrap();
        assert!(
            matches!(decision, Decision::Approve { .. }),
            "local approval should resolve the held action with Approve"
        );
    }

    #[tokio::test]
    async fn test_handle_input_dsl_toggle() {
        let mut app = test_app();
        app.handle_input("/dsl").await;
        assert_eq!(app.mode, InputMode::Dsl);
        app.handle_input("/exit").await;
        assert_eq!(app.mode, InputMode::Orchestrator);
    }

    #[tokio::test]
    async fn test_handle_input_help() {
        let mut app = test_app();
        app.handle_input("/help").await;
        let last = app.output.last().unwrap();
        assert!(last.content.contains("/spawn"));
        assert_eq!(last.source, EntrySource::System);
    }

    #[tokio::test]
    async fn test_handle_input_unknown_command() {
        let mut app = test_app();
        app.handle_input("/nonexistent").await;
        let last = app.output.last().unwrap();
        assert!(last.content.contains("Unknown command"));
    }

    #[tokio::test]
    async fn test_handle_input_records_user_entry() {
        let mut app = test_app();
        app.handle_input("hello").await;
        // With no orchestrator, should show error about missing provider
        let user_entry = &app.output[1];
        assert_eq!(user_entry.source, EntrySource::User);
        assert_eq!(user_entry.content, "hello");
    }

    // ── @mention parsing + routing ────────────────────────────────────

    #[test]
    fn parse_mention_splits_name_and_message() {
        assert_eq!(
            parse_mention("@worker fix the build"),
            Some(("worker".to_string(), "fix the build".to_string()))
        );
    }

    #[test]
    fn parse_mention_trims_whitespace() {
        assert_eq!(
            parse_mention("@worker    hello world  "),
            Some(("worker".to_string(), "hello world".to_string()))
        );
    }

    #[test]
    fn parse_mention_rejects_empty_message() {
        assert_eq!(parse_mention("@worker"), None);
        assert_eq!(parse_mention("@worker   "), None);
    }

    #[test]
    fn parse_mention_rejects_missing_at() {
        assert_eq!(parse_mention("worker hi"), None);
    }

    #[tokio::test]
    async fn mention_with_empty_message_shows_usage() {
        let mut app = test_app();
        app.handle_input("@worker").await;
        let last = app.output.last().unwrap();
        assert_eq!(last.source, EntrySource::Error);
        assert!(last.content.contains("Usage: @<agent>"));
        // Must NOT have routed to the orchestrator/agent path.
        assert!(app.pending_agent.is_none());
    }

    #[tokio::test]
    async fn mention_routes_to_agent_path_not_orchestrator() {
        // No provider configured, so send_to_agent short-circuits with its
        // own "No inference provider" error (distinct from the
        // orchestrator's, which also mentions /dsl). Asserting on that
        // wording confirms the @mention branch was taken.
        let mut app = test_app();
        app.handle_input("@worker do a thing").await;
        let last = app.output.last().unwrap();
        assert_eq!(last.source, EntrySource::Error);
        assert!(last.content.contains("No inference provider configured"));
        assert!(
            !last.content.contains("/dsl"),
            "agent path error must not be the orchestrator's /dsl message"
        );
    }

    #[tokio::test]
    async fn focus_mode_routes_plain_text_to_agent() {
        let mut app = test_app();
        app.focus_agent = Some("worker".to_string());
        app.handle_input("hello there").await;
        let last = app.output.last().unwrap();
        // Routed through send_to_agent (no-provider error), not orchestrator.
        assert_eq!(last.source, EntrySource::Error);
        assert!(last.content.contains("No inference provider configured"));
        assert!(!last.content.contains("/dsl"));
    }

    #[test]
    fn test_history_navigation() {
        let mut app = test_app();
        app.history = vec!["first".into(), "second".into(), "third".into()];
        app.history_up();
        assert_eq!(app.input, "third");
        app.history_up();
        assert_eq!(app.input, "second");
        app.history_down();
        assert_eq!(app.input, "third");
        app.history_down();
        assert!(app.input.is_empty());
    }

    // ── Completion-Enter interaction ──────────────────────────────────
    //
    // Regression tests for the "Enter twice to exit" bug: when the
    // completion popup is visible but the highlighted candidate is
    // already fully typed, Enter should submit, not "accept".

    fn set_input(app: &mut App, s: &str) {
        app.input = s.to_string();
        app.cursor = s.len();
    }

    #[test]
    fn completion_accept_is_noop_when_popup_hidden() {
        let app = test_app();
        assert!(!app.completion_accept_is_noop());
    }

    #[test]
    fn completion_accept_is_noop_when_input_matches_candidate() {
        let mut app = test_app();
        set_input(&mut app, "/exit");
        app.completion_visible = true;
        app.completion_start = 0;
        app.completion_candidates = vec![crate::completion::Candidate {
            display: "/exit".into(),
            replacement: "/exit".into(),
            score: 0,
            summary: None,
            category: None,
        }];
        app.completion_index = 0;
        assert!(
            app.completion_accept_is_noop(),
            "accepting /exit when /exit is already typed must be a no-op"
        );
    }

    #[test]
    fn completion_accept_is_not_noop_when_input_is_prefix() {
        let mut app = test_app();
        set_input(&mut app, "/ex");
        app.completion_visible = true;
        app.completion_start = 0;
        app.completion_candidates = vec![crate::completion::Candidate {
            display: "/exit".into(),
            replacement: "/exit".into(),
            score: 0,
            summary: None,
            category: None,
        }];
        app.completion_index = 0;
        assert!(
            !app.completion_accept_is_noop(),
            "Enter should accept /exit when only /ex has been typed"
        );
    }

    #[test]
    fn format_response_meta_renders_expected_shape() {
        let r = OrchestratorResponse {
            audit: None,
            content: String::new(),
            tokens_used: 1273,
            iterations: 2,
            duration_ms: 4200,
            tool_calls: vec![],
        };
        assert_eq!(format_response_meta(&r), "⎿ 1,273 tokens · 2 iter · 4.2s");
    }

    #[test]
    fn format_response_meta_uses_millis_under_one_second() {
        let r = OrchestratorResponse {
            audit: None,
            content: String::new(),
            tokens_used: 42,
            iterations: 1,
            duration_ms: 850,
            tool_calls: vec![],
        };
        assert_eq!(format_response_meta(&r), "⎿ 42 tokens · 1 iter · 850ms");
    }

    #[test]
    fn format_thousands_separator() {
        assert_eq!(format_thousands(0), "0");
        assert_eq!(format_thousands(999), "999");
        assert_eq!(format_thousands(1_000), "1,000");
        assert_eq!(format_thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn push_notice_adds_entry_with_kind_and_label() {
        let mut app = test_app();
        app.push_notice(NoticeKind::Success, "cron:daily", "fired");
        let last = app.output.last().unwrap();
        match &last.source {
            EntrySource::Notice { kind, source_label } => {
                assert_eq!(*kind, NoticeKind::Success);
                assert_eq!(source_label, "cron:daily");
            }
            other => panic!("expected Notice, got {:?}", other),
        }
        assert_eq!(last.content, "fired");
    }

    #[test]
    fn upsert_tool_call_card_inserts_then_updates() {
        use crate::orchestrator::ToolCallRecord;
        let mut app = test_app();

        let rec = ToolCallRecord {
            call_id: "c1".into(),
            name: "validate_dsl".into(),
            args: "{}".into(),
            args_summary: "agent=writer".into(),
            output: "".into(),
            is_error: false,
            is_edit: false,
        };
        app.upsert_tool_call_card(&rec);
        assert!(matches!(
            app.output.last().map(|e| &e.source),
            Some(EntrySource::ToolCall(c)) if c.call_id == "c1" && c.output.is_empty()
        ));

        // Finalize with output — must update the existing entry, not
        // create a second one.
        let final_rec = ToolCallRecord {
            output: "OK: valid".into(),
            ..rec
        };
        app.upsert_tool_call_card(&final_rec);
        let tool_entries = app
            .output
            .iter()
            .filter(|e| matches!(&e.source, EntrySource::ToolCall(_)))
            .count();
        assert_eq!(tool_entries, 1);
        match &app.output.last().unwrap().source {
            EntrySource::ToolCall(c) => {
                assert_eq!(c.call_id, "c1");
                assert_eq!(c.output, "OK: valid");
                assert!(c.done);
            }
            _ => panic!("expected ToolCall"),
        }
    }

    #[test]
    fn toggle_last_tool_card_flips_expanded_state() {
        use crate::orchestrator::ToolCallRecord;
        let mut app = test_app();
        app.upsert_tool_call_card(&ToolCallRecord {
            call_id: "c1".into(),
            name: "bash".into(),
            args: "{\"command\":\"ls\"}".into(),
            args_summary: "ls".into(),
            output: (0..20).map(|i| format!("line{}\n", i)).collect(),
            is_error: false,
            is_edit: false,
        });
        let initial_expanded = matches!(
            &app.output.last().unwrap().source,
            EntrySource::ToolCall(c) if c.expanded
        );
        assert!(!initial_expanded);
        assert!(app.toggle_last_tool_card());
        assert!(matches!(
            &app.output.last().unwrap().source,
            EntrySource::ToolCall(c) if c.expanded
        ));
        assert!(app.toggle_last_tool_card());
        assert!(matches!(
            &app.output.last().unwrap().source,
            EntrySource::ToolCall(c) if !c.expanded
        ));
    }

    #[test]
    fn toggle_last_tool_card_returns_false_without_tool_cards() {
        let mut app = test_app();
        app.output.push(OutputEntry {
            source: EntrySource::System,
            content: "no tool cards here".into(),
        });
        assert!(!app.toggle_last_tool_card());
    }

    #[test]
    fn completion_accept_is_noop_handles_out_of_range_window() {
        // Stale completion state shouldn't panic or claim no-op when
        // the window is no longer valid against the current input.
        let mut app = test_app();
        set_input(&mut app, "hi");
        app.completion_visible = true;
        app.completion_start = 10;
        app.completion_candidates = vec![crate::completion::Candidate {
            display: "hello".into(),
            replacement: "hello".into(),
            score: 0,
            summary: None,
            category: None,
        }];
        app.completion_index = 0;
        assert!(!app.completion_accept_is_noop());
    }

    #[test]
    fn missing_policy_hint_fires_once_for_tool_bearing_agent() {
        let mut app = test_app();
        app.policy_present = false;
        let tools = vec!["read_file".to_string()];
        app.maybe_warn_missing_policy(&tools);
        let first = app
            .output
            .iter()
            .filter(|e| matches!(e.source, EntrySource::Meta))
            .count();
        app.maybe_warn_missing_policy(&tools);
        let second = app
            .output
            .iter()
            .filter(|e| matches!(e.source, EntrySource::Meta))
            .count();
        assert_eq!(first, second, "hint must fire at most once");
        assert!(first >= 1, "hint should fire once");
    }

    #[test]
    fn missing_policy_hint_silent_when_policy_present_or_no_tools() {
        let mut app = test_app();
        app.policy_present = true;
        app.maybe_warn_missing_policy(&["read_file".to_string()]);
        app.policy_present = false;
        app.maybe_warn_missing_policy(&[]); // tool-less
        assert!(app.output.iter().all(|e| {
            !matches!(e.source, EntrySource::Meta) || !e.content.contains("fails closed")
        }));
    }
}
