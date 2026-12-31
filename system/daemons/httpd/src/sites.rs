//! The sites and the settings of the server in the registry of anyOS.
use anyos_std::{format, vec, String, Vec};
use libconf::{ConfClient, ConfValue, NodeKind, RegistryScope};
use libconf_schema::{default_bool, default_string, manifest, ServiceSchema};

const SITES: &str = "services/httpd/sites";
const HTTPD_DIRS: &[&str] = &["config"];
const HTTPD_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_string("config/default_index_csv", "index.html,index.htm"),
    default_bool("config/log", true),
];
const HTTPD_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "services/httpd",
    RegistryScope::System,
    1,
    HTTPD_DIRS,
    HTTPD_DEFAULTS,
    &[],
);
const HTTPD_SCHEMA: ServiceSchema<'static> = ServiceSchema::new("httpd", &HTTPD_MANIFEST);

pub struct GlobalConfig {
    pub default_index: Vec<String>,
    pub log: bool,
}

pub struct RewriteRule {
    pub pattern: String,
    pub target: String,
    pub is_prefix: bool, // pattern ends with /*
}

pub struct SiteConfig {
    pub name: String,
    pub port: u16,
    pub root: String,
    pub index_files: Vec<String>,
    pub enabled: bool,
    pub rewrites: Vec<RewriteRule>,
}

fn register_manifest() {
    let _ = HTTPD_SCHEMA.register();
}

/// A site for the first start. Not beside one that the user has made, it would
/// answer in its place, and not again after the user has removed it.
fn first_site(client: &mut ConfClient) {
    use RegistryScope::System;
    if !matches!(client.get(System, SITES), Err(libconf::ConfError::Remote(why)) if why == "not_found") {
        return;
    }
    let base = format!("{SITES}/default");
    if client.mkdir(System, SITES).is_err() || client.mkdir(System, &base).is_err() {
        return;
    }
    let text = |value: &str| ConfValue::String(String::from(value));
    for (key, value) in [
        ("name", text("Default Web Site")),
        ("port", ConfValue::Int(80)),
        ("root", text("/Users/Shared/www")),
        ("index_csv", text("index.html,index.htm")),
        ("enabled", ConfValue::Bool(true)),
    ] {
        let _ = client.set(System, &format!("{base}/{key}"), value);
    }
}

fn split_csv(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    for item in value.split(',') {
        let item = item.trim();
        if !item.is_empty() {
            out.push(String::from(item));
        }
    }
    out
}

fn conf_string(client: &mut ConfClient, path: &str) -> Option<String> {
    match client.get(RegistryScope::System, path).ok()?.value {
        Some(ConfValue::String(value)) => Some(value),
        Some(ConfValue::ExternalRef(value)) => Some(value),
        _ => None,
    }
}

fn conf_bool(client: &mut ConfClient, path: &str) -> Option<bool> {
    match client.get(RegistryScope::System, path).ok()?.value {
        Some(ConfValue::Bool(value)) => Some(value),
        _ => None,
    }
}

fn conf_u16(client: &mut ConfClient, path: &str) -> Option<u16> {
    match client.get(RegistryScope::System, path).ok()?.value {
        Some(ConfValue::Int(value)) if (0..=u16::MAX as i64).contains(&value) => Some(value as u16),
        _ => None,
    }
}

pub fn parse_global_config() -> GlobalConfig {
    let mut cfg = GlobalConfig {
        default_index: vec![String::from("index.html"), String::from("index.htm")],
        log: true,
    };

    register_manifest();
    if let Ok(mut client) = ConfClient::connect("httpd") {
        if let Some(value) = conf_string(&mut client, "services/httpd/config/default_index_csv") {
            let parsed = split_csv(&value);
            if !parsed.is_empty() {
                cfg.default_index = parsed;
            }
        }
        if let Some(value) = conf_bool(&mut client, "services/httpd/config/log") {
            cfg.log = value;
        }
    }
    cfg
}

fn parse_rewrite_rule(line: &str) -> Option<RewriteRule> {
    // Format: "rewrite=/pattern /target"
    let val = line.strip_prefix("rewrite=")?;
    let val = val.trim();

    // Split on first space
    let space = val.find(' ')?;
    let pattern = val[..space].trim();
    let target = val[space + 1..].trim();
    if pattern.is_empty() || target.is_empty() {
        return None;
    }

    let is_prefix = pattern.ends_with("/*");
    let pattern_str = if is_prefix {
        String::from(&pattern[..pattern.len() - 2])
    } else {
        String::from(pattern)
    };
    let target_str = if is_prefix && target.ends_with("/*") {
        String::from(&target[..target.len() - 2])
    } else {
        String::from(target)
    };

    Some(RewriteRule {
        pattern: pattern_str,
        target: target_str,
        is_prefix,
    })
}

fn parse_site_config(content: &str, default_index: &[String]) -> Option<SiteConfig> {
    let mut site = SiteConfig {
        name: String::new(),
        port: 80,
        root: String::new(),
        index_files: Vec::new(),
        enabled: true,
        rewrites: Vec::new(),
    };

    for line in content.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(val) = line.strip_prefix("name=") {
            site.name = String::from(val.trim());
        } else if let Some(val) = line.strip_prefix("port=") {
            site.port = parse_u16(val.trim()).unwrap_or(80);
        } else if let Some(val) = line.strip_prefix("root=") {
            site.root = String::from(val.trim());
        } else if let Some(val) = line.strip_prefix("index=") {
            site.index_files.clear();
            for item in val.split(',') {
                let item = item.trim();
                if !item.is_empty() {
                    site.index_files.push(String::from(item));
                }
            }
        } else if let Some(val) = line.strip_prefix("enabled=") {
            site.enabled = val.trim() == "true";
        } else if line.starts_with("rewrite=") {
            if let Some(rule) = parse_rewrite_rule(line) {
                site.rewrites.push(rule);
            }
        }
    }

    if site.name.is_empty() || site.root.is_empty() {
        return None;
    }

    if site.index_files.is_empty() {
        site.index_files = default_index.to_vec();
    }

    Some(site)
}

fn load_site_from_registry(
    client: &mut ConfClient,
    site_key: &str,
    default_index: &[String],
) -> Option<SiteConfig> {
    let base = format!("services/httpd/sites/{}", site_key);
    let name = conf_string(client, &format!("{}/name", base))?;
    let root = conf_string(client, &format!("{}/root", base))?;
    let port = conf_u16(client, &format!("{}/port", base)).unwrap_or(80);
    let enabled = conf_bool(client, &format!("{}/enabled", base)).unwrap_or(true);
    let mut index_files = conf_string(client, &format!("{}/index_csv", base))
        .map(|value| split_csv(&value))
        .unwrap_or_default();
    if index_files.is_empty() {
        index_files = default_index.to_vec();
    }

    let rewrites = conf_string(client, &format!("{}/rewrites_blob", base))
        .map(|value| {
            let mut items = Vec::new();
            for line in value.split('\n') {
                if let Some(rule) = parse_rewrite_rule(line.trim()) {
                    items.push(rule);
                }
            }
            items
        })
        .unwrap_or_default();

    Some(SiteConfig {
        name,
        port,
        root,
        index_files,
        enabled,
        rewrites,
    })
}

pub fn load_all_sites(default_index: &[String]) -> Vec<SiteConfig> {
    let mut sites = Vec::new();
    register_manifest();
    let Ok(mut client) = ConfClient::connect("httpd") else {
        return sites;
    };
    first_site(&mut client);
    let Ok(items) = client.list(RegistryScope::System, SITES) else {
        return sites;
    };

    let mut site_keys = Vec::new();
    for item in &items {
        if item.kind != NodeKind::Directory {
            continue;
        }
        let Some(rest) = item.path.strip_prefix("services/httpd/sites/") else {
            continue;
        };
        if rest.is_empty() || rest.contains('/') {
            continue;
        }
        if !site_keys.iter().any(|entry: &String| entry == rest) {
            site_keys.push(String::from(rest));
        }
    }

    for site_key in &site_keys {
        if let Some(site) = load_site_from_registry(&mut client, site_key, default_index) {
            if site.enabled {
                sites.push(site);
            }
        }
    }
    sites
}

fn parse_u16(s: &str) -> Option<u16> {
    let mut val: u32 = 0;
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    for b in s.bytes() {
        if b < b'0' || b > b'9' {
            return None;
        }
        val = val * 10 + (b - b'0') as u32;
        if val > 65535 {
            return None;
        }
    }
    Some(val as u16)
}
