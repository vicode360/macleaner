//! AI classification client supporting local Ollama and optional external HTTPS APIs.

use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri_plugin_http::reqwest::{self, Url};
use thiserror::Error;

use crate::rules::{normalize_path, path_starts_with_platform, paths_equal_platform, RiskLevel};

static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

const HEALTH_CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const HEALTH_REQUEST_TIMEOUT: Duration = Duration::from_millis(1_500);
const UNLOAD_TIMEOUT: Duration = Duration::from_millis(2_000);
const DEFAULT_MIN_MB: u64 = 10;
const DEFAULT_OLLAMA_ENDPOINT: &str = "http://127.0.0.1:11434";
const DEFAULT_OLLAMA_MODEL: &str = "auto";
const DEFAULT_EXTERNAL_ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";
const DEFAULT_EXTERNAL_MODEL: &str = "gpt-4o-mini";
const DEFAULT_TIMEOUT_MS: u64 = 20_000;
const BATCH_MIN_TIMEOUT_MS: u64 = 25_000;
const BATCH_MAX_TIMEOUT_MS: u64 = 120_000;
const OLLAMA_SINGLE_NUM_PREDICT: u32 = 512;
const OLLAMA_BATCH_TOKENS_PER_ITEM: u32 = 320;
const OLLAMA_BATCH_MIN_NUM_PREDICT: u32 = 512;
const OLLAMA_BATCH_MAX_NUM_PREDICT: u32 = 2_560;
const BATCH_MAX_SUBFOLDERS: usize = 4;
const BATCH_MAX_EXTENSIONS: usize = 4;
const MAX_AI_CACHE_ENTRIES: usize = 256;
const CACHE_SIZE_TOLERANCE_BYTES: u64 = 1024 * 1024;
const CACHE_FILE_COUNT_TOLERANCE: u64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AppLanguage {
    PtBr,
    #[default]
    En,
    Es,
}

impl AppLanguage {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::PtBr => "pt-br",
            Self::En => "en",
            Self::Es => "es",
        }
    }

    fn prompt_name(self) -> &'static str {
        match self {
            Self::PtBr => "Portuguese (Brazil)",
            Self::En => "English",
            Self::Es => "Spanish",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AiProvider {
    #[default]
    Ollama,
    ExternalApi,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanProfile {
    Fast,
    #[default]
    Full,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    pub provider: AiProvider,
    #[serde(default)]
    pub language: AppLanguage,
    pub min_mb: u64,
    pub ollama_endpoint: String,
    pub ollama_model: String,
    pub external_endpoint: String,
    pub external_model: String,
    pub external_api_key: String,
    pub timeout_ms: u64,
    #[serde(default)]
    pub ignored_paths: Vec<String>,
    #[serde(default = "default_low_disk_alert_enabled")]
    pub low_disk_alert_enabled: bool,
    #[serde(default)]
    pub dev_project_roots: Vec<String>,
    #[serde(default)]
    pub dev_roots_initialized: bool,
    #[serde(default)]
    pub dev_tools_enabled: bool,
    #[serde(default)]
    pub scan_profile: ScanProfile,
}

fn default_low_disk_alert_enabled() -> bool {
    true
}

impl fmt::Debug for AiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let masked_key = if self.external_api_key.is_empty() {
            ""
        } else {
            "[REDACTED]"
        };
        f.debug_struct("AiConfig")
            .field("provider", &self.provider)
            .field("language", &self.language)
            .field("min_mb", &self.min_mb)
            .field("ollama_endpoint", &self.ollama_endpoint)
            .field("ollama_model", &self.ollama_model)
            .field("external_endpoint", &self.external_endpoint)
            .field("external_model", &self.external_model)
            .field("external_api_key", &masked_key)
            .field("timeout_ms", &self.timeout_ms)
            .field("ignored_paths", &self.ignored_paths)
            .field("low_disk_alert_enabled", &self.low_disk_alert_enabled)
            .field("dev_project_roots", &self.dev_project_roots)
            .field("dev_roots_initialized", &self.dev_roots_initialized)
            .field("dev_tools_enabled", &self.dev_tools_enabled)
            .field("scan_profile", &self.scan_profile)
            .finish()
    }
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            provider: AiProvider::Ollama,
            language: AppLanguage::En,
            min_mb: DEFAULT_MIN_MB,
            ollama_endpoint: DEFAULT_OLLAMA_ENDPOINT.to_string(),
            ollama_model: DEFAULT_OLLAMA_MODEL.to_string(),
            external_endpoint: DEFAULT_EXTERNAL_ENDPOINT.to_string(),
            external_model: DEFAULT_EXTERNAL_MODEL.to_string(),
            external_api_key: String::new(),
            timeout_ms: DEFAULT_TIMEOUT_MS,
            ignored_paths: Vec::new(),
            low_disk_alert_enabled: true,
            dev_project_roots: Vec::new(),
            dev_roots_initialized: false,
            dev_tools_enabled: false,
            scan_profile: ScanProfile::Full,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub available: bool,
    pub provider: AiProvider,
    pub endpoint: String,
    pub model: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSubfolderVerdict {
    pub name: String,
    pub risk: RiskLevel,
    pub reason: String,
    pub safe_to_clean: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiClassification {
    pub risk: RiskLevel,
    pub reason: String,
    pub subfolders: Vec<AiSubfolderVerdict>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AiCacheEntry {
    #[serde(default)]
    folder_path: String,
    size_bytes: u64,
    file_count: u64,
    classification: AiClassification,
}

#[derive(Debug, Clone, Copy)]
pub struct AiCacheKey<'a> {
    pub folder_path: &'a str,
    pub language: AppLanguage,
    pub provider: AiProvider,
    pub model: &'a str,
    pub size_bytes: u64,
    pub file_count: u64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct AiClassificationCache {
    entries: HashMap<String, AiCacheEntry>,
}

impl AiClassificationCache {
    #[must_use]
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_vec(self).map_err(std::io::Error::other)?;
        let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            "{}.{}.{seq}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("ai_cache.json"),
            std::process::id()
        );
        let tmp_path = path.with_file_name(tmp_name);
        if let Err(err) = fs::write(&tmp_path, payload) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    #[must_use]
    pub fn get(&self, lookup: AiCacheKey<'_>) -> Option<AiClassification> {
        let key = cache_key(
            lookup.folder_path,
            lookup.language,
            lookup.provider,
            lookup.model,
        );
        let entry = self.entries.get(&key)?;
        if is_cache_entry_fresh(entry, lookup.size_bytes, lookup.file_count) {
            Some(entry.classification.clone())
        } else {
            None
        }
    }

    pub fn insert(&mut self, lookup: AiCacheKey<'_>, classification: AiClassification) {
        let key = cache_key(
            lookup.folder_path,
            lookup.language,
            lookup.provider,
            lookup.model,
        );
        if !self.entries.contains_key(&key) {
            while self.entries.len() >= MAX_AI_CACHE_ENTRIES {
                let Some(old_key) = self.entries.keys().next().cloned() else {
                    break;
                };
                self.entries.remove(&old_key);
            }
        }
        self.entries.insert(
            key,
            AiCacheEntry {
                folder_path: lookup.folder_path.to_string(),
                size_bytes: lookup.size_bytes,
                file_count: lookup.file_count,
                classification,
            },
        );
    }

    pub fn remove_path(&mut self, removed_path: &str) {
        let removed = Path::new(removed_path);
        self.entries.retain(|key, entry| {
            let entry_path_str = if entry.folder_path.is_empty() {
                key.rsplit("::").next().unwrap_or("")
            } else {
                entry.folder_path.as_str()
            };
            let entry_path = Path::new(entry_path_str);
            !path_starts_with_platform(entry_path, removed)
                && !path_starts_with_platform(removed, entry_path)
        });
    }
}

fn provider_code(provider: AiProvider) -> &'static str {
    match provider {
        AiProvider::Ollama => "ollama",
        AiProvider::ExternalApi => "external",
        AiProvider::Disabled => "disabled",
    }
}

fn cache_key(
    folder_path: &str,
    language: AppLanguage,
    provider: AiProvider,
    model: &str,
) -> String {
    format!(
        "{}::{}::{}::{}",
        language.code(),
        provider_code(provider),
        model.trim(),
        folder_path
    )
}

fn is_cache_entry_fresh(entry: &AiCacheEntry, size_bytes: u64, file_count: u64) -> bool {
    let size_diff = entry.size_bytes.abs_diff(size_bytes);
    let max_size_diff = (entry.size_bytes / 20).max(CACHE_SIZE_TOLERANCE_BYTES);
    let file_diff = entry.file_count.abs_diff(file_count);
    let max_file_diff = (entry.file_count / 20).max(CACHE_FILE_COUNT_TOLERANCE);
    size_diff <= max_size_diff && file_diff <= max_file_diff
}

#[derive(Debug, Clone, Copy)]
pub struct AiSubfolderEvidence<'a> {
    pub name: &'a str,
    pub size_bytes: u64,
    pub file_count: u64,
    pub days_since_modified: u64,
    pub known_risk: Option<RiskLevel>,
}

#[derive(Debug, Clone, Copy)]
pub struct AiExtensionEvidence<'a> {
    pub ext: &'a str,
    pub size_bytes: u64,
    pub file_count: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct AiMetadataInput<'a> {
    pub name: &'a str,
    pub relative_path: &'a str,
    pub category: &'a str,
    pub size_bytes: u64,
    pub file_count: u64,
    pub days_since_modified: u64,
    pub language: AppLanguage,
    pub subfolders: &'a [AiSubfolderEvidence<'a>],
    pub extensions: &'a [AiExtensionEvidence<'a>],
}

#[derive(Debug, Clone, Copy)]
pub struct BatchAiItem<'a> {
    pub key: &'a str,
    pub input: AiMetadataInput<'a>,
}

#[derive(Debug, Error)]
pub enum AiError {
    #[error("invalid AI endpoint URL: {0}")]
    InvalidUrl(String),
    #[error("only local loopback HTTP endpoints are permitted for Ollama")]
    NonLoopbackEndpoint,
    #[error("external API endpoint must use HTTPS")]
    HttpsRequired,
    #[error("AI model name cannot be empty")]
    MissingModel,
    #[error("external API key is required when External API provider is selected")]
    MissingApiKey,
    #[error("minimum folder size must be at least 1 MB")]
    InvalidMinMb,
    #[error("Ollama request failed: {0}")]
    RequestFailed(String),
}

#[derive(Debug, Deserialize)]
struct OllamaTagsResponse {
    #[serde(default)]
    models: Vec<OllamaModelInfo>,
}

#[derive(Debug, Deserialize)]
struct OllamaModelInfo {
    name: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
struct OllamaOptions {
    num_predict: u32,
}

#[derive(Debug, Serialize)]
struct OllamaGenerateRequest<'a> {
    model: &'a str,
    prompt: &'a str,
    stream: bool,
    format: &'a str,
    think: bool,
    keep_alive: &'a str,
    options: OllamaOptions,
}

#[derive(Debug, Serialize)]
struct OllamaUnloadRequest<'a> {
    model: &'a str,
    prompt: &'a str,
    stream: bool,
    keep_alive: u8,
}

#[derive(Debug, Deserialize)]
struct OllamaGenerateResponse {
    response: String,
}

#[derive(Debug, Serialize)]
struct OpenAiChatRequest<'a> {
    model: &'a str,
    temperature: f32,
    response_format: OpenAiResponseFormat<'a>,
    messages: [OpenAiMessage<'a>; 2],
}

#[derive(Debug, Serialize)]
struct OpenAiResponseFormat<'a> {
    #[serde(rename = "type")]
    format_type: &'a str,
}

#[derive(Debug, Serialize)]
struct OpenAiMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Deserialize)]
struct OpenAiChatResponse {
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
}

#[derive(Debug, Deserialize)]
struct OpenAiChoice {
    message: OpenAiChoiceMessage,
}

#[derive(Debug, Deserialize)]
struct OpenAiChoiceMessage {
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAiSubfolderVerdict {
    name: String,
    risk: RiskLevel,
    reason: String,
    #[serde(default, alias = "safe_to_clean")]
    safe_to_clean: bool,
}

#[derive(Debug, Deserialize)]
struct RawAiClassification {
    risk: RiskLevel,
    reason: String,
    #[serde(default)]
    subfolders: Vec<RawAiSubfolderVerdict>,
}

#[derive(Debug, Deserialize)]
struct RawBatchResponse {
    results: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct RawBatchEntry {
    key: String,
    #[serde(default)]
    risk: Option<String>,
    reason: String,
    #[serde(default)]
    subfolders: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBatchSubfolderVerdict {
    name: String,
    #[serde(default)]
    risk: Option<String>,
    reason: String,
    #[serde(default, alias = "safe_to_clean")]
    safe_to_clean: bool,
}

#[derive(Debug, Clone)]
pub struct AiClient {
    http: reqwest::Client,
}

impl AiClient {
    /// Builds a reusable HTTP client configured for fast loopback checks.
    ///
    /// # Errors
    /// Returns an error if the underlying TLS/HTTP client fails to initialize.
    pub fn new() -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .connect_timeout(HEALTH_CONNECT_TIMEOUT)
            .build()?;
        Ok(Self { http })
    }

    /// Queries the local Ollama daemon for installed model names.
    ///
    /// # Errors
    /// Returns [`AiError`] if the endpoint is invalid/non-loopback or Ollama is unreachable.
    pub async fn list_ollama_models(&self, endpoint: &str) -> Result<Vec<String>, AiError> {
        let base_url = validate_loopback_endpoint(endpoint)?;
        let tags_url = base_url
            .join("api/tags")
            .map_err(|err| AiError::InvalidUrl(err.to_string()))?;

        let response = self
            .http
            .get(tags_url)
            .timeout(HEALTH_REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(|err| AiError::RequestFailed(err.to_string()))?;

        if !response.status().is_success() {
            return Err(AiError::RequestFailed(format!(
                "HTTP {}",
                response.status()
            )));
        }

        let bytes = response
            .bytes()
            .await
            .map_err(|err| AiError::RequestFailed(err.to_string()))?;
        let tags: OllamaTagsResponse = serde_json::from_slice(&bytes)
            .map_err(|err| AiError::RequestFailed(err.to_string()))?;

        Ok(tags.models.into_iter().map(|m| m.name).collect())
    }

    pub async fn check_availability(&self, config: &AiConfig) -> AiStatus {
        match config.provider {
            AiProvider::Disabled => AiStatus {
                available: false,
                provider: AiProvider::Disabled,
                endpoint: String::new(),
                model: String::new(),
                reason: Some("AI disabled — using local rules only.".to_string()),
            },
            AiProvider::ExternalApi => {
                if let Err(err) = validate_config(config) {
                    return AiStatus {
                        available: false,
                        provider: AiProvider::ExternalApi,
                        endpoint: config.external_endpoint.clone(),
                        model: config.external_model.clone(),
                        reason: Some(err.to_string()),
                    };
                }
                AiStatus {
                    available: true,
                    provider: AiProvider::ExternalApi,
                    endpoint: config.external_endpoint.clone(),
                    model: config.external_model.clone(),
                    reason: None,
                }
            }
            AiProvider::Ollama => self.check_ollama(config).await,
        }
    }

    async fn check_ollama(&self, config: &AiConfig) -> AiStatus {
        let models = match self.list_ollama_models(&config.ollama_endpoint).await {
            Ok(models) => models,
            Err(err) => {
                return AiStatus {
                    available: false,
                    provider: AiProvider::Ollama,
                    endpoint: config.ollama_endpoint.clone(),
                    model: config.ollama_model.clone(),
                    reason: Some(err.to_string()),
                };
            }
        };

        let Some(resolved) = resolve_ollama_model(&models, &config.ollama_model) else {
            return AiStatus {
                available: false,
                provider: AiProvider::Ollama,
                endpoint: config.ollama_endpoint.clone(),
                model: config.ollama_model.clone(),
                reason: Some(
                    "No models installed in Ollama. Run 'ollama pull <model>'.".to_string(),
                ),
            };
        };

        AiStatus {
            available: true,
            provider: AiProvider::Ollama,
            endpoint: config.ollama_endpoint.clone(),
            model: resolved,
            reason: None,
        }
    }

    pub async fn classify_metadata(
        &self,
        config: &AiConfig,
        resolved_model: Option<&str>,
        input: AiMetadataInput<'_>,
    ) -> Option<AiClassification> {
        let user_prompt = build_metadata_prompt(input);

        match config.provider {
            AiProvider::Disabled => None,
            AiProvider::Ollama => {
                let model = resolved_model.unwrap_or(config.ollama_model.trim());
                self.classify_with_ollama(config, model, &user_prompt).await
            }
            AiProvider::ExternalApi => self.classify_with_external_api(config, &user_prompt).await,
        }
    }

    pub async fn classify_metadata_batch(
        &self,
        config: &AiConfig,
        resolved_model: Option<&str>,
        items: &[BatchAiItem<'_>],
    ) -> HashMap<String, AiClassification> {
        if items.is_empty() || config.provider == AiProvider::Disabled {
            return HashMap::new();
        }
        if let [single] = items {
            let mut map = HashMap::new();
            if let Some(classification) = self
                .classify_metadata(config, resolved_model, single.input)
                .await
            {
                map.insert(single.key.to_string(), classification);
            }
            return map;
        }

        let language = items
            .first()
            .map_or(config.language, |item| item.input.language);
        let user_prompt = build_batch_metadata_prompt(items, language);

        match config.provider {
            AiProvider::Disabled => HashMap::new(),
            AiProvider::Ollama => {
                let model = resolved_model.unwrap_or(config.ollama_model.trim());
                let num_predict = ollama_batch_num_predict(items.len());
                self.classify_batch_with_ollama(config, model, &user_prompt, num_predict)
                    .await
            }
            AiProvider::ExternalApi => {
                self.classify_batch_with_external_api(config, &user_prompt)
                    .await
            }
        }
    }

    pub async fn unload_ollama_model(&self, endpoint: &str, model: &str) {
        let Ok(base_url) = validate_loopback_endpoint(endpoint) else {
            return;
        };
        let Ok(generate_url) = base_url.join("api/generate") else {
            return;
        };
        let Ok(body) = serde_json::to_vec(&OllamaUnloadRequest {
            model,
            prompt: "",
            stream: false,
            keep_alive: 0,
        }) else {
            return;
        };

        let _ = self
            .http
            .post(generate_url)
            .header("content-type", "application/json")
            .body(body)
            .timeout(UNLOAD_TIMEOUT)
            .send()
            .await;
    }

    async fn classify_with_ollama(
        &self,
        config: &AiConfig,
        model: &str,
        prompt: &str,
    ) -> Option<AiClassification> {
        if model.trim().is_empty() || model.eq_ignore_ascii_case("auto") {
            return None;
        }
        let base_url = validate_loopback_endpoint(&config.ollama_endpoint).ok()?;
        let generate_url = base_url.join("api/generate").ok()?;

        let body = serde_json::to_vec(&OllamaGenerateRequest {
            model: model.trim(),
            prompt,
            stream: false,
            format: "json",
            think: false,
            keep_alive: "30s",
            options: OllamaOptions {
                num_predict: OLLAMA_SINGLE_NUM_PREDICT,
            },
        })
        .ok()?;

        let timeout = Duration::from_millis(config.timeout_ms.clamp(15_000, 60_000));
        let response = self
            .http
            .post(generate_url)
            .header("content-type", "application/json")
            .body(body)
            .timeout(timeout)
            .send()
            .await
            .ok()?;

        if !response.status().is_success() {
            return None;
        }

        let bytes = response.bytes().await.ok()?;
        let outer: OllamaGenerateResponse = serde_json::from_slice(&bytes).ok()?;
        parse_classification_json(&outer.response)
    }

    async fn classify_with_external_api(
        &self,
        config: &AiConfig,
        user_prompt: &str,
    ) -> Option<AiClassification> {
        validate_config(config).ok()?;
        let endpoint = validate_https_endpoint(&config.external_endpoint).ok()?;

        let body = serde_json::to_vec(&OpenAiChatRequest {
            model: config.external_model.trim(),
            temperature: 0.0,
            response_format: OpenAiResponseFormat {
                format_type: "json_object",
            },
            messages: [
                OpenAiMessage {
                    role: "system",
                    content: "You analyze real macOS directory telemetry (subfolders and extensions) for safe disk cleanup. Cite the actual subfolder names and weights observed; never invent generic summaries. Reply strictly with JSON: {\"risk\":\"baixo\"|\"medio\"|\"alto\",\"reason\":\"concise explanation in requested language citing subfolders\",\"subfolders\":[{\"name\":\"exact subfolder name\",\"risk\":\"baixo\"|\"medio\"|\"alto\",\"reason\":\"short explanation in requested language\",\"safeToClean\":boolean}]}",
                },
                OpenAiMessage {
                    role: "user",
                    content: user_prompt,
                },
            ],
        })
        .ok()?;

        let timeout = Duration::from_millis(config.timeout_ms.clamp(500, 30_000));
        let response = self
            .http
            .post(endpoint)
            .bearer_auth(config.external_api_key.trim())
            .header("content-type", "application/json")
            .body(body)
            .timeout(timeout)
            .send()
            .await
            .ok()?;

        if !response.status().is_success() {
            return None;
        }

        let bytes = response.bytes().await.ok()?;
        let parsed: OpenAiChatResponse = serde_json::from_slice(&bytes).ok()?;
        let content = parsed.choices.into_iter().next()?.message.content?;
        parse_classification_json(&content)
    }

    async fn classify_batch_with_ollama(
        &self,
        config: &AiConfig,
        model: &str,
        prompt: &str,
        num_predict: u32,
    ) -> HashMap<String, AiClassification> {
        if model.trim().is_empty() || model.eq_ignore_ascii_case("auto") {
            return HashMap::new();
        }
        let Ok(base_url) = validate_loopback_endpoint(&config.ollama_endpoint) else {
            return HashMap::new();
        };
        let Ok(generate_url) = base_url.join("api/generate") else {
            return HashMap::new();
        };

        let Ok(body) = serde_json::to_vec(&OllamaGenerateRequest {
            model: model.trim(),
            prompt,
            stream: false,
            format: "json",
            think: false,
            keep_alive: "30s",
            options: OllamaOptions { num_predict },
        }) else {
            return HashMap::new();
        };

        let timeout = Duration::from_millis(
            config
                .timeout_ms
                .clamp(BATCH_MIN_TIMEOUT_MS, BATCH_MAX_TIMEOUT_MS),
        );
        let Ok(response) = self
            .http
            .post(generate_url)
            .header("content-type", "application/json")
            .body(body)
            .timeout(timeout)
            .send()
            .await
        else {
            return HashMap::new();
        };

        if !response.status().is_success() {
            return HashMap::new();
        }

        let Ok(bytes) = response.bytes().await else {
            return HashMap::new();
        };
        let Ok(outer) = serde_json::from_slice::<OllamaGenerateResponse>(&bytes) else {
            return HashMap::new();
        };
        parse_batch_classification_json(&outer.response)
    }

    async fn classify_batch_with_external_api(
        &self,
        config: &AiConfig,
        user_prompt: &str,
    ) -> HashMap<String, AiClassification> {
        if validate_config(config).is_err() {
            return HashMap::new();
        }
        let Ok(endpoint) = validate_https_endpoint(&config.external_endpoint) else {
            return HashMap::new();
        };

        let Ok(body) = serde_json::to_vec(&OpenAiChatRequest {
            model: config.external_model.trim(),
            temperature: 0.0,
            response_format: OpenAiResponseFormat {
                format_type: "json_object",
            },
            messages: [
                OpenAiMessage {
                    role: "system",
                    content: "You analyze real macOS directory telemetry (subfolders and extensions) for safe disk cleanup. Classify every listed folder using ONLY observed evidence. Reply strictly with JSON: {\"results\":[{\"key\":\"exact item key\",\"risk\":\"baixo\"|\"medio\"|\"alto\",\"reason\":\"short 1-sentence reason in requested language\",\"subfolders\":[{\"name\":\"exact subfolder name\",\"risk\":\"baixo\"|\"medio\"|\"alto\",\"reason\":\"short reason in requested language\",\"safe_to_clean\":boolean}]}]}",
                },
                OpenAiMessage {
                    role: "user",
                    content: user_prompt,
                },
            ],
        }) else {
            return HashMap::new();
        };

        let timeout = Duration::from_millis(
            config
                .timeout_ms
                .clamp(BATCH_MIN_TIMEOUT_MS, BATCH_MAX_TIMEOUT_MS),
        );
        let Ok(response) = self
            .http
            .post(endpoint)
            .bearer_auth(config.external_api_key.trim())
            .header("content-type", "application/json")
            .body(body)
            .timeout(timeout)
            .send()
            .await
        else {
            return HashMap::new();
        };

        if !response.status().is_success() {
            return HashMap::new();
        }

        let Ok(bytes) = response.bytes().await else {
            return HashMap::new();
        };
        let Ok(parsed) = serde_json::from_slice::<OpenAiChatResponse>(&bytes) else {
            return HashMap::new();
        };
        let Some(content) = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.message.content)
        else {
            return HashMap::new();
        };
        parse_batch_classification_json(&content)
    }
}
/// Normalizes, deduplicates, and filters ignored paths to valid absolute paths.
#[must_use]
pub fn normalize_ignored_paths(paths: &[String]) -> Vec<String> {
    let mut normalized: Vec<PathBuf> = Vec::new();
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let candidate = Path::new(trimmed);
        if !candidate.is_absolute() {
            continue;
        }
        let norm = normalize_path(candidate);
        if normalized
            .iter()
            .any(|existing| paths_equal_platform(existing, &norm))
        {
            continue;
        }
        normalized.push(norm);
    }
    normalized
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// Validates complete AI and scanning configuration before persisting or running queries.
///
/// # Errors
/// Returns [`AiError`] if `min_mb` is zero or the selected provider fields are invalid.
pub fn validate_config(config: &AiConfig) -> Result<(), AiError> {
    if config.min_mb < 1 {
        return Err(AiError::InvalidMinMb);
    }

    match config.provider {
        AiProvider::Ollama => {
            validate_loopback_endpoint(&config.ollama_endpoint)?;
        }
        AiProvider::ExternalApi => {
            validate_https_endpoint(&config.external_endpoint)?;
            if config.external_model.trim().is_empty() {
                return Err(AiError::MissingModel);
            }
            if config.external_api_key.trim().is_empty() {
                return Err(AiError::MissingApiKey);
            }
        }
        AiProvider::Disabled => {}
    }

    Ok(())
}

/// Validates that an Ollama endpoint strictly targets local loopback HTTP.
///
/// # Errors
/// Returns [`AiError::InvalidUrl`] if malformed or [`AiError::NonLoopbackEndpoint`] if non-local.
pub fn validate_loopback_endpoint(endpoint: &str) -> Result<Url, AiError> {
    let parsed = Url::parse(endpoint.trim()).map_err(|err| AiError::InvalidUrl(err.to_string()))?;
    if parsed.scheme() != "http" {
        return Err(AiError::NonLoopbackEndpoint);
    }

    let is_loopback = matches!(
        parsed.host_str(),
        Some("127.0.0.1" | "localhost" | "::1" | "[::1]")
    );
    if !is_loopback {
        return Err(AiError::NonLoopbackEndpoint);
    }

    Ok(parsed)
}

/// Validates that an external LLM API endpoint uses HTTPS.
///
/// # Errors
/// Returns [`AiError::InvalidUrl`] if malformed or [`AiError::HttpsRequired`] if not HTTPS.
pub fn validate_https_endpoint(endpoint: &str) -> Result<Url, AiError> {
    let parsed = Url::parse(endpoint.trim()).map_err(|err| AiError::InvalidUrl(err.to_string()))?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(AiError::HttpsRequired);
    }
    Ok(parsed)
}

#[must_use]
pub(crate) fn resolve_ollama_model(installed: &[String], requested: &str) -> Option<String> {
    if installed.is_empty() {
        return None;
    }
    let req = requested.trim();
    if !req.is_empty() && !req.eq_ignore_ascii_case("auto") {
        if let Some(exact) = installed.iter().find(|m| model_matches(m, req)) {
            return Some(exact.clone());
        }
    }
    Some(installed[0].clone())
}

fn build_metadata_prompt(input: AiMetadataInput<'_>) -> String {
    let subfolder_lines = if input.subfolders.is_empty() {
        "  (no relevant subfolders)".to_string()
    } else {
        input
            .subfolders
            .iter()
            .map(|sub| {
                let tag = match sub.known_risk {
                    Some(RiskLevel::Baixo) => "rule:baixo",
                    Some(RiskLevel::Medio) => "rule:medio",
                    Some(RiskLevel::Alto) => "rule:alto",
                    None => "unknown",
                };
                format!(
                    "  - {}: {} ({} files, {}d) [{}]",
                    sub.name,
                    format_mb_gb(sub.size_bytes),
                    sub.file_count,
                    sub.days_since_modified,
                    tag
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let ext_summary = if input.extensions.is_empty() {
        "none".to_string()
    } else {
        input
            .extensions
            .iter()
            .map(|ext| {
                format!(
                    "{} ({}, {} files)",
                    ext.ext,
                    format_mb_gb(ext.size_bytes),
                    ext.file_count
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };

    let lang = input.language.prompt_name();
    format!(
        "Analyze this macOS directory using ONLY the observed filesystem evidence below. \
         Do NOT write vague generic summaries; explicitly cite the real subfolder names and weights. \
         Write all explanations in {lang}. Return valid JSON:\n\
         {{\"risk\":\"baixo\"|\"medio\"|\"alto\",\"reason\":\"concise summary in {lang} citing real subfolders\",\"subfolders\":[{{\"name\":\"exact subfolder name\",\"risk\":\"baixo\"|\"medio\"|\"alto\",\"reason\":\"short explanation in {lang}\",\"safeToClean\":true|false}}]}}\n\
         Rules: keep [rule:alto] subfolders as alto and safeToClean=false. Never guess baixo if uncertain.\n\n\
         Folder: {} ({})\nCategory: {}\nTotal: {} | Files: {} | Age: {}d\nTop extensions: {}\nObserved subfolders:\n{}",
        input.name,
        input.relative_path,
        input.category,
        format_mb_gb(input.size_bytes),
        input.file_count,
        input.days_since_modified,
        ext_summary,
        subfolder_lines
    )
}

#[must_use]
fn ollama_batch_num_predict(item_count: usize) -> u32 {
    u32::try_from(item_count)
        .unwrap_or(u32::MAX)
        .saturating_mul(OLLAMA_BATCH_TOKENS_PER_ITEM)
        .clamp(OLLAMA_BATCH_MIN_NUM_PREDICT, OLLAMA_BATCH_MAX_NUM_PREDICT)
}

pub(crate) fn build_batch_metadata_prompt(
    items: &[BatchAiItem<'_>],
    language: AppLanguage,
) -> String {
    let lang = language.prompt_name();
    let mut prompt = String::with_capacity(512 + items.len() * 256);
    let _ = writeln!(
        prompt,
        "Analyze these macOS directories using ONLY the observed filesystem evidence below. \
         Write every reason as 1 short sentence in {lang}, citing observed subfolder names when present. \
         Rules: keep [rule:alto] subfolders as alto with safe_to_clean=false. Never guess baixo if uncertain. \
         Return a single JSON object:\n\
         {{\"results\":[{{\"key\":\"...\",\"risk\":\"baixo\"|\"medio\"|\"alto\",\"reason\":\"short 1-sentence reason in {lang}\",\"subfolders\":[{{\"name\":\"...\",\"risk\":\"baixo\"|\"medio\"|\"alto\",\"reason\":\"short reason in {lang}\",\"safe_to_clean\":true|false}}]}}]}}\n"
    );

    for item in items {
        let input = item.input;
        let _ = writeln!(
            prompt,
            "- key={} | name={} | path={} | cat={} | size={} | files={} | age={}d",
            item.key,
            input.name,
            input.relative_path,
            input.category,
            format_mb_gb(input.size_bytes),
            input.file_count,
            input.days_since_modified,
        );

        if !input.subfolders.is_empty() {
            let subs = input
                .subfolders
                .iter()
                .take(BATCH_MAX_SUBFOLDERS)
                .map(|sub| {
                    let tag = match sub.known_risk {
                        Some(RiskLevel::Baixo) => "rule:baixo",
                        Some(RiskLevel::Medio) => "rule:medio",
                        Some(RiskLevel::Alto) => "rule:alto",
                        None => "unknown",
                    };
                    format!(
                        "{} ({}, {} files, {}d, {})",
                        sub.name,
                        format_mb_gb(sub.size_bytes),
                        sub.file_count,
                        sub.days_since_modified,
                        tag
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            let _ = writeln!(prompt, "  subfolders: {subs}");
        }

        if !input.extensions.is_empty() {
            let exts = input
                .extensions
                .iter()
                .take(BATCH_MAX_EXTENSIONS)
                .map(|ext| {
                    format!(
                        "{} ({}, {} files)",
                        ext.ext,
                        format_mb_gb(ext.size_bytes),
                        ext.file_count
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(prompt, "  extensions: {exts}");
        }
    }

    prompt
}

fn format_mb_gb(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    #[expect(clippy::cast_precision_loss, reason = "prompt display only")]
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else {
        format!("{:.0} MB", (b / MIB).max(1.0))
    }
}

fn model_matches(installed: &str, requested: &str) -> bool {
    let req = requested.trim();
    installed == req
        || installed
            .strip_suffix(":latest")
            .is_some_and(|base| base == req)
}

fn strip_think_blocks(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let mut out = String::with_capacity(raw.len());
    let mut cursor = 0_usize;

    while let Some(rel_start) = lower[cursor..].find("<think>") {
        let start = cursor + rel_start;
        out.push_str(&raw[cursor..start]);
        let search_from = start + "<think>".len();
        if let Some(rel_end) = lower[search_from..].find("</think>") {
            cursor = search_from + rel_end + "</think>".len();
        } else {
            cursor = search_from;
            break;
        }
    }
    out.push_str(&raw[cursor..]);
    out
}

fn clean_model_json_output(raw: &str) -> String {
    let without_think = strip_think_blocks(raw);
    let trimmed = without_think.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```JSON"))
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed);
    unfenced
        .strip_suffix("```")
        .unwrap_or(unfenced)
        .trim()
        .to_string()
}

fn parse_risk_level_fallback(raw: Option<&str>) -> RiskLevel {
    let Some(value) = raw.map(str::trim) else {
        return RiskLevel::Medio;
    };
    match value.to_lowercase().as_str() {
        "baixo" | "low" | "safe" => RiskLevel::Baixo,
        "medio" | "médio" | "medium" | "moderate" => RiskLevel::Medio,
        "alto" | "high" | "caution" => RiskLevel::Alto,
        _ => RiskLevel::Medio,
    }
}

fn parse_classification_json(raw: &str) -> Option<AiClassification> {
    let cleaned = clean_model_json_output(raw);

    let parsed: RawAiClassification = serde_json::from_str(&cleaned).ok().or_else(|| {
        find_json_objects(&cleaned)
            .into_iter()
            .find_map(|slice| serde_json::from_str::<RawAiClassification>(slice).ok())
    })?;
    let reason = parsed.reason.trim();
    if reason.is_empty() {
        return None;
    }

    let subfolders = parsed
        .subfolders
        .into_iter()
        .filter(|sub| !sub.name.trim().is_empty() && !sub.reason.trim().is_empty())
        .map(|sub| AiSubfolderVerdict {
            name: sub.name.trim().to_string(),
            risk: sub.risk,
            reason: sub.reason.trim().to_string(),
            safe_to_clean: sub.safe_to_clean && matches!(sub.risk, RiskLevel::Baixo),
        })
        .collect();

    Some(AiClassification {
        risk: parsed.risk,
        reason: reason.to_string(),
        subfolders,
    })
}

fn extract_batch_entries(cleaned: &str) -> Option<Vec<serde_json::Value>> {
    if let Ok(parsed) = serde_json::from_str::<RawBatchResponse>(cleaned) {
        return Some(parsed.results);
    }
    if let Ok(array) = serde_json::from_str::<Vec<serde_json::Value>>(cleaned) {
        return Some(array);
    }
    if let Some(parsed) = find_json_objects(cleaned)
        .into_iter()
        .find_map(|slice| serde_json::from_str::<RawBatchResponse>(slice).ok())
    {
        return Some(parsed.results);
    }
    find_json_arrays(cleaned)
        .into_iter()
        .find_map(|slice| serde_json::from_str::<Vec<serde_json::Value>>(slice).ok())
}

/// Parses a single-request batched AI JSON response into a key-indexed classification map.
#[must_use]
pub fn parse_batch_classification_json(raw: &str) -> HashMap<String, AiClassification> {
    let cleaned = clean_model_json_output(raw);
    let Some(raw_entries) = extract_batch_entries(&cleaned) else {
        return HashMap::new();
    };

    let mut results = HashMap::with_capacity(raw_entries.len());
    for entry_val in raw_entries {
        let Ok(entry) = serde_json::from_value::<RawBatchEntry>(entry_val) else {
            continue;
        };
        let key = entry.key.trim();
        let reason = entry.reason.trim();
        if key.is_empty() || reason.is_empty() {
            continue;
        }

        let risk = parse_risk_level_fallback(entry.risk.as_deref());
        let subfolders = entry
            .subfolders
            .into_iter()
            .filter_map(|sub_val| {
                let sub = serde_json::from_value::<RawBatchSubfolderVerdict>(sub_val).ok()?;
                let name = sub.name.trim();
                let sub_reason = sub.reason.trim();
                if name.is_empty() || sub_reason.is_empty() {
                    return None;
                }
                let sub_risk = parse_risk_level_fallback(sub.risk.as_deref());
                Some(AiSubfolderVerdict {
                    name: name.to_string(),
                    risk: sub_risk,
                    reason: sub_reason.to_string(),
                    safe_to_clean: sub.safe_to_clean && matches!(sub_risk, RiskLevel::Baixo),
                })
            })
            .collect();

        results.insert(
            key.to_string(),
            AiClassification {
                risk,
                reason: reason.to_string(),
                subfolders,
            },
        );
    }

    results
}

fn find_json_objects(input: &str) -> Vec<&str> {
    find_json_containers(input, '{', '}')
}

fn find_json_arrays(input: &str) -> Vec<&str> {
    find_json_containers(input, '[', ']')
}

fn find_json_containers(input: &str, open: char, close: char) -> Vec<&str> {
    let mut results = Vec::new();
    let mut depth = 0_usize;
    let mut start: Option<usize> = None;
    let mut in_string = false;
    let mut escaped = false;

    for (idx, ch) in input.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        if ch == '"' {
            if depth > 0 {
                in_string = true;
            }
        } else if ch == open {
            if depth == 0 {
                start = Some(idx);
            }
            depth += 1;
        } else if ch == close && depth > 0 {
            depth -= 1;
            if depth == 0 {
                if let Some(begin) = start.take() {
                    results.push(&input[begin..=idx]);
                }
            }
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_and_https_validations_enforce_security_boundaries() {
        assert!(validate_loopback_endpoint("http://127.0.0.1:11434").is_ok());
        assert!(validate_loopback_endpoint("http://localhost:11434").is_ok());
        assert!(validate_loopback_endpoint("http://[::1]:11434").is_ok());
        assert!(validate_loopback_endpoint("https://api.example.com").is_err());
        assert!(validate_loopback_endpoint("http://192.168.1.50:11434").is_err());

        assert!(validate_https_endpoint("https://api.openai.com/v1/chat/completions").is_ok());
        assert!(validate_https_endpoint("http://api.openai.com/v1/chat/completions").is_err());
    }

    #[test]
    fn resolve_ollama_model_handles_auto_exact_and_missing_fallback() {
        let installed = vec!["qwen3:8b".to_string(), "mistral:latest".to_string()];

        assert_eq!(
            resolve_ollama_model(&installed, "auto").as_deref(),
            Some("qwen3:8b")
        );
        assert_eq!(
            resolve_ollama_model(&installed, "mistral").as_deref(),
            Some("mistral:latest")
        );
        assert_eq!(
            resolve_ollama_model(&installed, "llama3.2:3b").as_deref(),
            Some("qwen3:8b")
        );
        assert_eq!(resolve_ollama_model(&[], "qwen3:8b"), None);
    }

    #[test]
    fn validate_config_checks_provider_requirements_and_debug_redacts_key() {
        let mut cfg = AiConfig {
            provider: AiProvider::ExternalApi,
            external_api_key: "sk-secret-value".to_string(),
            ..AiConfig::default()
        };
        assert!(validate_config(&cfg).is_ok());
        assert!(!format!("{cfg:?}").contains("sk-secret-value"));
        assert!(format!("{cfg:?}").contains("[REDACTED]"));

        cfg.external_api_key.clear();
        assert!(validate_config(&cfg).is_err());

        cfg.provider = AiProvider::Ollama;
        cfg.ollama_model.clear();
        assert!(validate_config(&cfg).is_ok());

        cfg.provider = AiProvider::Disabled;
        assert!(validate_config(&cfg).is_ok());

        cfg.min_mb = 0;
        assert!(validate_config(&cfg).is_err());
    }

    #[test]
    fn parses_structured_subfolder_json_and_legacy_json() {
        let raw = r#"{
          "risk": "alto",
          "reason": "Steam concentra 16 GB em steamapps/common e 1.1 GB em steamapps/shadercache.",
          "subfolders": [
            {"name": "steamapps/common", "risk": "alto", "reason": "Jogos instalados.", "safeToClean": false},
            {"name": "steamapps/shadercache", "risk": "baixo", "reason": "Cache de shaders.", "safeToClean": true}
          ]
        }"#;
        let parsed = parse_classification_json(raw).expect("valid structured json");
        assert_eq!(parsed.risk, RiskLevel::Alto);
        assert_eq!(parsed.subfolders.len(), 2);
        assert!(!parsed.subfolders[0].safe_to_clean);
        assert!(parsed.subfolders[1].safe_to_clean);

        let fenced = "```json\n{\"risk\":\"medio\",\"reason\":\"Dados de build.\"}\n```";
        let parsed_fenced = parse_classification_json(fenced).expect("valid fenced json");
        assert_eq!(parsed_fenced.risk, RiskLevel::Medio);
        assert!(parsed_fenced.subfolders.is_empty());

        assert!(parse_classification_json(r#"{"risk":"unknown","reason":"x"}"#).is_none());

        let with_preamble = "<think>checking {cache}</think> {\"risk\":\"medio\",\"reason\":\"Pasta \\\"ação\\\" {1} 🚀\",\"subfolders\":[]}";
        let parsed_preamble =
            parse_classification_json(with_preamble).expect("extracts second valid json object");
        assert_eq!(parsed_preamble.risk, RiskLevel::Medio);
        assert!(parsed_preamble.reason.contains("ação"));

        assert!(parse_classification_json(r#"{"risk":"baixo""#).is_none());
    }

    #[test]
    fn ai_cache_handles_eviction_model_keys_and_subitem_invalidation() {
        let mut cache = AiClassificationCache::default();
        let sample = AiClassification {
            risk: RiskLevel::Medio,
            reason: "Cache de testes.".to_string(),
            subfolders: vec![],
        };

        for idx in 0..MAX_AI_CACHE_ENTRIES {
            let path = format!("/Users/tester/Library/Caches/App{idx}");
            cache.insert(
                AiCacheKey {
                    folder_path: &path,
                    language: AppLanguage::En,
                    provider: AiProvider::Ollama,
                    model: "qwen3:8b",
                    size_bytes: 10_000_000,
                    file_count: 50,
                },
                sample.clone(),
            );
        }
        assert_eq!(cache.entries.len(), MAX_AI_CACHE_ENTRIES);

        cache.insert(
            AiCacheKey {
                folder_path: "/Users/tester/Library/Caches/App0",
                language: AppLanguage::En,
                provider: AiProvider::Ollama,
                model: "qwen3:8b",
                size_bytes: 10_000_000,
                file_count: 50,
            },
            sample.clone(),
        );
        assert_eq!(cache.entries.len(), MAX_AI_CACHE_ENTRIES);

        assert!(cache
            .get(AiCacheKey {
                folder_path: "/Users/tester/Library/Caches/App0",
                language: AppLanguage::En,
                provider: AiProvider::ExternalApi,
                model: "gpt-4o-mini",
                size_bytes: 10_000_000,
                file_count: 50,
            })
            .is_none());

        cache.remove_path("/Users/tester/Library/Caches/App0/subcache");
        assert!(cache
            .get(AiCacheKey {
                folder_path: "/Users/tester/Library/Caches/App0",
                language: AppLanguage::En,
                provider: AiProvider::Ollama,
                model: "qwen3:8b",
                size_bytes: 10_000_000,
                file_count: 50,
            })
            .is_none());
    }

    #[test]
    fn disabled_ai_returns_offline_without_network() {
        let client = AiClient::new().expect("client builds");
        let cfg = AiConfig {
            provider: AiProvider::Disabled,
            ..AiConfig::default()
        };
        let status = tauri::async_runtime::block_on(client.check_availability(&cfg));
        assert!(!status.available);
    }

    #[test]
    fn legacy_config_deserializes_with_defaults_and_normalizes_ignored_paths() {
        assert_eq!(AppLanguage::default(), AppLanguage::En);
        assert_eq!(ScanProfile::default(), ScanProfile::Full);
        let default_cfg = AiConfig::default();
        assert_eq!(default_cfg.language, AppLanguage::En);
        assert!(!default_cfg.dev_tools_enabled);
        assert_eq!(default_cfg.scan_profile, ScanProfile::Full);
        assert!(format!("{default_cfg:?}").contains("scan_profile: Full"));

        let legacy_json = r#"{
            "provider": "ollama",
            "minMb": 25,
            "ollamaEndpoint": "http://127.0.0.1:11434",
            "ollamaModel": "auto",
            "externalEndpoint": "https://api.openai.com/v1/chat/completions",
            "externalModel": "gpt-4o-mini",
            "externalApiKey": "",
            "timeoutMs": 20000
        }"#;
        let parsed: AiConfig = serde_json::from_str(legacy_json).expect("legacy json parses");
        assert_eq!(parsed.language, AppLanguage::En);
        assert!(parsed.ignored_paths.is_empty());
        assert!(parsed.low_disk_alert_enabled);
        assert!(parsed.dev_project_roots.is_empty());
        assert!(!parsed.dev_roots_initialized);
        assert!(!parsed.dev_tools_enabled);
        assert_eq!(parsed.scan_profile, ScanProfile::Full);

        let fast_json = r#"{
            "provider": "ollama",
            "minMb": 25,
            "ollamaEndpoint": "http://127.0.0.1:11434",
            "ollamaModel": "auto",
            "externalEndpoint": "https://api.openai.com/v1/chat/completions",
            "externalModel": "gpt-4o-mini",
            "externalApiKey": "",
            "timeoutMs": 20000,
            "scanProfile": "fast"
        }"#;
        let parsed_fast: AiConfig = serde_json::from_str(fast_json).expect("fast json parses");
        assert_eq!(parsed_fast.scan_profile, ScanProfile::Fast);

        let normalized = normalize_ignored_paths(&[
            "  /Users/tester/Library/Caches/Steam/  ".to_string(),
            "/users/tester/library/caches/steam".to_string(),
            "relative/path".to_string(),
            String::new(),
            "/Users/tester/.ollama/models".to_string(),
        ]);
        assert_eq!(
            normalized,
            vec![
                "/Users/tester/Library/Caches/Steam".to_string(),
                "/Users/tester/.ollama/models".to_string(),
            ]
        );
    }

    #[test]
    fn parses_batch_classification_json_with_think_fences_partial_results_and_risk_fallback() {
        let with_think_and_fence = r#"<think>Inspecting {"results": []} scratchpad before answering.</think>
```json
{
  "results": [
    {
      "key": "folder-a",
      "risk": "baixo",
      "reason": "Temporary shader cache that regenerates on launch.",
      "subfolders": [
        {"name": "shadercache", "risk": "baixo", "reason": "Compiled GPU shaders.", "safe_to_clean": true},
        {"name": "saves", "risk": "alto", "reason": "User save data.", "safe_to_clean": true}
      ]
    },
    {
      "key": "folder-b",
      "risk": "unrecognized-level",
      "reason": "Mixed plugin artifacts with unclear ownership.",
      "subfolders": [
        {"name": "tmp", "risk": "bogus", "reason": "Unknown temp files.", "safe_to_clean": true}
      ]
    },
    {
      "key": "",
      "risk": "baixo",
      "reason": "Missing key should be skipped."
    },
    {
      "key": "folder-empty-reason",
      "risk": "alto",
      "reason": "   "
    },
    "malformed-entry"
  ]
}
```"#;

        let parsed = parse_batch_classification_json(with_think_and_fence);
        assert_eq!(parsed.len(), 2);

        let folder_a = parsed.get("folder-a").expect("folder-a present");
        assert_eq!(folder_a.risk, RiskLevel::Baixo);
        assert_eq!(folder_a.subfolders.len(), 2);
        assert!(folder_a.subfolders[0].safe_to_clean);
        assert!(!folder_a.subfolders[1].safe_to_clean);

        let folder_b = parsed.get("folder-b").expect("folder-b present");
        assert_eq!(folder_b.risk, RiskLevel::Medio);
        assert_eq!(folder_b.subfolders.len(), 1);
        assert_eq!(folder_b.subfolders[0].risk, RiskLevel::Medio);
        assert!(!folder_b.subfolders[0].safe_to_clean);

        let bare_fenced = "```\n{\"results\":[{\"key\":\"k1\",\"risk\":\"high\",\"reason\":\"Contains user databases.\"}]}\n```";
        let parsed_fenced = parse_batch_classification_json(bare_fenced);
        assert_eq!(parsed_fenced.len(), 1);
        assert_eq!(parsed_fenced["k1"].risk, RiskLevel::Alto);

        assert!(parse_batch_classification_json("not json at all").is_empty());
        assert!(
            parse_batch_classification_json(r#"{"results": [{"key": "only-bad"}]}"#).is_empty()
        );
    }

    #[test]
    fn batch_prompt_caps_evidence_and_disabled_batch_skips_network() {
        let subfolders = [
            AiSubfolderEvidence {
                name: "sub1",
                size_bytes: 50_000_000,
                file_count: 10,
                days_since_modified: 2,
                known_risk: Some(RiskLevel::Baixo),
            },
            AiSubfolderEvidence {
                name: "sub2",
                size_bytes: 40_000_000,
                file_count: 9,
                days_since_modified: 3,
                known_risk: Some(RiskLevel::Medio),
            },
            AiSubfolderEvidence {
                name: "sub3",
                size_bytes: 30_000_000,
                file_count: 8,
                days_since_modified: 4,
                known_risk: Some(RiskLevel::Alto),
            },
            AiSubfolderEvidence {
                name: "sub4",
                size_bytes: 20_000_000,
                file_count: 7,
                days_since_modified: 5,
                known_risk: None,
            },
            AiSubfolderEvidence {
                name: "sub5_omitted",
                size_bytes: 10_000_000,
                file_count: 6,
                days_since_modified: 6,
                known_risk: None,
            },
        ];
        let extensions = [
            AiExtensionEvidence {
                ext: ".cache",
                size_bytes: 50_000_000,
                file_count: 50,
            },
            AiExtensionEvidence {
                ext: ".log",
                size_bytes: 40_000_000,
                file_count: 40,
            },
            AiExtensionEvidence {
                ext: ".tmp",
                size_bytes: 30_000_000,
                file_count: 30,
            },
            AiExtensionEvidence {
                ext: ".bin",
                size_bytes: 20_000_000,
                file_count: 20,
            },
            AiExtensionEvidence {
                ext: ".omitted",
                size_bytes: 10_000_000,
                file_count: 10,
            },
        ];
        let items = [BatchAiItem {
            key: "item-1",
            input: AiMetadataInput {
                name: "SampleApp",
                relative_path: "~/Library/Caches/SampleApp",
                category: "User Cache",
                size_bytes: 150_000_000,
                file_count: 150,
                days_since_modified: 12,
                language: AppLanguage::En,
                subfolders: &subfolders,
                extensions: &extensions,
            },
        }];

        let prompt = build_batch_metadata_prompt(&items, AppLanguage::En);
        assert!(prompt.contains("key=item-1"));
        assert!(prompt.contains("sub4"));
        assert!(!prompt.contains("sub5_omitted"));
        assert!(prompt.contains(".bin"));
        assert!(!prompt.contains(".omitted"));

        let client = AiClient::new().expect("client builds");
        let disabled_cfg = AiConfig {
            provider: AiProvider::Disabled,
            ..AiConfig::default()
        };
        let disabled_res = tauri::async_runtime::block_on(client.classify_metadata_batch(
            &disabled_cfg,
            None,
            &items,
        ));
        assert!(disabled_res.is_empty());

        let empty_res = tauri::async_runtime::block_on(client.classify_metadata_batch(
            &AiConfig::default(),
            Some("qwen3:8b"),
            &[],
        ));
        assert!(empty_res.is_empty());
    }

    #[test]
    fn parses_bare_top_level_json_array_and_scales_batch_num_predict() {
        let bare_array = r#"[
            {"key": "0", "risk": "baixo", "reason": "Regenerable shader cache."},
            {"key": "1", "risk": "médio", "reason": "Mixed build artifacts."}
        ]"#;
        let parsed = parse_batch_classification_json(bare_array);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed["0"].risk, RiskLevel::Baixo);
        assert_eq!(parsed["1"].risk, RiskLevel::Medio);

        let wrapped_array = "<think>drafting</think> Here is the result:\n```json\n[{\"key\":\"2\",\"risk\":\"alto\",\"reason\":\"Local user database.\"}]\n```";
        let parsed_wrapped = parse_batch_classification_json(wrapped_array);
        assert_eq!(parsed_wrapped.len(), 1);
        assert_eq!(parsed_wrapped["2"].risk, RiskLevel::Alto);

        let single_accented =
            parse_classification_json(r#"{"risk":"médio","reason":"Cache parcial."}"#)
                .expect("accented médio parses in single classification");
        assert_eq!(single_accented.risk, RiskLevel::Medio);

        assert_eq!(ollama_batch_num_predict(1), 512);
        assert_eq!(ollama_batch_num_predict(2), 640);
        assert_eq!(ollama_batch_num_predict(8), 2_560);
        assert_eq!(ollama_batch_num_predict(16), 2_560);
    }
}
