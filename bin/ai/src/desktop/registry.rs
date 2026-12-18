//! Connections snapshot metadata at initialization. Recheck the binding and
//! desktop generation on each call, including after a blocking child request.
use super::{active_session, format, Result, String, Value, Vec};
use libconf::{ConfClient, ConfValue, RegistryScope::System};
use libmcp::{Client, Registry};

const ROOT: &str = "mcp/providers";
struct Binding {
    path: String,
    builtin: bool,
    tool: Value,
}
pub struct Providers {
    session: u32,
    entries: Vec<Binding>,
}

fn identifier(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

impl Providers {
    pub fn load(session: u32) -> Self {
        let mut providers = Self {
            session,
            entries: Vec::new(),
        };
        let Ok(items) = ConfClient::connect("ai").and_then(|mut c| c.list(System, ROOT)) else {
            return providers;
        };
        let mut budget = libmcp::MAX_LINE / 2;
        for item in &items {
            let Some(namespace) = item.path.strip_suffix("/descriptor") else {
                continue;
            };
            let Some(prefix) = namespace.strip_prefix("mcp/providers/") else {
                continue;
            };
            let enabled = format!("{namespace}/enabled");
            if !identifier(prefix)
                || !items
                    .iter()
                    .any(|i| i.path == enabled && i.value == Some(ConfValue::Bool(true)))
            {
                continue;
            }
            let Some(ConfValue::String(raw)) = &item.value else {
                continue;
            };
            if raw.len() > budget {
                continue;
            }
            let Some(descriptor) = libmcp::parse(raw) else {
                continue;
            };
            let daemon = descriptor["daemon"].as_str().unwrap_or("");
            if !identifier(daemon) || !daemon.ends_with("mcpd") {
                continue;
            }
            let path = format!("/System/bin/{daemon}");
            let mut stat = [0; 7];
            if anyos_std::fs::lstat(&path, &mut stat) != 0 || stat[0] != 0 || stat[2] & 1 != 0 {
                continue;
            }
            let Some(tools) = descriptor["tools"].as_array() else {
                continue;
            };
            budget -= raw.len();
            let start = providers.entries.len();
            for tool in tools {
                let name = tool["name"].as_str().unwrap_or("");
                if !name
                    .strip_prefix(prefix)
                    .and_then(|s| s.strip_prefix('_'))
                    .is_some_and(|s| s.len() <= 48 && s.split('_').all(identifier))
                    || !tool["description"].is_string()
                    || tool["inputSchema"]["type"].as_str() != Some("object")
                    || providers
                        .entries
                        .iter()
                        .any(|b| b.tool["name"].as_str() == Some(name))
                    || providers.entries.len() >= 64
                {
                    providers.entries.truncate(start);
                    break;
                }
                providers.entries.push(Binding {
                    path: path.clone(),
                    builtin: false,
                    tool: tool.clone(),
                });
            }
        }
        // The system catalog has fixed code and arguments. Only the enabled
        // flag is a configurable value, never a path or a command line.
        for bundle in libconf_schema::bundles::catalog() {
            let key = format!("{}/{}", libconf_schema::bundles::NAMESPACE, bundle.tool);
            if !items
                .iter()
                .any(|item| item.path == key && item.value == Some(ConfValue::Bool(true)))
                || providers
                    .entries
                    .iter()
                    .any(|b| b.tool["name"].as_str() == Some(bundle.tool))
                || !super::bundles::installed(&bundle)
            {
                continue;
            }
            let tool = libmcp::object([
                ("name", libmcp::string(bundle.tool)),
                ("description", libmcp::string(bundle.description)),
                ("inputSchema", libmcp::no_arguments()),
            ]);
            let len = tool.to_json_string().len() + 1;
            if len > budget || providers.entries.len() >= 128 {
                break;
            }
            budget -= len;
            providers.entries.push(Binding {
                path: String::from("/System/bin/ai"),
                builtin: true,
                tool,
            });
        }
        providers
    }

    fn forward(&self, binding: &Binding, name: &str, args: &Value) -> Result<String> {
        if active_session()? != self.session {
            return Err("Desktop session changed");
        }
        let current = Self::load(self.session);
        if !current.entries.iter().any(|b| {
            b.path == binding.path && b.tool.to_json_string() == binding.tool.to_json_string()
        }) {
            return Err("Provider configuration changed");
        }
        let command = if binding.builtin {
            format!("mcp --bundle {name}")
        } else {
            String::new()
        };
        let mut client = Client::spawn(&binding.path, &command)?;
        let reply = client.call(name, args.clone())?;
        if active_session()? != self.session {
            return Err("Desktop session changed");
        }
        if reply["isError"].as_bool() != Some(false) {
            return Err("Application rejected the request");
        }
        reply["content"][0]["text"]
            .as_str()
            .map(String::from)
            .ok_or("Malformed application reply")
    }
}

impl Registry for Providers {
    fn list(&self) -> Vec<Value> {
        self.entries.iter().map(|b| b.tool.clone()).collect()
    }
    fn call(&self, name: &str, args: &Value) -> Option<Result<String>> {
        let binding = self
            .entries
            .iter()
            .find(|b| b.tool["name"].as_str() == Some(name))?;
        Some(self.forward(binding, name, args))
    }
}
