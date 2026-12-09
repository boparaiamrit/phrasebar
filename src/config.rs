//! Persistent configuration, open GGUF model catalog, rephrase styles, portable mode,
//! and default Windows sign-in autostart for Phrasebar.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const INSTANCE_PORT: u16 = 24981;

fn default_true() -> bool {
    true
}

fn default_tap_ms() -> u64 {
    650
}

fn default_theme() -> String {
    "dark".into()
}

/// State-of-the-art open-weight GGUF models downloaded directly from Hugging Face (un-gated)
/// and executed 100% locally via Phrasebar's self-contained `llama.cpp` Vulkan/Metal/CPU engine.
///
/// Note on Qwen 4 vs Qwen 3.5 (Dec 2026): Alibaba's Qwen 4 family currently begins at `Qwen4-35B-A3B`
/// (33.5 GB 2-shard MoE), while `Qwen 3.5 · 4B` is Alibaba's newest state-of-the-art 4B dense model.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RewriteModel {
    /// Google DeepMind Gemma 4 E4B Instruct (Q4_K_M, ~4.64 GB): newest flagship on-device ~4.5B active Gemma 4.
    #[default]
    Gemma4E4b,
    /// Alibaba Qwen 3.5 4B (Q4_K_M, ~2.55 GB): newest 4B Qwen generation, fast & razor-sharp across 100+ languages.
    #[serde(alias = "qwen3-4b", alias = "qwen4-4b")]
    Qwen35_4b,
    /// Google DeepMind Gemma 4 E2B Instruct (Q4_K_M, ~2.89 GB): compact fast Gemma 4 for everyday laptop GPUs.
    Gemma4E2b,
    /// Alibaba Qwen 3.5 2B (Q4_K_M, ~1.19 GB): ultra-snappy 1.2 GB daily driver (~110 ms on GPU).
    #[serde(alias = "qwen25-1-5b", alias = "qwen3-1-7b", alias = "qwen25-3b")]
    Qwen35_2b,
    /// Alibaba Qwen 3.5 0.8B (Q4_K_M, ~508 MB): tiny instant model for CPU-only or low-VRAM laptops.
    #[serde(alias = "qwen3-0-6b")]
    Qwen35_0_8b,
    /// Google Gemma 3 4B Instruct (Q4_K_M, ~2.37 GB): lightweight 2.4 GB dense Gemma 4B for 4–6 GB VRAM GPUs.
    Gemma3_4b,
    /// Alibaba Qwen 3.5 9B (Q4_K_M, ~5.29 GB): frontier-grade nuance & tone restructuring for 8–16 GB+ GPUs.
    Qwen35_9b,
    /// Sarvam Translate 4B (Q4_K_M, ~2.37 GB): Indian English, Hinglish, Hindi, Punjabi & 22 Indic languages.
    SarvamTranslate4b,
}

impl RewriteModel {
    pub const ALL: [RewriteModel; 8] = [
        RewriteModel::Gemma4E4b,
        RewriteModel::Qwen35_4b,
        RewriteModel::Gemma4E2b,
        RewriteModel::Qwen35_2b,
        RewriteModel::Qwen35_0_8b,
        RewriteModel::Gemma3_4b,
        RewriteModel::Qwen35_9b,
        RewriteModel::SarvamTranslate4b,
    ];

    pub fn cli_slug(self) -> &'static str {
        match self {
            RewriteModel::Gemma4E4b => "gemma4-e4b",
            RewriteModel::Qwen35_4b => "qwen3.5-4b",
            RewriteModel::Gemma4E2b => "gemma4-e2b",
            RewriteModel::Qwen35_2b => "qwen3.5-2b",
            RewriteModel::Qwen35_0_8b => "qwen3.5-0.8b",
            RewriteModel::Gemma3_4b => "gemma3-4b",
            RewriteModel::Qwen35_9b => "qwen3.5-9b",
            RewriteModel::SarvamTranslate4b => "sarvam-4b",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gemma4-e4b" | "gemma4" | "gemma-4" | "gemma-4b" | "gemma4-4b" | "default" => {
                Some(Self::Gemma4E4b)
            }
            "qwen3.5-4b" | "qwen35-4b" | "qwen4-4b" | "qwen-4b" | "4b" => Some(Self::Qwen35_4b),
            "gemma4-e2b" | "gemma-4-e2b" | "e2b" => Some(Self::Gemma4E2b),
            "qwen3.5-2b" | "qwen35-2b" | "2b" => Some(Self::Qwen35_2b),
            "qwen3.5-0.8b" | "qwen35-0.8b" | "0.8b" | "tiny" => Some(Self::Qwen35_0_8b),
            "gemma3-4b" | "gemma-3-4b" => Some(Self::Gemma3_4b),
            "qwen3.5-9b" | "qwen35-9b" | "9b" => Some(Self::Qwen35_9b),
            "sarvam-4b" | "sarvam" | "sarvam-translate" => Some(Self::SarvamTranslate4b),
            _ => None,
        }
    }

    pub fn gguf_filename(self) -> &'static str {
        match self {
            RewriteModel::Gemma4E4b => "gemma-4-E4B-it-Q4_K_M.gguf",
            RewriteModel::Qwen35_4b => "Qwen3.5-4B-Q4_K_M.gguf",
            RewriteModel::Gemma4E2b => "gemma-4-E2B-it-Q4_K_M.gguf",
            RewriteModel::Qwen35_2b => "Qwen3.5-2B-Q4_K_M.gguf",
            RewriteModel::Qwen35_0_8b => "Qwen3.5-0.8B-Q4_K_M.gguf",
            RewriteModel::Gemma3_4b => "gemma-3-4b-it-Q4_K_M.gguf",
            RewriteModel::Qwen35_9b => "Qwen3.5-9B-Q4_K_M.gguf",
            RewriteModel::SarvamTranslate4b => "sarvam-translate.Q4_K_M.gguf",
        }
    }

    pub fn hf_download_url(self) -> &'static str {
        match self {
            RewriteModel::Gemma4E4b => {
                "https://huggingface.co/unsloth/gemma-4-E4B-it-GGUF/resolve/main/gemma-4-E4B-it-Q4_K_M.gguf"
            }
            RewriteModel::Qwen35_4b => {
                "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf"
            }
            RewriteModel::Gemma4E2b => {
                "https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/main/gemma-4-E2B-it-Q4_K_M.gguf"
            }
            RewriteModel::Qwen35_2b => {
                "https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/main/Qwen3.5-2B-Q4_K_M.gguf"
            }
            RewriteModel::Qwen35_0_8b => {
                "https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF/resolve/main/Qwen3.5-0.8B-Q4_K_M.gguf"
            }
            RewriteModel::Gemma3_4b => {
                "https://huggingface.co/unsloth/gemma-3-4b-it-GGUF/resolve/main/gemma-3-4b-it-Q4_K_M.gguf"
            }
            RewriteModel::Qwen35_9b => {
                "https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/resolve/main/Qwen3.5-9B-Q4_K_M.gguf"
            }
            RewriteModel::SarvamTranslate4b => {
                "https://huggingface.co/mradermacher/sarvam-translate-GGUF/resolve/main/sarvam-translate.Q4_K_M.gguf"
            }
        }
    }

    pub fn approx_bytes(self) -> u64 {
        match self {
            RewriteModel::Gemma4E4b => 4_977_171_584,
            RewriteModel::Qwen35_4b => 2_740_937_888,
            RewriteModel::Gemma4E2b => 3_106_738_272,
            RewriteModel::Qwen35_2b => 1_280_835_840,
            RewriteModel::Qwen35_0_8b => 532_517_120,
            RewriteModel::Gemma3_4b => 2_489_894_016,
            RewriteModel::Qwen35_9b => 5_680_522_464,
            RewriteModel::SarvamTranslate4b => 2_489_800_000,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            RewriteModel::Gemma4E4b => "Gemma 4 · E4B",
            RewriteModel::Qwen35_4b => "Qwen 3.5 · 4B",
            RewriteModel::Gemma4E2b => "Gemma 4 · E2B",
            RewriteModel::Qwen35_2b => "Qwen 3.5 · 2B",
            RewriteModel::Qwen35_0_8b => "Qwen 3.5 · 0.8B",
            RewriteModel::Gemma3_4b => "Gemma 3 · 4B",
            RewriteModel::Qwen35_9b => "Qwen 3.5 · 9B",
            RewriteModel::SarvamTranslate4b => "Sarvam Translate · 4B",
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self {
            RewriteModel::Gemma4E4b => "Gemma 4 E4B",
            RewriteModel::Qwen35_4b => "Qwen 3.5 4B",
            RewriteModel::Gemma4E2b => "Gemma 4 E2B",
            RewriteModel::Qwen35_2b => "Qwen 3.5 2B",
            RewriteModel::Qwen35_0_8b => "Qwen 3.5 0.8B",
            RewriteModel::Gemma3_4b => "Gemma 3 4B",
            RewriteModel::Qwen35_9b => "Qwen 3.5 9B",
            RewriteModel::SarvamTranslate4b => "Sarvam 4B",
        }
    }

    pub fn size_label(self) -> &'static str {
        match self {
            RewriteModel::Gemma4E4b => "4.64 GB",
            RewriteModel::Qwen35_4b => "2.55 GB",
            RewriteModel::Gemma4E2b => "2.89 GB",
            RewriteModel::Qwen35_2b => "1.19 GB",
            RewriteModel::Qwen35_0_8b => "508 MB",
            RewriteModel::Gemma3_4b => "2.37 GB",
            RewriteModel::Qwen35_9b => "5.29 GB",
            RewriteModel::SarvamTranslate4b => "2.37 GB",
        }
    }

    pub fn tag_badge(self) -> &'static str {
        match self {
            RewriteModel::Gemma4E4b => "SOTA Default · Google Gemma 4",
            RewriteModel::Qwen35_4b => "SOTA 4B · Latest Qwen",
            RewriteModel::Gemma4E2b => "Fast Gemma 4",
            RewriteModel::Qwen35_2b => "Ultra-Snappy 1.2 GB",
            RewriteModel::Qwen35_0_8b => "Instant · CPU & iGPU",
            RewriteModel::Gemma3_4b => "Compact 4 GB VRAM",
            RewriteModel::Qwen35_9b => "Frontier 9B · 12 GB+ GPU",
            RewriteModel::SarvamTranslate4b => "Indic & Hinglish",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            RewriteModel::Gemma4E4b => {
                "Google DeepMind's newest Gemma 4 Edge-4B (~4.5B active) · top-of-the-art human tone & prose clarity"
            }
            RewriteModel::Qwen35_4b => {
                "Alibaba's newest 4B dense model (Qwen 4 currently starts at 35B-A3B) · blazing fast across 100+ languages"
            }
            RewriteModel::Gemma4E2b => {
                "Google DeepMind Gemma 4 Edge-2B Instruct · crisp Gemma 4 writing quality in a smaller footprint"
            }
            RewriteModel::Qwen35_2b => {
                "Next-gen Qwen 3.5 2B · sub-150 ms chat & email polishing with minimal VRAM usage"
            }
            RewriteModel::Qwen35_0_8b => {
                "Tiny 508 MB Qwen 3.5 · instant download, runs effortlessly on any CPU or integrated GPU"
            }
            RewriteModel::Gemma3_4b => {
                "Google Gemma 3 4B Instruct · compact 2.37 GB dense 4B model for 4–6 GB VRAM laptops"
            }
            RewriteModel::Qwen35_9b => {
                "Heavyweight Qwen 3.5 9B · maximum nuance for complex multi-paragraph emails on 8–16 GB+ GPUs"
            }
            RewriteModel::SarvamTranslate4b => {
                "Sarvam AI Gemma-3 4B · English, Hinglish, Hindi, Punjabi & 22 Indian languages"
            }
        }
    }

    pub fn supports_thinking(self) -> bool {
        matches!(
            self,
            RewriteModel::Gemma4E4b
                | RewriteModel::Gemma4E2b
                | RewriteModel::Qwen35_4b
                | RewriteModel::Qwen35_2b
                | RewriteModel::Qwen35_0_8b
                | RewriteModel::Qwen35_9b
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RewriteStyle {
    #[default]
    Natural,
    Professional,
    Concise,
    Friendly,
    GrammarOnly,
}

impl RewriteStyle {
    pub const ALL: [RewriteStyle; 5] = [
        RewriteStyle::Natural,
        RewriteStyle::Professional,
        RewriteStyle::Concise,
        RewriteStyle::Friendly,
        RewriteStyle::GrammarOnly,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RewriteStyle::Natural => "natural",
            RewriteStyle::Professional => "professional",
            RewriteStyle::Concise => "concise",
            RewriteStyle::Friendly => "friendly",
            RewriteStyle::GrammarOnly => "grammar",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "professional" | "pro" => Self::Professional,
            "concise" | "short" => Self::Concise,
            "friendly" | "warm" => Self::Friendly,
            "grammar" | "grammar-only" | "fix" => Self::GrammarOnly,
            _ => Self::Natural,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RewriteStyle::Natural => "Natural & Clear",
            RewriteStyle::Professional => "Professional",
            RewriteStyle::Concise => "Concise",
            RewriteStyle::Friendly => "Warm & Friendly",
            RewriteStyle::GrammarOnly => "Grammar Fix Only",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            RewriteStyle::Natural => {
                "Smooths rough chat typing into clear, natural phrasing in your own voice"
            }
            RewriteStyle::Professional => {
                "Polished, confident wording ready for Slack, Teams, Jira, and work emails"
            }
            RewriteStyle::Concise => {
                "Trims filler words into a direct, tighter sentence with zero fluff"
            }
            RewriteStyle::Friendly => {
                "Polite, warm, approachable tone for teammates and customer chats"
            }
            RewriteStyle::GrammarOnly => {
                "Fixes spelling, capitalization, and punctuation while keeping your exact words"
            }
        }
    }

    pub fn prompt_rule(self) -> &'static str {
        match self {
            RewriteStyle::Natural => {
                "Rewrite into clear, natural, effortless phrasing the author would actually send in chat or email. Fix typos, shorthand ('u' -> 'you', 'pls' -> 'please', 'tmrw' -> 'tomorrow', 'asap' -> 'as soon as possible'), grammar, and punctuation without sounding stiff or robotic."
            }
            RewriteStyle::Professional => {
                "Rewrite into crisp, polite, professional workplace prose suitable for Slack, Microsoft Teams, or business email. Keep it direct and human — avoid hollow corporate buzzwords."
            }
            RewriteStyle::Concise => {
                "Tighten the sentence to be concise, punchy, and clear while preserving every concrete fact, question, deadline, and qualifier."
            }
            RewriteStyle::Friendly => {
                "Rewrite with a warm, collaborative, friendly tone while keeping the message concise and natural."
            }
            RewriteStyle::GrammarOnly => {
                "Keep the author's exact word choices and structure as closely as possible; only fix spelling typos, shorthand abbreviations, capitalization, and punctuation."
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionScope {
    /// Smart Auto (Default): Inspects the focused field via Windows UI Automation on `;;`.
    /// - Chat / short input boxes (`<= 600` chars & `<= 2` paragraphs): `Ctrl+Shift+Home` / `Ctrl+A` (whole draft).
    /// - Long multi-paragraph documents / emails (`> 600` chars or `3+` paragraphs): `Ctrl+Shift+Up` (current paragraph only).
    #[default]
    #[serde(alias = "last-sentence", alias = "sentence", alias = "auto")]
    SmartAuto,
    /// Current Paragraph Only (`Ctrl+Shift+Up`, with single-line `Ctrl+Shift+Home` fallback).
    #[serde(alias = "paragraph")]
    CurrentParagraph,
    /// Entire Field (`Ctrl+Shift+Home` / `Ctrl+A`): always selects the whole input field up to cursor.
    #[serde(alias = "whole-paragraph", alias = "field")]
    EntireField,
}

impl SelectionScope {
    pub fn as_str(self) -> &'static str {
        match self {
            SelectionScope::SmartAuto => "auto",
            SelectionScope::CurrentParagraph => "paragraph",
            SelectionScope::EntireField => "field",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "paragraph" | "current-paragraph" => Self::CurrentParagraph,
            "field" | "entire-field" | "whole" | "ctrl-a" => Self::EntireField,
            _ => Self::SmartAuto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SelectionScope::SmartAuto => "Smart Auto (Field / Paragraph)",
            SelectionScope::CurrentParagraph => "Current Paragraph",
            SelectionScope::EntireField => "Entire Field (Ctrl+A)",
        }
    }
}

pub const LANGUAGE_CHOICES: &[(&str, &str)] = &[
    ("", "Keep My Language"),
    ("en", "English"),
    ("hi", "Hindi"),
    ("pa", "Punjabi"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub model: RewriteModel,
    #[serde(default)]
    pub style: RewriteStyle,
    #[serde(default)]
    pub scope: SelectionScope,
    #[serde(default)]
    pub target_language: String,
    #[serde(default = "default_tap_ms")]
    pub double_tap_ms: u64,
    #[serde(default = "default_true")]
    pub skip_password_fields: bool,
    #[serde(default = "default_true")]
    pub use_gpu: bool,
    #[serde(default = "default_true")]
    pub auto_warm_on_start: bool,
    #[serde(default = "default_true")]
    pub start_at_login: bool,
    #[serde(default)]
    pub ram_undo_history: bool,
    #[serde(default)]
    pub custom_rule: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub close_hint_seen: bool,
    #[serde(default = "default_true")]
    pub auto_update: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            model: RewriteModel::Gemma4E4b,
            style: RewriteStyle::Natural,
            scope: SelectionScope::SmartAuto,
            target_language: String::new(),
            double_tap_ms: 650,
            skip_password_fields: true,
            use_gpu: true,
            auto_warm_on_start: true,
            start_at_login: true,
            ram_undo_history: false,
            custom_rule: String::new(),
            theme: "dark".into(),
            close_hint_seen: false,
            auto_update: true,
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        Self::load_from(&settings_file_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let mut cfg: Self = match fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        cfg.normalize();
        let _ = cfg.save_to(path);
        cfg
    }

    pub fn normalize(&mut self) {
        self.double_tap_ms = self.double_tap_ms.clamp(250, 1500);
        if self.custom_rule.chars().count() > 160 {
            self.custom_rule = self.custom_rule.chars().take(160).collect();
        }
        if !matches!(self.theme.as_str(), "dark" | "light" | "system") {
            self.theme = "dark".into();
        }
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&settings_file_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("Failed to write temp settings: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("Failed to commit settings: {e}"))
    }
}

pub fn is_portable_mode() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    dir.join("portable.txt").exists() || dir.join("phrasebar-data").is_dir()
}

pub fn data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && (dir.join("portable.txt").exists() || dir.join("phrasebar-data").is_dir())
    {
        return dir.join("phrasebar-data");
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.trim().is_empty()
    {
        return PathBuf::from(local).join("phrasebar");
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("phrasebar");
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
            && !xdg.trim().is_empty()
        {
            return PathBuf::from(xdg).join("phrasebar");
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("phrasebar");
        }
    }
    PathBuf::from(".").join("phrasebar-data")
}

pub fn sibling_voicebar_dir() -> Option<PathBuf> {
    if is_portable_mode() {
        return None;
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.trim().is_empty()
    {
        return Some(PathBuf::from(local).join("voicebar"));
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("voicebar"),
        );
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
            && !xdg.trim().is_empty()
        {
            return Some(PathBuf::from(xdg).join("voicebar"));
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return Some(
                PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("voicebar"),
            );
        }
    }
    None
}

pub fn settings_file_path() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn llama_runtime_dir() -> PathBuf {
    data_dir().join("runtime").join("llama-cpp")
}

pub fn llm_models_dir() -> PathBuf {
    data_dir().join("models").join("llm")
}

pub fn llm_model_dest_path(model: RewriteModel) -> PathBuf {
    llm_models_dir().join(model.gguf_filename())
}

/// Resolve an already-downloaded `.gguf` file from Phrasebar's own models folder (or reuse an
/// identical verified GGUF already cached by sibling `voicebar` in `%LOCALAPPDATA%\voicebar\models\llm`).
pub fn resolve_existing_model_path(model: RewriteModel) -> Option<PathBuf> {
    let primary = llm_model_dest_path(model);
    if is_valid_gguf_file(&primary) {
        return Some(primary);
    }
    if let Some(vb) = sibling_voicebar_dir() {
        let shared = vb.join("models").join("llm").join(model.gguf_filename());
        if is_valid_gguf_file(&shared) {
            return Some(shared);
        }
    }
    None
}

pub fn is_valid_gguf_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 16 * 1024 * 1024)
}

pub fn is_model_downloaded(model: RewriteModel) -> bool {
    resolve_existing_model_path(model).is_some()
}

pub fn autostart_command_for(exe: &Path) -> String {
    format!("\"{}\" --background", exe.display())
}

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "Phrasebar",
        ])
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(windows)]
pub fn set_autostart(enable: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let run_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    if enable {
        let exe =
            std::env::current_exe().map_err(|e| format!("Cannot locate phrasebar.exe: {e}"))?;
        let value = autostart_command_for(&exe);
        let status = std::process::Command::new("reg")
            .args([
                "add",
                run_key,
                "/v",
                "Phrasebar",
                "/t",
                "REG_SZ",
                "/d",
                &value,
                "/f",
            ])
            .creation_flags(0x0800_0000)
            .status()
            .map_err(|e| format!("Failed to update startup registry: {e}"))?;
        if !status.success() {
            return Err("Registry rejected Phrasebar startup entry".into());
        }
    } else {
        let _ = std::process::Command::new("reg")
            .args(["delete", run_key, "/v", "Phrasebar", "/f"])
            .creation_flags(0x0800_0000)
            .status();
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn launch_agent_path() -> Option<PathBuf> {
    std::env::var("HOME").ok().map(|h| {
        PathBuf::from(h)
            .join("Library")
            .join("LaunchAgents")
            .join("dev.phrasebar.app.plist")
    })
}

#[cfg(target_os = "macos")]
pub fn is_autostart_enabled() -> bool {
    launch_agent_path().is_some_and(|p| p.is_file())
}

#[cfg(target_os = "macos")]
pub fn set_autostart(enable: bool) -> Result<(), String> {
    let path = launch_agent_path().ok_or_else(|| "HOME is not set".to_string())?;
    if !enable {
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("Failed to remove LaunchAgent: {e}"))?;
        }
        return Ok(());
    }
    let exe =
        std::env::current_exe().map_err(|e| format!("Cannot resolve phrasebar path: {e}"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create LaunchAgents dir: {e}"))?;
    }
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>dev.phrasebar.app</string>
  <key>ProgramArguments</key><array>
    <string>{}</string>
    <string>--background</string>
  </array>
  <key>RunAtLoad</key><true/>
</dict></plist>
"#,
        exe.display()
    );
    fs::write(&path, plist).map_err(|e| format!("Failed to write LaunchAgent: {e}"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn xdg_autostart_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(
            PathBuf::from(xdg)
                .join("autostart")
                .join("phrasebar.desktop"),
        );
    }
    std::env::var("HOME").ok().map(|h| {
        PathBuf::from(h)
            .join(".config")
            .join("autostart")
            .join("phrasebar.desktop")
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn is_autostart_enabled() -> bool {
    xdg_autostart_path().is_some_and(|p| p.is_file())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn set_autostart(enable: bool) -> Result<(), String> {
    let path = xdg_autostart_path().ok_or_else(|| "HOME is not set".to_string())?;
    if !enable {
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|e| format!("Failed to remove autostart entry: {e}"))?;
        }
        return Ok(());
    }
    let exe =
        std::env::current_exe().map_err(|e| format!("Cannot resolve phrasebar path: {e}"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create autostart dir: {e}"))?;
    }
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName=Phrasebar\nExec=\"{}\" --background\nIcon=phrasebar\nTerminal=false\n",
        exe.display()
    );
    fs::write(&path, desktop).map_err(|e| format!("Failed to write autostart entry: {e}"))
}

/// Register Start-at-Sign-In by default (`--background`) whenever `cfg.start_at_login` is true.
pub fn sync_autostart_on_boot(cfg: &AppConfig) -> bool {
    if is_portable_mode() {
        return is_autostart_enabled();
    }
    if cfg.start_at_login {
        let _ = set_autostart(true);
    }
    is_autostart_enabled()
}

pub fn open_folder(path: &Path) {
    let _ = fs::create_dir_all(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .arg(path)
            .creation_flags(0x0800_0000)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_enable_start_at_login_and_zero_disk_history() {
        let cfg = AppConfig::default();
        assert!(cfg.enabled);
        assert!(cfg.start_at_login);
        assert!(cfg.skip_password_fields);
        assert!(!cfg.ram_undo_history);
        assert_eq!(cfg.scope, SelectionScope::SmartAuto);
        assert_eq!(cfg.style, RewriteStyle::Natural);

        // Verify seamless v0.1.0 -> v0.1.1 migration of old `"last-sentence"` setting
        let migrated: AppConfig =
            serde_json::from_str(r#"{"scope": "last-sentence"}"#).expect("migrate legacy scope");
        assert_eq!(migrated.scope, SelectionScope::SmartAuto);

        let parsed: AppConfig = serde_json::from_str("{}").expect("parse empty json");
        assert!(parsed.start_at_login);
        assert!(parsed.skip_password_fields);

        let opted_out: AppConfig =
            serde_json::from_str(r#"{"start_at_login": false}"#).expect("parse opt-out");
        assert!(!opted_out.start_at_login);

        let exe = Path::new(r"C:\Users\demo\AppData\Local\phrasebar\bin\phrasebar.exe");
        assert_eq!(
            autostart_command_for(exe),
            r#""C:\Users\demo\AppData\Local\phrasebar\bin\phrasebar.exe" --background"#
        );
    }
}
