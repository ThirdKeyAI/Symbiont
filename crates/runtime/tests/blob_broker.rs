//! Real Blob daemon calls through the protected journal and Cedar dispatcher.
#![cfg(all(unix, feature = "mcp-client", feature = "cedar"))]
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};
use symbi_runtime::{
    reasoning::{
        conversation::Conversation,
        governed_session::{BrokerToolCall, GovernedToolSession},
        loop_types::{LoopConfig, LoopState},
        protected_journal::ProtectedJournal,
        run_audit::{open_run_journal, RunAuditReference},
        CedarPolicy, CedarPolicyGate,
    },
    toolclad::{Manifest, ToolCladExecutor},
    types::AgentId,
};

struct Fixture {
    root: tempfile::TempDir,
    binary: PathBuf,
}
impl Fixture {
    fn cli(&self, args: &[&str]) -> Value {
        let output = Command::new(&self.binary)
            .args(args)
            .arg("--json")
            .current_dir(self.root.path())
            .env("BLOB_HOME", self.root.path().join("locker"))
            .env_remove("BLOB_TOKEN")
            .env_remove("BLOB_PASSPHRASE")
            .env_remove("BLOB_MASTER_SECRET")
            .env_remove("BLOB_RUN_ID")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "Blob fixture command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
    async fn session(&self) -> (GovernedToolSession, RunAuditReference) {
        let manifests: Vec<_> = std::fs::read_dir(self.root.path().join("tools"))
            .unwrap()
            .map(|entry| {
                let source = std::fs::read_to_string(entry.unwrap().path()).unwrap();
                let manifest: Manifest = toml::from_str(&source).unwrap();
                (manifest.tool.name.clone(), manifest)
            })
            .collect();
        // Default Docker boundary remains selected. The fixed storage broker
        // runs in the trusted runtime; it neither launches nor mounts a worker.
        let executor =
            Arc::new(ToolCladExecutor::new(manifests).with_project_sandbox(self.root.path()));
        let gate = Arc::new(CedarPolicyGate::deny_by_default());
        gate.add_policy(CedarPolicy { name:"blob-write".into(), active:true,
            source:r#"permit(principal, action == Action::"tool_call::blob_put", resource) when { context.invocation.arguments.namespace == "projects/demo" };"#.into() }).await;
        gate.add_policy(CedarPolicy { name:"blob-checkpoint".into(), active:true,
            source:r#"permit(principal, action == Action::"tool_call::blob_checkpoint", resource) when { context.invocation.arguments.namespace == "checkpoints/demo" };"#.into() }).await;
        gate.add_policy(CedarPolicy { name:"blob-read".into(), active:true,
            source:r#"permit(principal, action in [Action::"tool_call::blob_get", Action::"tool_call::blob_resume"], resource);"#.into() }).await;
        let state = LoopState::new(
            AgentId::new(),
            Conversation::with_system("Blob handoff fixture"),
        );
        let (journal, audit) = open_run_journal(self.root.path(), state.agent_id)
            .await
            .unwrap();
        let session = GovernedToolSession::start(
            executor,
            gate,
            journal,
            state,
            LoopConfig {
                timeout: Duration::from_secs(90),
                max_iterations: 20,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        (session, audit)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = Command::new(&self.binary)
            .args(["daemon", "stop"])
            .env("BLOB_HOME", self.root.path().join("locker"))
            .env_remove("BLOB_TOKEN")
            .env_remove("BLOB_RUN_ID")
            .output();
    }
}
async fn call(
    session: &GovernedToolSession,
    id: &str,
    name: &str,
    arguments: Value,
    error: bool,
) -> String {
    let result = session
        .call(BrokerToolCall {
            call_id: id.into(),
            name: name.into(),
            arguments,
        })
        .await
        .unwrap_or_else(|error| panic!("{id}: {error}"));
    assert_eq!(result.is_error, error, "{id}: {}", result.content);
    result.content
}
fn verify(audit: &RunAuditReference) {
    let key: [u8; 32] = hex::decode(&audit.public_key).unwrap().try_into().unwrap();
    let entries = ProtectedJournal::verify_run(&audit.path, &key, audit.run_id).unwrap();
    assert!(!entries.is_empty());
}

#[tokio::test]
#[ignore = "requires BLOB_TEST_BINARY from the matching Blob feature branch"]
async fn governed_blob_handoffs() {
    let binary = std::env::var_os("BLOB_TEST_BINARY").expect("Set BLOB_TEST_BINARY");
    // Isolate the persistent SchemaPin key store without changing process-wide
    // HOME while other tests may be running.
    if std::env::var_os("BLOB_TEST_ISOLATED").is_none() {
        let home = tempfile::Builder::new()
            .prefix("symbi-blob-home-")
            .tempdir_in("/tmp")
            .unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "governed_blob_handoffs",
                "--ignored",
                "--nocapture",
            ])
            .env("HOME", home.path())
            .env("BLOB_TEST_ISOLATED", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let fixture = Fixture {
        root: tempfile::Builder::new()
            .prefix("symbi-blob-")
            .tempdir_in("/tmp")
            .unwrap(),
        binary: PathBuf::from(binary),
    };
    assert!(Path::new(&fixture.binary).is_absolute());
    fixture.cli(&["init", "--yes", "--insecure-file-key"]);
    let connected = fixture.cli(&[
        "connect",
        "symbiont",
        "--scope",
        "projects/demo:rw",
        "--scope",
        "checkpoints/demo:rw",
    ]);
    let (writer, writer_audit) = fixture.session().await;
    call(
        &writer,
        "denied",
        "blob_put",
        json!({"namespace":"projects/denied","name":"note","content":"denied"}),
        true,
    )
    .await;
    assert!(
        fixture.cli(&["log", "--run-id", &writer_audit.run_id.to_string()])["entries"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    call(&writer, "save", "blob_put", json!({"namespace":"projects/demo","name":"findings","content":"original evidence","if_version":0}), false).await;
    let stored = fixture.cli(&["get", "projects/demo/findings"]);
    assert_eq!(stored["content"], "original evidence");
    let uri = stored["uri"].as_str().unwrap().to_owned();
    call(&writer, "checkpoint", "blob_checkpoint", json!({"namespace":"checkpoints/demo","task":"handoff",
        "status":"in_progress","summary":"Findings saved","next_action":"Review pinned evidence","if_version":0,
        "auto_context":false,"context":{"symbiont_run_id":"caller-forged"},"artifacts":[{"uri":uri}]}), false).await;
    call(&writer, "update", "blob_put", json!({"namespace":"projects/demo","name":"findings","content":"later evidence","if_version":1}), false).await;
    writer.close().await.unwrap();
    verify(&writer_audit);
    let log = fixture.cli(&["log", "--run-id", &writer_audit.run_id.to_string()]);
    assert!(log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["op"] == "ckpt.save"));
    let (reader, reader_audit) = fixture.session().await;
    let resumed = call(
        &reader,
        "resume",
        "blob_resume",
        json!({"namespace":"checkpoints/demo","task":"handoff"}),
        false,
    )
    .await;
    assert!(
        resumed.contains(&writer_audit.run_id.to_string()) && !resumed.contains("caller-forged")
    );
    let pinned = call(&reader, "read", "blob_get", json!({"uri":uri}), false).await;
    assert!(pinned.contains("original evidence") && !pinned.contains("later evidence"));
    call(
        &reader,
        "file-denied",
        "blob_get",
        json!({"uri":uri,"save_to":"/tmp/forbidden-blob-file"}),
        true,
    )
    .await;
    call(
        &reader,
        "scope-denied",
        "blob_get",
        json!({"namespace":"projects/private","name":"secret"}),
        true,
    )
    .await;
    // A bad provisioned key must block the call before the object is changed.
    assert!(reader.close().await.is_err());
    verify(&reader_audit);
    let (reader, reader_audit) = fixture.session().await;
    let config = fixture.root.path().join("mcp-config.toml");
    let original = std::fs::read_to_string(&config).unwrap();
    let mut changed: toml::Value = toml::from_str(&original).unwrap();
    changed["servers"]["blob"]["public_key_pem"] = toml::Value::String("invalid public key".into());
    std::fs::write(&config, toml::to_string(&changed).unwrap()).unwrap();
    call(&reader, "unsigned", "blob_put", json!({"namespace":"projects/demo","name":"findings","content":"must not persist","if_version":2}), true).await;
    assert_eq!(
        fixture.cli(&["get", "projects/demo/findings"])["content"],
        "later evidence"
    );
    std::fs::write(config, original).unwrap();
    assert!(reader.close().await.is_err());
    verify(&reader_audit);
    let (reader, reader_audit) = fixture.session().await;
    fixture.cli(&["token", "revoke", connected["token_name"].as_str().unwrap()]);
    call(&reader, "revoked", "blob_get", json!({"uri":uri}), true).await;
    assert!(reader.close().await.is_err());
    verify(&reader_audit);
}
