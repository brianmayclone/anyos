//! Native assistant profiles. Only non-secret preferences are persistent.
//! The application chooses when to submit a prompt. There is no implicit
//! tool access, network fallback or interpretation of returned code.
#![no_std]
extern crate alloc;
#[cfg(feature = "host")]
extern crate std;
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::json::Value;
use libmcp::{int, object, parse, string};
use zeroize::Zeroizing;
mod transport;
pub use transport::check;
#[cfg(not(feature = "host"))]
mod system;
#[cfg(not(feature = "host"))]
pub use system::*;

pub type Result<T> = core::result::Result<T, &'static str>;
pub const DEMO: &str = "/System/Library/Models/stories260K.gguf";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Native,
    Local,
    OpenAI,
    Claude,
}
impl Provider {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "native" => Ok(Self::Native),
            "local" => Ok(Self::Local),
            "openai" => Ok(Self::OpenAI),
            "claude" => Ok(Self::Claude),
            _ => Err("Choose native, local, openai or claude"),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Local => "local",
            Self::OpenAI => "openai",
            Self::Claude => "claude",
        }
    }
    pub fn cloud_host(self) -> Option<&'static str> {
        match self {
            Self::OpenAI => Some("api.openai.com"),
            Self::Claude => Some("api.anthropic.com"),
            _ => None,
        }
    }
    pub fn variable(self) -> Option<&'static str> {
        match self {
            Self::OpenAI => Some("OPENAI_API_KEY"),
            Self::Claude => Some("ANTHROPIC_API_KEY"),
            _ => None,
        }
    }
    pub fn session_key(self) -> Zeroizing<String> {
        let mut buf = Zeroizing::new([0u8; 512]);
        let Some(var) = self.variable() else {
            return Zeroizing::new(String::new());
        };
        let n = anyos_std::env::get(var, &mut buf[..]) as usize;
        let key = buf
            .get(..n)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or("");
        Zeroizing::new(String::from(key))
    }
}

#[derive(Clone)]
pub struct Profile {
    pub provider: Provider,
    pub model: String,
    pub port: u16,
    pub suggestions: bool,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            provider: Provider::Native,
            model: DEMO.into(),
            port: 11434,
            suggestions: false,
        }
    }
}
impl Profile {
    pub fn new(provider: Provider, model: &str, port: u16, suggestions: bool) -> Result<Self> {
        if model.is_empty() || model.len() > 224 || model.chars().any(|c| c.is_control()) {
            return Err("Invalid model name");
        }
        if provider == Provider::Native
            && (!model.starts_with('/')
                || !model.ends_with(".gguf")
                || model.split('/').any(|p| p == ".."))
        {
            return Err("Enter the full path of a GGUF file");
        }
        if provider == Provider::Local && port == 0 {
            return Err("Invalid local port");
        }
        Ok(Self {
            provider,
            model: model.into(),
            port,
            suggestions: suggestions && !(provider == Provider::Native && model == DEMO),
        })
    }
    pub fn encode(&self) -> String {
        object([
            ("provider", string(self.provider.name())),
            ("model", string(&self.model)),
            ("port", int(self.port as i64)),
            ("driver_suggestions", Value::Bool(self.suggestions)),
        ])
        .to_json_string()
    }
    pub fn decode(s: &str) -> Result<Self> {
        let v = parse(s).ok_or("Invalid assistant settings")?;
        Self::new(
            Provider::parse(v["provider"].as_str().unwrap_or(""))?,
            v["model"].as_str().unwrap_or(""),
            v["port"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .ok_or("Invalid port")?,
            v["driver_suggestions"].as_bool().unwrap_or(false),
        )
    }
    fn body(&self, prompt: &str, tokens: usize) -> String {
        let mut b = object([("model", string(&self.model))]);
        let messages = Value::Array(vec![object([
            ("role", string("user")),
            ("content", string(prompt)),
        ])]);
        if self.provider == Provider::OpenAI {
            b.set("input", messages);
            b.set("store", Value::Bool(false));
            b.set("max_output_tokens", int(tokens as i64));
        } else {
            b.set("messages", messages);
            b.set("max_tokens", int(tokens as i64));
            if self.provider == Provider::Local {
                b.set("stream", Value::Bool(false))
            }
        }
        b.to_json_string()
    }
    pub fn ask(&self, key: &str, prompt: &str, tokens: usize) -> Result<String> {
        if prompt.trim().is_empty() || prompt.len() > 32768 || !(1..=4096).contains(&tokens) {
            return Err("Invalid prompt or token budget");
        }
        if self.provider == Provider::Native {
            #[cfg(all(feature = "inference", not(feature = "host")))]
            {
                let data = load_model(&self.model)?;
                let mut model = libinfer::Model::from_gguf(&data)?;
                let (s, _) = model.respond_up_to(
                    prompt,
                    if self.model == DEMO {
                        tokens.min(64)
                    } else {
                        tokens
                    },
                )?;
                return clean(&s);
            }
            #[cfg(not(all(feature = "inference", not(feature = "host"))))]
            return Err("Native inference not linked");
        }
        self.send_json(key, &self.body(prompt, tokens))
    }
    /// For applications with an existing chat history or a system message.
    pub fn send_json(&self, key: &str, body: &str) -> Result<String> {
        if self.provider.cloud_host().is_some()
            && (key.is_empty() || key.len() > 512 || !key.bytes().all(|b| b.is_ascii_graphic()))
        {
            return Err("A valid session API key is required");
        }
        if body.len() > 1024 * 1024 {
            return Err("Request too large");
        }
        let response = transport::post(self, key, body)?;
        answer(self.provider, &response)
    }
}
fn clean(text: &str) -> Result<String> {
    let s: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    if s.trim().is_empty() {
        return Err("Empty response");
    }
    Ok(s)
}
fn answer(provider: Provider, body: &str) -> Result<String> {
    let v = parse(body).ok_or("Invalid inference response")?;
    let mut parts = Vec::new();
    let mut add = |arr: &Value, kind: &str| {
        if let Some(items) = arr.as_array() {
            for item in items {
                if item["type"].as_str() == Some(kind) {
                    if let Some(text) = item["text"].as_str() {
                        parts.push(String::from(text))
                    }
                }
            }
        }
    };
    match provider {
        Provider::OpenAI => {
            if let Some(text) = v["output_text"].as_str() {
                return clean(text);
            }
            if let Some(items) = v["output"].as_array() {
                for item in items {
                    add(&item["content"], "output_text")
                }
            }
        }
        Provider::Claude => {
            add(&v["content"], "text");
            if parts.is_empty() {
                match v["stop_reason"].as_str() {
                    Some("refusal") => return Err("The model declined to answer."),
                    Some("max_tokens") => {
                        return Err("The answer was too long. Raise Max Tokens in the settings.")
                    }
                    _ => {}
                }
            }
        }
        Provider::Local => {
            return clean(v["choices"][0]["message"]["content"].as_str().unwrap_or(""))
        }
        Provider::Native => return Err("Unexpected network response"),
    }
    clean(&parts.join("\n"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device(pub [u8; 8]);
impl Device {
    /// Constrain a small local model to a pure expression. It must not
    /// generate ABI declarations, entry points or hardware accesses.
    pub fn identity_prompt(&self) -> String {
        let [a, b, c, d, ..] = self.0;
        format!("Write only one Rust expression on one line. No backticks, no explanation. Variables vendor_id and device_id are u16. Test vendor_id equals 0x{b:02x}{a:02x} and device_id equals 0x{d:02x}{c:02x} with == and &&. Keep the four digit hexadecimal literals.")
    }

    pub fn identity_document(&self, proposal: &str) -> Result<String> {
        let [a, b, c, d, ..] = self.0;
        let vendor = format!("vendor_id == 0x{b:02x}{a:02x}");
        let device = format!("device_id == 0x{d:02x}{c:02x}");
        let expression = proposal.trim();
        if expression != format!("{vendor} && {device}")
            && expression != format!("({vendor}) && ({device})")
        {
            return Err("Local model did not return the exact PCI identity check");
        }
        Ok(format!("REVIEW ONLY - {}\nNo driver installed. Device behavior requires verified documentation.\n\nInfo.conf (proposal)\nmatch={}\n\nRust identity check\nfn matches_device(vendor_id: u16, device_id: u16) -> bool {{\n    {expression}\n}}\n", self.description(), self.id()))
    }

    pub fn id(&self) -> String {
        let [a, b, c, d, ..] = self.0;
        format!("{b:02x}{a:02x}:{d:02x}{c:02x}")
    }
    pub fn description(&self) -> String {
        let [_, _, _, _, class, sub, interface, revision] = self.0;
        format!(
            "PCI {} class {class:02x}:{sub:02x} interface {interface:02x} revision {revision:02x}",
            self.id()
        )
    }
    pub fn prompt(&self) -> String {
        format!("Draft a review-only Rust no_std external driver for anyOS x86_64, KDRV ABI 1, {}. \
Return Rust source, starting with // and include extern \"C\" fn init(api: *const KernelDriverApi, pci: *const PciDeviceC) -> i32. \
PciDeviceC contains vendor_id and device_id (u16), class_code, subclass, prog_if and revision_id (u8). \
Validate IDs and API version. Only implement read-only identification. Do not invent hardware registers, write to hardware, enable DMA, or claim success. \
Return an error until device documentation is verified. List the missing datasheet and tests in comments.",self.description())
    }
    pub fn document(&self, proposal: &str) -> Result<String> {
        if !proposal.contains("fn init(")
            || !proposal.contains("PciDeviceC")
            || !proposal.contains("KernelDriverApi")
        {
            return Err("Model returned no KDRV draft. Choose a coding model");
        }
        Ok(format!("UNVERIFIED DRIVER DRAFT • {}\nReview against the datasheet before any build. No driver installed.\n\nInfo.conf (proposal)\nexec=driver.kdrv\ntype=unknown\nmatch={}\n\nRust source (untrusted model output)\n{}\n",self.description(),self.id(),clean(proposal)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_check_must_only_accept_the_requested_pci_pair() {
        let dev = Device([0x36, 0x1b, 5, 0, 0, 255, 0, 0]);
        let ok = "(vendor_id == 0x1b36) && (device_id == 0x0005)";
        assert!(dev.identity_document(ok).unwrap().contains("match=1b36:0005"));
        assert!(dev.identity_document(&ok.replace("0005", "0006")).is_err());
        assert!(dev.identity_document(&ok.replace("&&", "||")).is_err());
        assert!(dev.identity_document(&format!("{ok}\n// other code")).is_err());
        assert!(dev.identity_document("true").is_err());
    }
    #[test]
    fn separate_protocols() {
        for p in [Provider::OpenAI, Provider::Claude, Provider::Local] {
            let profile = Profile::new(p, "test", 11434, true).unwrap();
            let b = parse(&profile.body("hi \"\n", 100)).unwrap();
            if p == Provider::OpenAI {
                assert_eq!(b["store"].as_bool(), Some(false));
                assert_eq!(b["input"][0]["content"].as_str(), Some("hi \"\n"));
            } else {
                assert_eq!(b["messages"][0]["content"].as_str(), Some("hi \"\n"));
                assert_eq!(b["max_tokens"].as_i64(), Some(100))
            }
            assert_eq!(Profile::decode(&profile.encode()).unwrap().provider, p);
        }
        assert_eq!(
            answer(
                Provider::OpenAI,
                r#"{"output":[{"content":[{"type":"output_text","text":"hallo"}]}]}"#
            )
            .unwrap(),
            "hallo"
        );
        assert_eq!(
            answer(
                Provider::Claude,
                r#"{"content":[{"type":"thinking","text":"skip"},{"type":"text","text":"ja"}]}"#
            )
            .unwrap(),
            "ja"
        );
        assert_eq!(
            answer(
                Provider::Local,
                r#"{"choices":[{"message":{"content":"yes"}}]}"#
            )
            .unwrap(),
            "yes"
        );
        assert!(answer(Provider::Claude, r#"{"error":{"text":"bad"}}"#).is_err());
        assert_eq!(
            answer(Provider::Claude, r#"{"content":[],"stop_reason":"refusal"}"#),
            Err("The model declined to answer.")
        );
    }
    #[test]
    fn protected_profile() {
        assert!(
            !Profile::new(Provider::Native, DEMO, 1, true)
                .unwrap()
                .suggestions
        );
        assert!(Profile::new(Provider::Native, "/foo/../path.gguf", 1, true).is_err());
        let p = Profile::new(Provider::Claude, "test", 11434, true).unwrap();
        assert!(p.ask("key\r\nheader", "test", 1).is_err());
        assert!(!p.encode().contains("key"));
        let d = Device([0x36, 0x1b, 5, 0, 0xff, 0, 0, 3]);
        assert_eq!(d.id(), "1b36:0005");
        assert!(d.document("No results").is_err());
        assert!(d
            .document("fn init(api:*const KernelDriverApi,pci:*const PciDeviceC)")
            .unwrap()
            .contains("match=1b36:0005"));
    }
}
