//! Registry mapping MCP server names (referenced from ToolClad `[mcp]`
//! manifests) to a stdio launch spec. Loaded from the project's
//! `mcp-config.toml`. Outside production, a project without one may fall
//! back to the user default `~/.symbiont/mcp-config.toml`; in production the
//! home fallback is refused, so a server launch spec always comes from the
//! deployed project.

use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct StdioServerSpec {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    /// HTTPS discovery URL for the server's SchemaPin public key (PEM).
    /// Enforcement requires this URL or an operator-provisioned public key.
    /// Missing trust configuration blocks invocation.
    #[serde(default)]
    pub public_key_url: Option<String>,
    /// Optional operator-provisioned public trust anchor for offline verification.
    /// It is never taken from the server's response or passed to its environment.
    #[serde(default)]
    pub public_key_pem: Option<String>,
    /// Fixed Blob daemon transport owned by the trusted runtime, never a worker.
    #[serde(default)]
    pub blob: Option<BlobConnection>,
}

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlobConnection {
    pub socket: PathBuf,
    #[serde(default)]
    pub token_file: Option<PathBuf>,
    /// Resolve once while preparing the call, before authorization.
    #[serde(default)]
    pub token_env: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryFile {
    #[serde(default)]
    servers: HashMap<String, StdioServerSpec>,
}

#[derive(Debug, Clone, Default)]
pub struct McpServerRegistry {
    servers: HashMap<String, StdioServerSpec>,
}

impl McpServerRegistry {
    /// The registry of the project in the process working directory. See
    /// [`Self::load_for_project`].
    pub fn load() -> Result<Self, String> {
        Self::load_for_project(std::path::Path::new("."))
    }

    /// Use `<project>/mcp-config.toml`, or (outside production only) the
    /// user registry when the project has none. An invalid project registry
    /// never falls back to a different server configuration with potentially
    /// broader authority.
    pub fn load_for_project(project: &std::path::Path) -> Result<Self, String> {
        let production = crate::env::is_production().map_err(|e| e.to_string())?;
        Self::load_from_paths(&Self::candidate_paths(project, production))
    }

    fn load_from_paths(paths: &[PathBuf]) -> Result<Self, String> {
        for path in paths {
            match std::fs::symlink_metadata(path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(format!(
                        "Cannot inspect MCP registry {}: {error}",
                        path.display()
                    ))
                }
                Ok(_) => {}
            }
            let contents = std::fs::read_to_string(path)
                .map_err(|error| format!("Cannot read MCP registry {}: {error}", path.display()))?;
            return Self::from_toml_str(&contents)
                .map_err(|error| format!("Invalid MCP registry {}: {error}", path.display()));
        }
        Ok(Self::default())
    }

    fn candidate_paths(project: &std::path::Path, production: bool) -> Vec<PathBuf> {
        let mut v = vec![project.join("mcp-config.toml")];
        if !production {
            if let Some(home) = dirs::home_dir() {
                v.push(home.join(".symbiont").join("mcp-config.toml"));
            }
        }
        v
    }

    pub fn from_toml_str(s: &str) -> Result<Self, String> {
        let mut file: RegistryFile = toml::from_str(s).map_err(|e| e.to_string())?;
        for spec in file.servers.values_mut() {
            if let Some(blob) = &spec.blob {
                if spec.command != "blob" || !spec.args.is_empty() || !blob.socket.is_absolute() {
                    return Err("Blob transport requires command='blob', no args and an absolute local socket".into());
                }
                if spec.env.keys().any(|key| key != "BLOB_TOKEN") {
                    return Err("Blob transport accepts only BLOB_TOKEN; locker keys must stay in the daemon".into());
                }
                if let Some(name) = &blob.token_env {
                    if name.is_empty()
                        || name.len() > 128
                        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                        || spec.env.contains_key("BLOB_TOKEN")
                        || blob.token_file.is_some()
                    {
                        return Err("Use a valid token_env name or env.BLOB_TOKEN, not both".into());
                    }
                    let token = std::env::var(name)
                        .map_err(|_| "Blob token environment variable is not set")?;
                    spec.env.insert("BLOB_TOKEN".into(), token);
                }
                if let Some(path) = &blob.token_file {
                    if !path.is_absolute() || spec.env.contains_key("BLOB_TOKEN") {
                        return Err("Use an absolute Blob connection token file without another token source".into());
                    }
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    std::fs::File::open(path)
                        .map_err(|_| "Cannot open Blob connection token file")?
                        .take(16 * 1024 + 1)
                        .read_to_end(&mut bytes)
                        .map_err(|_| "Cannot read Blob connection token file")?;
                    if bytes.len() > 16 * 1024 {
                        return Err("Blob connection token file is too large".into());
                    }
                    let value: serde_json::Value = serde_json::from_slice(&bytes)
                        .map_err(|_| "Invalid Blob connection token file")?;
                    let token = value["token"]
                        .as_str()
                        .ok_or("Missing Blob connection token")?;
                    spec.env.insert("BLOB_TOKEN".into(), token.to_owned());
                }
                if spec
                    .env
                    .get("BLOB_TOKEN")
                    .is_none_or(|s| s.is_empty() || s.len() > 4096)
                {
                    return Err("Blob transport needs a scoped BLOB_TOKEN".into());
                }
            }
        }
        Ok(Self {
            servers: file.servers,
        })
    }

    pub fn get(&self, server: &str) -> Option<&StdioServerSpec> {
        self.servers.get(server)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_servers_and_looks_up_by_name() {
        let toml = r#"
            [servers.fs]
            command = "mcp-fs"
            args = ["--root", "/tmp"]
            env = { A = "1" }
            [servers.bare]
            command = "bare-server"
        "#;
        let reg = McpServerRegistry::from_toml_str(toml).unwrap();
        let fs = reg.get("fs").expect("fs present");
        assert_eq!(fs.command, "mcp-fs");
        assert_eq!(fs.args, vec!["--root".to_string(), "/tmp".to_string()]);
        assert_eq!(fs.env.get("A").map(String::as_str), Some("1"));
        let bare = reg.get("bare").unwrap();
        assert!(bare.args.is_empty() && bare.env.is_empty());
        assert!(reg.get("missing").is_none());
    }

    #[test]
    fn empty_toml_is_empty_registry() {
        let reg = McpServerRegistry::from_toml_str("").unwrap();
        assert!(reg.get("anything").is_none());
    }

    #[test]
    fn blob_connection_requires_one_scoped_credential_source() {
        let root = tempfile::tempdir().unwrap();
        let token = root.path().join("token.json");
        std::fs::write(&token, r#"{"token":"fixture-scoped-token"}"#).unwrap();
        let mut spec = serde_json::json!({"command":"blob","blob":{
            "socket":root.path().join("daemon.sock"),"token_file":token}});
        let parse = |spec: serde_json::Value| {
            let value: toml::Value =
                serde_json::from_value(serde_json::json!({"servers":{"blob":spec}})).unwrap();
            McpServerRegistry::from_toml_str(&toml::to_string(&value).unwrap())
        };
        let registry = parse(spec.clone()).unwrap();
        std::fs::write(&token, r#"{"token":"changed"}"#).unwrap();
        assert_eq!(
            registry.get("blob").unwrap().env["BLOB_TOKEN"],
            "fixture-scoped-token"
        );
        spec["env"] = serde_json::json!({"BLOB_TOKEN":"another"});
        assert!(parse(spec.clone()).is_err());
        spec["env"] = serde_json::json!({"BLOB_MASTER_SECRET":"forbidden"});
        assert!(parse(spec.clone()).is_err());
        spec.as_object_mut().unwrap().remove("env");
        spec["blob"]["token_env"] = serde_json::json!("BLOB_CI_TOKEN");
        assert!(parse(spec.clone()).is_err());
        spec["blob"].as_object_mut().unwrap().remove("token_env");
        std::fs::write(token, vec![b'x'; 16 * 1024 + 1]).unwrap();
        assert!(parse(spec).is_err());
    }

    #[test]
    fn invalid_project_registry_cannot_fall_back_to_user_servers() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("project.toml");
        let fallback = dir.path().join("user.toml");
        std::fs::write(&fallback, "[servers.fallback]\ncommand = 'fixture'").unwrap();
        let paths = [local.clone(), fallback];
        assert!(McpServerRegistry::load_from_paths(&paths)
            .unwrap()
            .get("fallback")
            .is_some());
        for content in [
            "not valid TOML",
            "[servers.local]\ncommand = 'fixture'\npublic_key_urll = 'typo'",
        ] {
            std::fs::write(&local, content).unwrap();
            assert!(McpServerRegistry::load_from_paths(&paths).is_err());
        }
        std::fs::write(&local, "[servers.local]\ncommand = 'fixture'").unwrap();
        let registry = McpServerRegistry::load_from_paths(&paths).unwrap();
        assert!(registry.get("local").is_some());
        assert!(registry.get("fallback").is_none());
        std::fs::remove_file(&local).unwrap();
        std::fs::create_dir(&local).unwrap();
        assert!(McpServerRegistry::load_from_paths(&paths).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn dangling_registry_symlink_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp-config.toml");
        std::os::unix::fs::symlink(dir.path().join("missing"), &path).unwrap();
        assert!(McpServerRegistry::load_from_paths(&[path]).is_err());
    }

    #[test]
    fn registry_is_anchored_to_the_project_and_home_is_refused_in_production() {
        let project = std::path::Path::new("/srv/project");
        let paths = McpServerRegistry::candidate_paths(project, true);
        assert_eq!(paths, vec![project.join("mcp-config.toml")]);
        let dev = McpServerRegistry::candidate_paths(project, false);
        assert_eq!(dev[0], project.join("mcp-config.toml"));
        assert!(dev.iter().all(|p| p.is_absolute()));
    }
}
