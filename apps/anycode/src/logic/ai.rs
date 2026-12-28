use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::{Number, Value};
use libconf_schema::{
    default_bool, default_int, default_string, manifest, RegistryScope, ServiceSchema,
};

// ════════════════════════════════════════════════════════════════
//  AI Assistant — Vibe Coding Backend
//
//  Supports: OpenAI API (GPT-4, Codex) and Anthropic API (Claude)
//  Features: Chat, code generation, explain, refactor, fix
// ════════════════════════════════════════════════════════════════

/// Which AI provider to use.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum AiProvider {
    OpenAI,    // OpenAI Responses API
    Anthropic, // api.anthropic.com
}

impl AiProvider {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::OpenAI => "OpenAI",
            Self::Anthropic => "Claude",
        }
    }

    /// What can be chosen, the default first.
    pub fn models(&self) -> &'static [&'static str] {
        match self {
            Self::OpenAI => &["gpt-5.3-codex", "gpt-5.4", "gpt-5.4-mini", "gpt-4o"],
            Self::Anthropic => &["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"],
        }
    }

    pub fn default_model(&self) -> &'static str {
        self.models()[0]
    }

    pub fn api_url(&self) -> &'static str {
        match self {
            Self::OpenAI => "https://api.openai.com/v1/responses",
            Self::Anthropic => "https://api.anthropic.com/v1/messages",
        }
    }
}

/// A single message in the conversation.
#[derive(Clone, Debug)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub content: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MessageRole {
    System,
    User,
    Assistant,
}

impl MessageRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// AI action types for code operations.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CodeAction {
    Explain,
    Refactor,
    Fix,
    ExplainDiagnostic,
    SuggestFix,
    AgentTask,
    Generate,
    Review,
    Document,
    Test,
    Optimize,
}

impl CodeAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Explain => "Explain Code",
            Self::Refactor => "Refactor Code",
            Self::Fix => "Fix Code",
            Self::ExplainDiagnostic => "Explain Diagnostic",
            Self::SuggestFix => "Suggest Fix",
            Self::AgentTask => "Agent Task",
            Self::Generate => "Generate Code",
            Self::Review => "Review Code",
            Self::Document => "Add Documentation",
            Self::Test => "Generate Tests",
            Self::Optimize => "Optimize Code",
        }
    }

    pub fn system_prompt(&self) -> &'static str {
        match self {
            Self::Explain => "You are a code explainer. Explain the given code clearly and concisely. Describe what it does, how it works, and any important details.",
            Self::Refactor => "You are a code refactoring expert. Refactor the given code to be cleaner, more readable, and more maintainable. Keep the same functionality. Return only the refactored code.",
            Self::Fix => "You are a debugging expert. Find and fix bugs in the given code. Explain what was wrong and return the corrected code.",
            Self::ExplainDiagnostic => "You are Codex inside anyOS Studio. Explain the Rust compiler or anyrc diagnostic clearly, tie it to the selected code, and suggest the smallest safe fix. Do not invent APIs.",
            Self::SuggestFix => "You are Codex inside anyOS Studio. Propose a minimal Rust patch for the selected diagnostic. Return a concise explanation and a unified diff. Do not claim the patch was applied.",
            Self::Generate => "You are a code generator. Generate clean, well-structured code based on the user's request. Use best practices and add brief comments.",
            Self::Review => "You are a code reviewer. Review the given code for bugs, security issues, performance problems, and style issues. Be specific and actionable.",
            Self::Document => "You are a documentation writer. Add clear, helpful documentation comments to the given code. Use the appropriate comment style for the language.",
            Self::Test => "You are a test writer. Generate comprehensive unit tests for the given code. Cover edge cases and common scenarios.",
            Self::Optimize => "You are a performance expert. Optimize the given code for better performance while maintaining readability. Explain the optimizations.",
            Self::AgentTask => "You are Codex inside anyOS Studio. Plan and propose bounded workspace changes for the requested Rust task. Return a patch preview and tests to run. Never say files were changed.",
        }
    }
}

// ════════════════════════════════════════════════════════════════
//  AI Configuration
// ════════════════════════════════════════════════════════════════

const AI_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_string("config/provider", "openai"),
    default_string("config/api_key", ""),
    default_string("config/model", "gpt-5.3-codex"),
    default_int("config/max_tokens", 16000),
    default_string("config/endpoint", ""),
    default_string("config/reasoning_effort", "medium"),
    default_bool("config/privacy_mode", true),
    default_bool("config/require_patch_review", true),
];
const API_KEY_SECRET: &str = "ai/api-key";
const KEYRING_MARKER: &str = "keyring:v1";
const AI_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const AI_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "apps/anycode_ai",
    RegistryScope::User,
    1,
    &["config"],
    AI_DEFAULTS,
    AI_MIGRATIONS,
);

const AI_SYSTEM_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_string("config/provider", "openai"),
    default_string("config/model", "gpt-5.3-codex"),
    default_string("config/endpoint", "https://api.openai.com/v1/responses"),
    default_bool("config/allow_user_model_override", true),
    default_bool("config/allow_network_ai", true),
];
const AI_SYSTEM_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "apps/anycode_ai",
    RegistryScope::System,
    1,
    &["config"],
    AI_SYSTEM_DEFAULTS,
    &[],
);

fn ai_schema() -> ServiceSchema<'static> {
    ServiceSchema::new("anycode", &AI_MANIFEST)
}

fn ai_system_schema() -> ServiceSchema<'static> {
    ServiceSchema::new("anycode", &AI_SYSTEM_MANIFEST)
}

pub struct AiConfig {
    pub provider: AiProvider,
    pub api_key: String,
    pub model: String,
    pub max_tokens: u32,
    pub reasoning_effort: String,
    pub privacy_mode: bool,
    pub require_patch_review: bool,
    /// Custom API endpoint (for self-hosted / proxy)
    pub custom_endpoint: String,
    /// The keyring has a key but could not tell it. Saving must not remove it.
    pub key_unreadable: bool,
}

pub struct AiCodeContext<'a> {
    pub action: CodeAction,
    pub code: &'a str,
    pub language: &'a str,
    pub file_path: &'a str,
    pub diagnostics: &'a str,
    pub symbols: &'a str,
    pub project: &'a str,
}

impl AiConfig {
    pub fn load() -> Self {
        let _ = ai_schema().register();
        let _ = ai_system_schema().register();
        if let Some(cfg) = load_from_confd() {
            return cfg;
        }
        Self::defaults()
    }

    pub fn defaults() -> Self {
        Self {
            provider: AiProvider::OpenAI,
            api_key: String::new(),
            model: String::from("gpt-5.3-codex"),
            // Thinking counts too.
            max_tokens: 16000,
            reasoning_effort: String::from("medium"),
            privacy_mode: true,
            require_patch_review: true,
            custom_endpoint: String::new(),
            key_unreadable: false,
        }
    }

    pub fn save(&self) {
        let provider_str = match self.provider {
            AiProvider::OpenAI => "openai",
            AiProvider::Anthropic => "anthropic",
        };
        let _ = ai_schema().register();
        let _ = ai_schema().write_string("config/provider", provider_str);
        if self.api_key.is_empty() && self.key_unreadable {
            // Nobody asked to remove it.
        } else if self.api_key.is_empty() {
            let removed = libkeyring::Keyring::connect().and_then(|mut keyring| keyring.delete(API_KEY_SECRET));
            if removed.is_ok() {
                let _ = ai_schema().write_string("config/api_key", "");
            } else {
                libanyui_client::show_notification("anyOS Studio", anyos_std::i18n::t("The saved key could not be removed. Try again."), None, 6000);
            }
        } else if let Ok(mut keyring) = libkeyring::Keyring::connect() {
            if keyring.store(API_KEY_SECRET, self.api_key.as_bytes()).is_ok()
                && keyring.load(API_KEY_SECRET).ok().as_deref() == Some(self.api_key.as_bytes())
            {
                let _ = ai_schema().write_string("config/api_key", KEYRING_MARKER);
            }
        }
        let _ = ai_schema().write_string("config/model", &self.model);
        let _ = ai_schema().write_i64("config/max_tokens", self.max_tokens as i64);
        let _ = ai_schema().write_string("config/endpoint", &self.custom_endpoint);
        let _ = ai_schema().write_string("config/reasoning_effort", &self.reasoning_effort);
        let _ = ai_schema().write_bool("config/privacy_mode", self.privacy_mode);
        let _ = ai_schema().write_bool("config/require_patch_review", self.require_patch_review);
    }

    pub fn is_configured(&self) -> bool {
        !self.api_key.is_empty()
    }

    pub fn api_url(&self) -> &str {
        if !self.custom_endpoint.is_empty() {
            &self.custom_endpoint
        } else {
            self.provider.api_url()
        }
    }
}

fn load_from_confd() -> Option<AiConfig> {
    let provider = match ai_schema()
        .read_string("config/provider")
        .or_else(|| ai_system_schema().read_string("config/provider"))?
        .as_str()
    {
        "anthropic" | "claude" => AiProvider::Anthropic,
        _ => AiProvider::OpenAI,
    };
    let model = ai_schema()
        .read_string("config/model")
        .or_else(|| ai_system_schema().read_string("config/model"))
        // These two are no longer served.
        .filter(|v| !v.is_empty() && !matches!(v.as_str(), "claude-sonnet-4-20250514" | "claude-opus-4-20250514"))
        .unwrap_or_else(|| String::from(provider.default_model()));
    let max_tokens = ai_schema()
        .read_i64("config/max_tokens")
        .unwrap_or(16000)
        .max(0) as u32;
    let stored_key = ai_schema().read_string("config/api_key").unwrap_or_default();
    let mut key_unreadable = false;
    let api_key = if stored_key == KEYRING_MARKER {
        let found = libkeyring::Keyring::connect().and_then(|mut keyring| keyring.load(API_KEY_SECRET));
        key_unreadable = found.as_ref().is_err_and(|error| !matches!(error, libkeyring::Error::NotFound | libkeyring::Error::Damaged));
        found.ok().and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default()
    } else if !stored_key.is_empty() {
        if let Ok(mut keyring) = libkeyring::Keyring::connect() {
            if keyring.store(API_KEY_SECRET, stored_key.as_bytes()).is_ok()
                && keyring.load(API_KEY_SECRET).ok().as_deref() == Some(stored_key.as_bytes())
            { let _ = ai_schema().write_string("config/api_key", KEYRING_MARKER); }
        }
        stored_key
    } else { String::new() };
    Some(AiConfig {
        provider,
        api_key,
        key_unreadable,
        model,
        max_tokens,
        reasoning_effort: ai_schema()
            .read_string("config/reasoning_effort")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| String::from("medium")),
        privacy_mode: ai_schema().read_bool("config/privacy_mode").unwrap_or(true),
        require_patch_review: ai_schema()
            .read_bool("config/require_patch_review")
            .unwrap_or(true),
        custom_endpoint: ai_schema()
            .read_string("config/endpoint")
            .or_else(|| ai_system_schema().read_string("config/endpoint"))
            .unwrap_or_default(),
    })
}

// ════════════════════════════════════════════════════════════════
//  AI Client — sends requests to the API
// ════════════════════════════════════════════════════════════════

pub struct AiClient {
    config: AiConfig,
    /// The settings are read when somebody needs them.
    loaded: bool,
    pub history: Vec<ChatMessage>,
    pub is_requesting: bool,
}

impl AiClient {
    pub fn new() -> Self {
        Self {
            config: AiConfig::defaults(),
            loaded: false,
            history: Vec::new(),
            is_requesting: false,
        }
    }

    /// With settings that are not stored yet.
    pub fn with(config: AiConfig) -> Self {
        Self { config, loaded: true, ..Self::new() }
    }

    pub fn config(&mut self) -> &AiConfig {
        if !core::mem::replace(&mut self.loaded, true) {
            self.config = AiConfig::load();
        }
        &self.config
    }

    /// The settings have changed.
    pub fn reload(&mut self) {
        self.loaded = false;
    }

    /// Clear conversation history.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Send a chat message and get a response.
    /// This is blocking — call from a timer-polled background process.
    pub fn chat(&mut self, user_message: &str) -> Result<String, String> {
        if !self.config().is_configured() {
            return Err(String::from(
                "API key not configured. Open Settings > AI to set your API key.",
            ));
        }

        // Add user message to history
        self.history.push(ChatMessage {
            role: MessageRole::User,
            content: String::from(user_message),
        });

        // Build and send request
        let result = match self.config.provider {
            AiProvider::OpenAI => self.send_openai_request(None),
            AiProvider::Anthropic => self.send_anthropic_request(None),
        };

        match result {
            Ok(response) => {
                self.history.push(ChatMessage {
                    role: MessageRole::Assistant,
                    content: response.clone(),
                });
                Ok(response)
            }
            Err(e) => Err(e),
        }
    }

    /// Send a code action request with context.
    pub fn code_action(
        &mut self,
        action: CodeAction,
        code: &str,
        language: &str,
    ) -> Result<String, String> {
        self.code_action_with_context(AiCodeContext {
            action,
            code,
            language,
            file_path: "",
            diagnostics: "",
            symbols: "",
            project: "",
        })
    }

    pub fn code_action_with_context(
        &mut self,
        context: AiCodeContext<'_>,
    ) -> Result<String, String> {
        if !self.config().is_configured() {
            return Err(String::from("API key not configured."));
        }

        let user_msg = build_code_action_prompt(&context, self.config.privacy_mode);

        let system = context.action.system_prompt();

        // Temporary history for this action
        let saved_history = core::mem::take(&mut self.history);

        self.history.push(ChatMessage {
            role: MessageRole::User,
            content: user_msg,
        });

        let result = match self.config.provider {
            AiProvider::OpenAI => self.send_openai_request(Some(system)),
            AiProvider::Anthropic => self.send_anthropic_request(Some(system)),
        };

        // Restore history
        self.history = saved_history;

        result
    }

    // ── OpenAI API ─────────────────────────────────────────────

    fn send_openai_request(&self, system_override: Option<&str>) -> Result<String, String> {
        let body = self.build_openai_body(system_override);
        if self.config.api_url() == self.config.provider.api_url() {
            let client = libai::Profile::new(libai::Provider::OpenAI, &self.config.model, 443, false)
                .map_err(String::from)?;
            return client.send_json(&self.config.api_key, &body).map_err(|e| String::from(anyos_std::i18n::t(e)));
        }
        let headers = format!("Authorization: Bearer {}\r\n", self.config.api_key);

        if !libhttp_client::init() {
            return Err(String::from("The network library is missing."));
        }
        let response = libhttp_client::post_with_headers(
            self.config.api_url(),
            body.as_bytes(),
            "application/json",
            &headers,
        )
        .ok_or_else(|| {
            let err = libhttp_client::last_error();
            let status = libhttp_client::last_status();
            format!("HTTP error: status={}, error={}", status, err)
        })?;

        let status = libhttp_client::last_status();
        let resp_str = core::str::from_utf8(&response)
            .map_err(|_| String::from("Invalid UTF-8 in response"))?;

        if status != 200 {
            return Err(format!(
                "API error ({}): {}",
                status,
                truncate(resp_str, 200)
            ));
        }

        // Parse OpenAI response
        let val =
            Value::parse(resp_str).map_err(|_| String::from("Failed to parse API response"))?;

        // Responses API: prefer output_text, then output[].content[].text.
        if let Some(text) = val["output_text"].as_str() {
            return Ok(String::from(text));
        }
        if let Some(output) = val["output"].as_array() {
            let mut combined = String::new();
            for item in output {
                if let Some(content) = item["content"].as_array() {
                    for part in content {
                        if let Some(text) = part["text"].as_str() {
                            if !combined.is_empty() {
                                combined.push('\n');
                            }
                            combined.push_str(text);
                        }
                    }
                }
            }
            if !combined.is_empty() {
                return Ok(combined);
            }
        }

        // Legacy Chat Completions compatibility for custom endpoints.
        if let Some(choices) = val["choices"].as_array() {
            if let Some(first) = choices.first() {
                if let Some(content) = first["message"]["content"].as_str() {
                    return Ok(String::from(content));
                }
            }
        }

        // Check for error message
        if let Some(err_msg) = val["error"]["message"].as_str() {
            return Err(format!("API: {}", err_msg));
        }

        Err(String::from("Unexpected API response format"))
    }

    fn build_openai_body(&self, system_override: Option<&str>) -> String {
        let mut input = Value::new_array();

        // System message
        let system_content = system_override.unwrap_or(
            "You are an expert programming assistant integrated into anyOS Studio. \
             Help the user with coding tasks. Be concise and provide code when appropriate. \
             Use markdown code blocks with language tags for code.",
        );
        let mut sys_msg = Value::new_object();
        sys_msg.set("role", Value::String(String::from("system")));
        sys_msg.set("content", Value::String(String::from(system_content)));
        input.push(sys_msg);

        // Conversation history
        for msg in &self.history {
            let mut m = Value::new_object();
            m.set("role", Value::String(String::from(msg.role.as_str())));
            m.set("content", Value::String(msg.content.clone()));
            input.push(m);
        }

        let mut body = Value::new_object();
        body.set("model", Value::String(self.config.model.clone()));
        body.set("input", input);
        body.set(
            "max_output_tokens",
            Value::Number(Number::Int(self.config.max_tokens as i64)),
        );
        if !self.config.reasoning_effort.is_empty() {
            let mut reasoning = Value::new_object();
            reasoning.set(
                "effort",
                Value::String(self.config.reasoning_effort.clone()),
            );
            body.set("reasoning", reasoning);
        }

        body.to_json_string()
    }

    // ── Anthropic API ──────────────────────────────────────────

    fn send_anthropic_request(&self, system_override: Option<&str>) -> Result<String, String> {
        let body = self.build_anthropic_body(system_override);
        if self.config.api_url() == self.config.provider.api_url() {
            let client = libai::Profile::new(libai::Provider::Claude, &self.config.model, 443, false)
                .map_err(String::from)?;
            return client.send_json(&self.config.api_key, &body).map_err(|e| String::from(anyos_std::i18n::t(e)));
        }
        let headers = format!(
            "x-api-key: {}\r\nanthropic-version: 2023-06-01\r\n",
            self.config.api_key
        );

        if !libhttp_client::init() {
            return Err(String::from("The network library is missing."));
        }
        let response = libhttp_client::post_with_headers(
            self.config.api_url(),
            body.as_bytes(),
            "application/json",
            &headers,
        )
        .ok_or_else(|| {
            let err = libhttp_client::last_error();
            let status = libhttp_client::last_status();
            format!("HTTP error: status={}, error={}", status, err)
        })?;

        let status = libhttp_client::last_status();
        let resp_str = core::str::from_utf8(&response)
            .map_err(|_| String::from("Invalid UTF-8 in response"))?;

        if status != 200 {
            return Err(format!(
                "API error ({}): {}",
                status,
                truncate(resp_str, 200)
            ));
        }

        // Parse Anthropic response
        let val =
            Value::parse(resp_str).map_err(|_| String::from("Failed to parse API response"))?;

        // Blocks with thoughts may stand before the answer.
        if let Some(content) = val["content"].as_array() {
            let text: String = content.iter()
                .filter(|block| block["type"].as_str() == Some("text"))
                .filter_map(|block| block["text"].as_str())
                .collect();
            if !text.is_empty() {
                return Ok(text);
            }
        }
        match val["stop_reason"].as_str() {
            Some("refusal") => return Err(String::from(anyos_std::i18n::t("The model declined to answer."))),
            Some("max_tokens") => return Err(String::from(anyos_std::i18n::t("The answer was too long. Raise Max Tokens in the settings."))),
            _ => {}
        }

        // Check for error
        if let Some(err_msg) = val["error"]["message"].as_str() {
            return Err(format!("API: {}", err_msg));
        }

        Err(String::from("Unexpected API response format"))
    }

    fn build_anthropic_body(&self, system_override: Option<&str>) -> String {
        let system_content = system_override.unwrap_or(
            "You are an expert programming assistant integrated into anyOS Studio. \
             Help the user with coding tasks. Be concise and provide code when appropriate. \
             Use markdown code blocks with language tags for code.",
        );

        let mut messages = Value::new_array();
        for msg in &self.history {
            if msg.role == MessageRole::System {
                continue;
            }
            let mut m = Value::new_object();
            m.set("role", Value::String(String::from(msg.role.as_str())));
            m.set("content", Value::String(msg.content.clone()));
            messages.push(m);
        }

        let mut body = Value::new_object();
        body.set("model", Value::String(self.config.model.clone()));
        body.set(
            "max_tokens",
            Value::Number(Number::Int(self.config.max_tokens as i64)),
        );
        body.set("system", Value::String(String::from(system_content)));
        body.set("messages", messages);

        body.to_json_string()
    }
}

fn build_code_action_prompt(context: &AiCodeContext<'_>, privacy_mode: bool) -> String {
    let mut prompt = format!(
        "Language: {}\nFile: {}\nProject: {}\nPrivacy mode: {}\nPatch policy: propose changes only; do not claim changes were applied.\n",
        context.language,
        if context.file_path.is_empty() { "(unsaved)" } else { context.file_path },
        if context.project.is_empty() { "(unknown)" } else { context.project },
        if privacy_mode { "on" } else { "off" }
    );
    if !context.diagnostics.is_empty() {
        prompt.push_str("\nDiagnostics:\n");
        prompt.push_str(context.diagnostics);
        prompt.push('\n');
    }
    if !context.symbols.is_empty() {
        prompt.push_str("\nRelevant symbols:\n");
        prompt.push_str(context.symbols);
        prompt.push('\n');
    }
    prompt.push_str("\nCode:\n```");
    prompt.push_str(context.language);
    prompt.push('\n');
    prompt.push_str(context.code);
    prompt.push_str("\n```");
    prompt
}

fn truncate(s: &str, max: usize) -> &str {
    let end = s.char_indices().map(|(i, _)| i).take_while(|i| *i <= max).last().unwrap_or(0);
    if s.len() <= max { s } else { &s[..end] }
}
