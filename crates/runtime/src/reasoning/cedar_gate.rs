//! Cedar policy gate for reasoning loops
//!
//! Wraps the `cedar-policy` crate to provide formally verified,
//! sub-millisecond authorization for agent actions.
//!
//! Feature-gated behind `cedar`. When enabled, `CedarPolicyGate`
//! implements `ReasoningPolicyGate` and maps agent actions to Cedar
//! authorization requests.

use cedar_policy::{
    Authorizer, Context, Decision, Entities, EntityId, EntityTypeName, EntityUid, PolicySet,
    Request,
};

use crate::reasoning::loop_types::{LoopDecision, LoopState, ProposedAction};
use crate::reasoning::policy_bridge::ReasoningPolicyGate;
use crate::types::AgentId;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Policies that name `action`'s id under another entity type, such as
/// `Symbi::Action::"tool_call::x"` when the request asks with
/// `Action::"tool_call::x"`. Cedar never matches them, and says nothing.
///
/// A `forbid` among them was written to stop this action, so it is returned
/// as a reason to deny. A `permit` among them is logged: it only fails to
/// allow.
pub fn forbid_in_other_namespace(policies: &PolicySet, action: &EntityUid) -> Option<String> {
    use cedar_policy::{ActionConstraint, Effect};
    let mut refusal = None;
    for policy in policies.policies() {
        let named = match policy.action_constraint() {
            ActionConstraint::Any => Vec::new(),
            ActionConstraint::Eq(uid) => vec![uid],
            ActionConstraint::In(uids) => uids,
        };
        for uid in named {
            if uid.id() != action.id() || uid.type_name() == action.type_name() {
                continue;
            }
            let message = format!(
                "Cedar policy '{}' names {uid}, but this request asks with {action}; the policy cannot match",
                policy.id()
            );
            if policy.effect() == Effect::Forbid {
                refusal.get_or_insert(message);
            } else {
                tracing::warn!("{message}");
            }
        }
    }
    refusal
}

/// Build a Cedar `Context` from the loop's trusted context map. Empty map
/// preserves the previous `Context::empty()` behavior. Trusted context is
/// runtime-populated only (see `LoopState::trusted_context`).
/// Attributes of the prepared resource entity. A ToolClad contract also
/// exposes its effective `risk_tier` and the manifest `base_tool` (shared by
/// every session and browser sub-command), so generated policies can match
/// sub-commands and require approval by tier.
fn resource_attrs(
    contract: &crate::reasoning::prepared::ToolContract,
    prepared: &crate::reasoning::prepared::PreparedAction,
) -> serde_json::Value {
    let mut attrs = serde_json::json!({
        "tool_name": contract.name,
        "version": contract.version,
        "contract_hash": contract.digest,
        "call_fingerprint": prepared.fingerprint(),
    });
    let context = prepared.policy_context();
    for key in ["risk_tier", "base_tool"] {
        if let Some(value) = context["resolved"].get(key).filter(|v| v.is_string()) {
            attrs[key] = value.clone();
        }
    }
    attrs
}

fn build_context(
    trusted: &std::collections::HashMap<String, serde_json::Value>,
) -> Result<Context, String> {
    let map: serde_json::Map<String, serde_json::Value> = trusted.clone().into_iter().collect();
    Context::from_json_value(cedar_context_value(serde_json::Value::Object(map))?, None)
        .map_err(|e| format!("invalid trusted Cedar context: {e}"))
}

// Cedar has no null value. Absent optional record fields stay absent in its
// policy view; the fingerprint and journal retain the exact original JSON.
// Never drop array elements or coerce an unsupported value into another type.
fn cedar_context_value(value: serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::Value;
    match value {
        Value::Object(fields) => fields
            .into_iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(key, value)| cedar_context_value(value).map(|value| (key, value)))
            .collect::<Result<serde_json::Map<_, _>, _>>()
            .map(Value::Object),
        Value::Array(values) => values
            .into_iter()
            .map(cedar_context_value)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Null => Err("Cedar context cannot represent a null array element".into()),
        value => Ok(value),
    }
}

/// A Cedar policy in source form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CedarPolicy {
    /// Unique name for this policy.
    pub name: String,
    /// Cedar policy source text (must be valid Cedar syntax).
    ///
    /// Entity types used in policies:
    /// - Principal: `Agent::"<agent_id>"`
    /// - Action: `Action::"respond"`, `Action::"tool_call::<name>"`, etc.
    /// - Resource: `Resource::"default"`
    pub source: String,
    /// Whether this policy is currently active.
    pub active: bool,
}

/// Cedar-based policy gate for reasoning loops.
///
/// Evaluates agent actions against Cedar policies using the `cedar-policy`
/// crate's `Authorizer::is_authorized()`. When no policies are loaded,
/// defaults to deny-all for safety.
pub struct CedarPolicyGate {
    policies: Arc<RwLock<Vec<CedarPolicy>>>,
    default_decision: LoopDecision,
}

impl Default for CedarPolicyGate {
    fn default() -> Self {
        Self::deny_by_default()
    }
}

impl CedarPolicyGate {
    /// Create a gate that denies all actions by default.
    pub fn deny_by_default() -> Self {
        Self {
            policies: Arc::new(RwLock::new(Vec::new())),
            default_decision: LoopDecision::Deny {
                reason: "No Cedar policies loaded".into(),
            },
        }
    }

    /// Create a gate that allows all actions by default (for development).
    pub fn allow_by_default() -> Self {
        Self {
            policies: Arc::new(RwLock::new(Vec::new())),
            default_decision: LoopDecision::Allow,
        }
    }

    /// Add a Cedar policy.
    pub async fn add_policy(&self, policy: CedarPolicy) {
        self.policies.write().await.push(policy);
    }

    /// Remove a policy by name.
    pub async fn remove_policy(&self, name: &str) -> bool {
        let mut policies = self.policies.write().await;
        let before = policies.len();
        policies.retain(|p| p.name != name);
        policies.len() < before
    }

    /// List all loaded policies.
    pub async fn list_policies(&self) -> Vec<CedarPolicy> {
        self.policies.read().await.clone()
    }

    /// Reload policies from a JSON file (hot-reload for production).
    ///
    /// The file must contain a JSON array of `CedarPolicy` objects.
    /// All existing policies are replaced atomically.
    pub async fn reload_policies_from_file(
        &self,
        path: &std::path::Path,
    ) -> Result<usize, CedarGateError> {
        let contents = tokio::fs::read_to_string(path).await.map_err(|e| {
            CedarGateError::ParseError(format!("Failed to read {}: {}", path.display(), e))
        })?;
        let new_policies: Vec<CedarPolicy> = serde_json::from_str(&contents).map_err(|e| {
            CedarGateError::ParseError(format!("Invalid JSON in {}: {}", path.display(), e))
        })?;

        // Validate all policies parse as valid Cedar before swapping
        for policy in &new_policies {
            if policy.active {
                if let Err(e) = policy.source.parse::<PolicySet>() {
                    return Err(CedarGateError::ParseError(format!(
                        "Policy '{}' has invalid Cedar syntax: {}",
                        policy.name, e
                    )));
                }
            }
        }

        let count = new_policies.len();
        let mut policies = self.policies.write().await;
        *policies = new_policies;
        tracing::info!(
            count,
            path = %path.display(),
            "Cedar policies reloaded"
        );
        Ok(count)
    }

    /// Replace all policies atomically (for programmatic hot-reload).
    pub async fn replace_policies(&self, new_policies: Vec<CedarPolicy>) {
        let mut policies = self.policies.write().await;
        *policies = new_policies;
    }

    /// Get active policy count.
    pub async fn active_policy_count(&self) -> usize {
        self.policies
            .read()
            .await
            .iter()
            .filter(|p| p.active)
            .count()
    }

    /// Evaluate an action against loaded Cedar policies using the real Authorizer.
    ///
    /// Maps agent_id → Cedar principal (`Agent::"<id>"`),
    /// the action → Cedar action (`Action::"<name>"`),
    /// and uses a default resource (`Resource::"default"`).
    //
    // Some of the `let Ok(...) = EntityId::from_str(...) else { ... }` binds
    // below are currently irrefutable because cedar-policy's `EntityId`
    // constructor is `Infallible` for our input shape. We keep the defensive
    // `else` branches so this code remains robust if cedar tightens the
    // constructor's error type in a future release — that's a known cedar
    // semver pattern.
    #[allow(irrefutable_let_patterns)]
    fn evaluate_against_policies(
        &self,
        policies: &[CedarPolicy],
        agent_id: &AgentId,
        action: &ProposedAction,
        state: &LoopState,
        prepared: Option<&super::prepared::PreparedAction>,
    ) -> LoopDecision {
        let active_policies: Vec<_> = policies.iter().filter(|p| p.active).collect();

        if active_policies.is_empty() {
            return self.default_decision.clone();
        }

        let contract = prepared.and_then(|p| p.contract());
        // Manifest-backed calls use the same action/resource namespace as the generated policies.
        let action_name = contract
            .map(|c| c.action_id.clone())
            .unwrap_or_else(|| match action {
                ProposedAction::ToolCall { name, .. } => format!("tool_call::{}", name),
                ProposedAction::Respond { .. } => "respond".to_string(),
                ProposedAction::Delegate { target, .. } => format!("delegate::{}", target),
                ProposedAction::Terminate { .. } => "terminate".to_string(),
            });

        // Concatenate all active policy sources into one policy set
        let combined_source: String = active_policies
            .iter()
            .map(|p| p.source.as_str())
            .collect::<Vec<_>>()
            .join("\n");

        // Parse into a Cedar PolicySet
        let policy_set = match combined_source.parse::<PolicySet>() {
            Ok(ps) => ps,
            Err(e) => {
                tracing::error!("Cedar policy parse error: {}", e);
                return LoopDecision::Deny {
                    reason: format!("Cedar policy parse error: {}", e),
                };
            }
        };

        // Build Cedar PARC request
        let Ok(agent_type) = EntityTypeName::from_str("Agent") else {
            return LoopDecision::Deny {
                reason: "Cedar: invalid entity type 'Agent'".into(),
            };
        };
        let Ok(agent_eid) = EntityId::from_str(&agent_id.to_string()) else {
            return LoopDecision::Deny {
                reason: format!("Cedar: invalid agent id '{}'", agent_id),
            };
        };
        let principal = EntityUid::from_type_name_and_id(agent_type, agent_eid);

        let Ok(action_type) =
            EntityTypeName::from_str(contract.map(|c| c.action_type.as_str()).unwrap_or("Action"))
        else {
            return LoopDecision::Deny {
                reason: "Cedar: invalid entity type 'Action'".into(),
            };
        };
        let Ok(action_eid) = EntityId::from_str(&action_name) else {
            return LoopDecision::Deny {
                reason: format!("Cedar: invalid action name '{}'", action_name),
            };
        };
        let cedar_action = EntityUid::from_type_name_and_id(action_type, action_eid);
        if let Some(reason) = forbid_in_other_namespace(&policy_set, &cedar_action) {
            return LoopDecision::Deny { reason };
        }

        let Ok(resource_type) = EntityTypeName::from_str(
            contract
                .map(|c| c.resource_type.as_str())
                .unwrap_or("Resource"),
        ) else {
            return LoopDecision::Deny {
                reason: "Cedar: invalid entity type 'Resource'".into(),
            };
        };
        let Ok(resource_eid) = EntityId::from_str(
            contract
                .map(|c| c.resource_id.as_str())
                .unwrap_or("default"),
        ) else {
            return LoopDecision::Deny {
                reason: "Cedar: invalid entity id 'default'".into(),
            };
        };
        let resource = EntityUid::from_type_name_and_id(resource_type, resource_eid);

        let mut trusted = state.trusted_context.clone();
        let mut entities = Entities::empty();
        if let Some(prepared) = prepared {
            trusted.insert("invocation".into(), prepared.policy_context());
        }
        if let (Some(prepared), Some(contract)) = (prepared, contract) {
            let value = serde_json::json!([{
                "uid": {"type": contract.resource_type, "id": contract.resource_id},
                "attrs": resource_attrs(contract, prepared),
                "parents": [],
            }]);
            entities = match Entities::from_json_value(value, None) {
                Ok(entities) => entities,
                Err(e) => {
                    return LoopDecision::Deny {
                        reason: format!("invalid prepared resource: {e}"),
                    }
                }
            };
        }
        let context = match build_context(&trusted) {
            Ok(context) => context,
            Err(reason) => return LoopDecision::Deny { reason },
        };
        let request = match Request::new(principal, cedar_action, resource, context, None) {
            Ok(r) => r,
            Err(e) => {
                tracing::error!("Cedar request construction error: {}", e);
                return LoopDecision::Deny {
                    reason: format!("Cedar request error: {}", e),
                };
            }
        };

        // Run the Cedar Authorizer
        let authorizer = Authorizer::new();
        let response = authorizer.is_authorized(&request, &policy_set, &entities);

        // A policy that errors during evaluation is skipped by Cedar. If the
        // erroring policy was a `forbid`, a broad `permit` would then win and
        // the action would be allowed. Treat any evaluation error as a deny.
        let errors: Vec<String> = response
            .diagnostics()
            .errors()
            .map(|e| e.to_string())
            .collect();
        if !errors.is_empty() {
            tracing::error!(
                action = %action_name,
                "Cedar policy evaluation errors: {}",
                errors.join("; ")
            );
            return LoopDecision::Deny {
                reason: format!(
                    "Cedar denied action '{}' for agent {}: policy evaluation errors: {}",
                    action_name,
                    agent_id,
                    errors.join("; ")
                ),
            };
        }

        match response.decision() {
            Decision::Allow => LoopDecision::Allow,
            Decision::Deny => LoopDecision::Deny {
                reason: format!(
                    "Cedar denied action '{}' for agent {}",
                    action_name, agent_id
                ),
            },
        }
    }
}

#[async_trait::async_trait]
impl ReasoningPolicyGate for CedarPolicyGate {
    async fn evaluate_prepared(
        &self,
        agent_id: &AgentId,
        prepared: &super::prepared::PreparedAction,
        state: &LoopState,
    ) -> LoopDecision {
        let policies = self.policies.read().await;
        self.evaluate_against_policies(
            &policies,
            agent_id,
            prepared.action(),
            state,
            Some(prepared),
        )
    }

    async fn evaluate_action(
        &self,
        agent_id: &AgentId,
        action: &ProposedAction,
        state: &LoopState,
    ) -> LoopDecision {
        let policies = self.policies.read().await;
        self.evaluate_against_policies(&policies, agent_id, action, state, None)
    }
}

/// Errors from the Cedar gate.
#[derive(Debug, thiserror::Error)]
pub enum CedarGateError {
    #[error("Cedar policy parse error: {0}")]
    ParseError(String),

    #[error("Cedar evaluation error: {0}")]
    EvaluationError(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reasoning::conversation::Conversation;

    fn test_state() -> LoopState {
        LoopState::new(AgentId::new(), Conversation::new())
    }

    #[tokio::test]
    async fn test_deny_by_default_no_policies() {
        let gate = CedarPolicyGate::deny_by_default();
        let agent = AgentId::new();
        let action = ProposedAction::Respond {
            content: "hello".into(),
        };

        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        assert!(matches!(decision, LoopDecision::Deny { .. }));
    }

    #[tokio::test]
    async fn test_allow_by_default_no_policies() {
        let gate = CedarPolicyGate::allow_by_default();
        let agent = AgentId::new();
        let action = ProposedAction::Respond {
            content: "hello".into(),
        };

        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        assert!(matches!(decision, LoopDecision::Allow));
    }

    #[tokio::test]
    async fn test_permit_policy_allows() {
        let gate = CedarPolicyGate::deny_by_default();

        gate.add_policy(CedarPolicy {
            name: "allow_respond".into(),
            source: r#"permit(principal, action == Action::"respond", resource);"#.into(),
            active: true,
        })
        .await;

        let agent = AgentId::new();
        let action = ProposedAction::Respond {
            content: "hello".into(),
        };

        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        assert!(matches!(decision, LoopDecision::Allow));
    }

    #[tokio::test]
    async fn test_forbid_policy_denies() {
        let gate = CedarPolicyGate::allow_by_default();

        gate.add_policy(CedarPolicy {
            name: "deny_search".into(),
            source: r#"forbid(principal, action == Action::"tool_call::search", resource);"#.into(),
            active: true,
        })
        .await;

        let agent = AgentId::new();
        let action = ProposedAction::ToolCall {
            call_id: "c1".into(),
            name: "search".into(),
            arguments: "{}".into(),
        };

        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        assert!(matches!(decision, LoopDecision::Deny { .. }));
    }

    #[tokio::test]
    async fn test_erroring_forbid_denies_despite_broad_permit() {
        let gate = CedarPolicyGate::deny_by_default();

        gate.add_policy(CedarPolicy {
            name: "allow_everything".into(),
            source: r#"permit(principal, action, resource);"#.into(),
            active: true,
        })
        .await;
        // `context.missing_field` does not exist, so this forbid errors at
        // evaluation time. Cedar skips it; the gate must not.
        gate.add_policy(CedarPolicy {
            name: "forbid_on_missing_field".into(),
            source:
                r#"forbid(principal, action, resource) when { context.missing_field like "x" };"#
                    .into(),
            active: true,
        })
        .await;

        let agent = AgentId::new();
        let action = ProposedAction::Respond {
            content: "hello".into(),
        };

        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        match decision {
            LoopDecision::Deny { reason } => {
                assert!(reason.contains("policy evaluation errors"), "{reason}");
                assert!(reason.contains("policy1"), "{reason}");
            }
            other => panic!("expected deny, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn test_inactive_policy_ignored() {
        let gate = CedarPolicyGate::deny_by_default();

        gate.add_policy(CedarPolicy {
            name: "allow_all".into(),
            source: r#"permit(principal, action == Action::"respond", resource);"#.into(),
            active: false, // Inactive
        })
        .await;

        let agent = AgentId::new();
        let action = ProposedAction::Respond {
            content: "hello".into(),
        };

        // Should still deny because the policy is inactive
        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        assert!(matches!(decision, LoopDecision::Deny { .. }));
    }

    #[tokio::test]
    async fn test_add_and_remove_policy() {
        let gate = CedarPolicyGate::deny_by_default();

        gate.add_policy(CedarPolicy {
            name: "test".into(),
            source: r#"permit(principal, action, resource);"#.into(),
            active: true,
        })
        .await;

        assert_eq!(gate.list_policies().await.len(), 1);
        assert!(gate.remove_policy("test").await);
        assert!(gate.list_policies().await.is_empty());
        assert!(!gate.remove_policy("test").await);
    }

    #[tokio::test]
    async fn test_active_policy_count() {
        let gate = CedarPolicyGate::deny_by_default();

        gate.add_policy(CedarPolicy {
            name: "a".into(),
            source: r#"permit(principal, action, resource);"#.into(),
            active: true,
        })
        .await;
        gate.add_policy(CedarPolicy {
            name: "b".into(),
            source: r#"forbid(principal, action, resource);"#.into(),
            active: false,
        })
        .await;
        gate.add_policy(CedarPolicy {
            name: "c".into(),
            source: r#"permit(principal, action, resource);"#.into(),
            active: true,
        })
        .await;

        assert_eq!(gate.active_policy_count().await, 2);
    }

    #[tokio::test]
    async fn test_forbid_takes_precedence() {
        let gate = CedarPolicyGate::allow_by_default();

        // Both permit and forbid for the same action — forbid wins (Cedar semantics)
        gate.add_policy(CedarPolicy {
            name: "allow_respond".into(),
            source: r#"permit(principal, action == Action::"respond", resource);"#.into(),
            active: true,
        })
        .await;
        gate.add_policy(CedarPolicy {
            name: "deny_respond".into(),
            source: r#"forbid(principal, action == Action::"respond", resource);"#.into(),
            active: true,
        })
        .await;

        let agent = AgentId::new();
        let action = ProposedAction::Respond {
            content: "hello".into(),
        };

        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        assert!(matches!(decision, LoopDecision::Deny { .. }));
    }

    #[tokio::test]
    async fn test_delegate_action_mapping() {
        let gate = CedarPolicyGate::deny_by_default();

        gate.add_policy(CedarPolicy {
            name: "allow_delegate".into(),
            source: r#"permit(principal, action == Action::"delegate::reviewer", resource);"#
                .into(),
            active: true,
        })
        .await;

        let agent = AgentId::new();
        let action = ProposedAction::Delegate {
            call_id: "test-call".into(),
            target: "reviewer".into(),
            message: "review this".into(),
        };

        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        assert!(matches!(decision, LoopDecision::Allow));
    }

    #[test]
    fn test_cedar_policy_serialization() {
        let policy = CedarPolicy {
            name: "test".into(),
            source: r#"permit(principal, action, resource);"#.into(),
            active: true,
        };

        let json = serde_json::to_string(&policy).unwrap();
        let restored: CedarPolicy = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.name, "test");
        assert!(restored.active);
    }

    #[tokio::test]
    async fn test_context_grounding_gates_escalation() {
        let gate = CedarPolicyGate::deny_by_default();
        gate.add_policy(CedarPolicy {
            name: "escalate_when_critical".into(),
            source: r#"permit(principal, action == Action::"tool_call::escalate", resource) when { context.ticket_severity == "critical" };"#.into(),
            active: true,
        })
        .await;

        let agent = AgentId::new();
        let action = ProposedAction::ToolCall {
            call_id: "c".into(),
            name: "escalate".into(),
            arguments: "{}".into(),
        };

        // Benign ticket severity -> escalation denied.
        let mut benign = test_state();
        benign
            .trusted_context
            .insert("ticket_severity".into(), serde_json::json!("low"));
        assert!(matches!(
            gate.evaluate_action(&agent, &action, &benign).await,
            LoopDecision::Deny { .. }
        ));

        // Critical trusted severity -> escalation permitted.
        let mut critical = test_state();
        critical
            .trusted_context
            .insert("ticket_severity".into(), serde_json::json!("critical"));
        assert!(matches!(
            gate.evaluate_action(&agent, &action, &critical).await,
            LoopDecision::Allow
        ));
    }

    #[tokio::test]
    async fn test_invalid_policy_source_returns_deny() {
        let gate = CedarPolicyGate::allow_by_default();

        gate.add_policy(CedarPolicy {
            name: "broken".into(),
            source: "this is not valid cedar policy syntax at all!!!".into(),
            active: true,
        })
        .await;

        let agent = AgentId::new();
        let action = ProposedAction::Respond {
            content: "hello".into(),
        };

        let decision = gate.evaluate_action(&agent, &action, &test_state()).await;
        assert!(
            matches!(decision, LoopDecision::Deny { reason } if reason.contains("parse error"))
        );
    }

    #[tokio::test]
    async fn test_orchestrator_policy_file_permits_safe_tools_denies_shell() {
        // Locate the shipped policy relative to the workspace root. Tests
        // run with CWD = the crate dir (crates/runtime), so walk up two.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../policies/shell/orchestrator.cedar");
        assert!(
            path.exists(),
            "policies/shell/orchestrator.cedar must ship under the workspace root (looked at {})",
            path.display()
        );

        let gate = CedarPolicyGate::deny_by_default();
        let n = gate
            .reload_policies_from_file(&path)
            .await
            .expect("orchestrator.cedar must load");
        assert!(n >= 1, "expected at least one policy rule");

        let agent = AgentId::new();

        // Every safe tool must be ALLOWED.
        for tool in [
            "list_agents",
            "validate_dsl",
            "validate_cedar",
            "validate_toolclad",
            "save_artifact",
            "delegate",
            "read_file",
            "search",
        ] {
            let action = ProposedAction::ToolCall {
                call_id: "c".into(),
                name: tool.into(),
                arguments: "{}".into(),
            };
            assert!(
                matches!(
                    gate.evaluate_action(&agent, &action, &test_state()).await,
                    LoopDecision::Allow
                ),
                "tool '{tool}' should be permitted by orchestrator.cedar"
            );
        }

        // Unsafe tool must be DENIED (fail-closed for anything not listed).
        let shell = ProposedAction::ToolCall {
            call_id: "c".into(),
            name: "shell".into(),
            arguments: "{}".into(),
        };
        assert!(
            matches!(
                gate.evaluate_action(&agent, &shell, &test_state()).await,
                LoopDecision::Deny { .. }
            ),
            "tool 'shell' must be denied by orchestrator.cedar"
        );

        // Control-flow actions must be ALLOWED — otherwise the loop can never
        // deliver a final answer and spins to the iteration limit.
        for action in [
            ProposedAction::Respond {
                content: "hi".into(),
            },
            ProposedAction::Terminate {
                reason: "done".into(),
                output: "ok".into(),
            },
        ] {
            assert!(
                matches!(
                    gate.evaluate_action(&agent, &action, &test_state()).await,
                    LoopDecision::Allow
                ),
                "respond/terminate must be permitted by orchestrator.cedar"
            );
        }
    }

    #[tokio::test]
    async fn test_permit_all_wildcard() {
        let gate = CedarPolicyGate::deny_by_default();

        // Cedar wildcard permit: allows any principal/action/resource
        gate.add_policy(CedarPolicy {
            name: "permit_all".into(),
            source: r#"permit(principal, action, resource);"#.into(),
            active: true,
        })
        .await;

        let agent = AgentId::new();

        // Should permit any action
        let respond = ProposedAction::Respond {
            content: "hi".into(),
        };
        assert!(matches!(
            gate.evaluate_action(&agent, &respond, &test_state()).await,
            LoopDecision::Allow
        ));

        let tool = ProposedAction::ToolCall {
            call_id: "c1".into(),
            name: "search".into(),
            arguments: "{}".into(),
        };
        assert!(matches!(
            gate.evaluate_action(&agent, &tool, &test_state()).await,
            LoopDecision::Allow
        ));
    }

    #[test]
    fn forbid_written_for_another_namespace_is_a_refusal() {
        let action = EntityUid::from_str(r#"Action::"tool_call::list_agents""#).unwrap();
        let other: PolicySet = r#"
            forbid(principal, action == Symbi::Action::"tool_call::list_agents", resource);
            permit(principal, action == Action::"tool_call::list_agents", resource);
        "#
        .parse()
        .unwrap();
        let reason = forbid_in_other_namespace(&other, &action).unwrap();
        assert!(reason.contains("Symbi::Action"), "{reason}");

        // A permit in the other form only fails to allow; the right form and
        // other actions are left alone.
        let fine: PolicySet = r#"
            permit(principal, action == Symbi::Action::"tool_call::list_agents", resource);
            forbid(principal, action == Action::"tool_call::list_agents", resource);
            forbid(principal, action in [Symbi::Action::"tool_call::shell"], resource);
        "#
        .parse()
        .unwrap();
        assert!(forbid_in_other_namespace(&fine, &action).is_none());
    }
}
