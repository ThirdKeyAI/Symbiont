//! Fixed storage capability: authenticated local IPC, with no host process,
//! worker mount, administrator fallback or agent-controlled endpoint.
use super::{
    registry::StdioServerSpec,
    stdio_client::{verify_tool, McpInvocationResult},
};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[cfg(unix)]
type Stream = tokio::net::UnixStream;
#[cfg(windows)]
type Stream = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(windows)]
mod windows;

const MAX_FRAME: u64 = 2 * 1024 * 1024;
const TOOLS: &[&str] = &[
    "blob_put",
    "blob_get",
    "blob_list",
    "blob_checkpoint",
    "blob_resume",
];

async fn open(path: &std::path::Path) -> Result<Stream, String> {
    #[cfg(unix)]
    {
        let stream = Stream::connect(path)
            .await
            .map_err(|_| "Blob daemon unavailable; start it outside the agent worker")?;
        // SAFETY: geteuid has no arguments, pointers or failure mode.
        let uid = unsafe { libc::geteuid() };
        if stream
            .peer_cred()
            .map_err(|_| "Cannot verify Blob daemon owner")?
            .uid()
            != uid
        {
            return Err("Blob daemon belongs to a different user".into());
        }
        Ok(stream)
    }
    #[cfg(windows)]
    {
        if !path
            .to_str()
            .is_some_and(|p| p.starts_with(r"\\.\pipe\blob-"))
        {
            return Err("Blob requires a local Blob named pipe".into());
        }
        let stream = tokio::net::windows::named_pipe::ClientOptions::new()
            .open(path)
            .map_err(|_| "Blob daemon unavailable; start it outside the agent worker")?;
        windows::verify_owner(&stream).map_err(|_| "Cannot verify Blob daemon owner")?;
        Ok(stream)
    }
}

async fn call(
    stream: &mut BufReader<Stream>,
    id: u64,
    method: &str,
    params: Value,
    run: &str,
) -> Result<Value, String> {
    let mut request = serde_json::to_vec(
        &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params,"run_id":run}),
    )
    .map_err(|_| "Cannot encode Blob request")?;
    if request.len() as u64 > MAX_FRAME {
        return Err("Blob request exceeds broker limit".into());
    }
    request.push(b'\n');
    stream
        .get_mut()
        .write_all(&request)
        .await
        .map_err(|_| "Blob disconnected; reconcile before retrying writes")?;
    let mut response = Vec::new();
    (&mut *stream)
        .take(MAX_FRAME + 1)
        .read_until(b'\n', &mut response)
        .await
        .map_err(|_| "Blob disconnected; reconcile before retrying writes")?;
    if response.len() as u64 > MAX_FRAME || response.last() != Some(&b'\n') {
        return Err("Invalid or oversized Blob response; write outcome may be unknown".into());
    }
    let value: Value = serde_json::from_slice(&response).map_err(|_| "Invalid Blob response")?;
    if value["id"] != id || value["jsonrpc"] != "2.0" {
        return Err("Mismatched Blob response".into());
    }
    if value.get("error").is_some() {
        let code = value["error"]["data"]["code"]
            .as_str()
            .unwrap_or("internal");
        // Do not relay arbitrary server error text into operator logs.
        let code = match code {
            "forbidden"
            | "conflict"
            | "not_found"
            | "invalid_argument"
            | "too_large"
            | "backend_unavailable" => code,
            _ => "internal",
        };
        return Err(format!(
            "Blob returned {code}; reconcile before retrying writes"
        ));
    }
    value
        .get("result")
        .cloned()
        .ok_or_else(|| "Missing Blob result".into())
}

pub(crate) async fn invoke(
    spec: &StdioServerSpec,
    tool: &str,
    mut args: serde_json::Map<String, Value>,
    run: &str,
    timeout: Duration,
) -> Result<McpInvocationResult, String> {
    if !TOOLS.contains(&tool) || args.contains_key("source") || args.contains_key("save_to") {
        return Err("Blob broker permits only the five inline storage tools".into());
    }
    let blob = spec.blob.as_ref().ok_or("Missing Blob connection")?;
    let token = spec
        .env
        .get("BLOB_TOKEN")
        .ok_or("Missing scoped Blob token")?;
    if tool == "blob_checkpoint" {
        if args.get("auto_context").and_then(Value::as_bool) != Some(false) {
            return Err(
                "Blob broker requires explicit checkpoint context and auto_context=false".into(),
            );
        }
        let context = args
            .entry("context")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Invalid checkpoint context")?;
        context.insert("symbiont_run_id".into(), json!(run));
    }
    tokio::time::timeout(timeout, async {
        let mut stream = BufReader::new(open(&blob.socket).await?);
        call(&mut stream, 1, "auth.hello", json!({"token":token}), run).await?;
        let tools = call(&mut stream, 2, "mcp.tools", json!({}), run).await?;
        let matches: Vec<_> = tools["tools"].as_array().ok_or("Missing Blob schemas")?.iter()
            .filter(|candidate| candidate["name"].as_str() == Some(tool)).collect();
        if matches.len() != 1 { return Err("Missing or ambiguous Blob tool".into()); }
        let schema = serde_json::from_value(matches[0].clone()).map_err(|_| "Invalid Blob schema")?;
        verify_tool(spec, tool, schema).await?;
        let result = call(&mut stream, 3, "mcp.call", json!({"name":tool,"arguments":args}), run).await?;
        Ok(McpInvocationResult {
            content: json!([{"type":"text","text":serde_json::to_string(&result).map_err(|_| "Invalid Blob result")?}]),
            created_files: json!([]),
        })
    }).await.map_err(|_| "Blob deadline expired; reconcile before retrying writes")?
}
