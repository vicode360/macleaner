//! Cleaning rules and SIP-protected path filters for macOS.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ai::AppLanguage;
const KNOWN_RULES_TOML: &str = include_str!("../rules/known.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    #[serde(alias = "safe", alias = "low")]
    Baixo,
    #[serde(alias = "moderate", alias = "medium", alias = "médio")]
    Medio,
    #[serde(alias = "caution", alias = "high")]
    Alto,
}

#[derive(Debug, Error)]
pub enum RuleError {
    #[error("could not resolve user home directory")]
    MissingHomeDir,
    #[error("failed to parse rules configuration: {0}")]
    Parse(#[from] toml::de::Error),
}

#[derive(Debug, Deserialize)]
struct RawRulesFile {
    protected: RawProtectedConfig,
    #[serde(default)]
    rule: Vec<RawRuleEntry>,
}

#[derive(Debug, Deserialize)]
struct RawProtectedConfig {
    #[serde(default)]
    sip_prefixes: Vec<String>,
    #[serde(default)]
    tcc_user_paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawRuleEntry {
    id: String,
    name: String,
    category: String,
    patterns: Vec<String>,
    risk: RiskLevel,
    reason: String,
    #[serde(default)]
    reason_pt_br: String,
    #[serde(default)]
    reason_es: String,
    #[serde(default)]
    selected_by_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownRule {
    pub id: String,
    pub name: String,
    pub category: String,
    patterns: Vec<Vec<String>>,
    pub risk: RiskLevel,
    pub reason: String,
    pub reason_pt_br: String,
    pub reason_es: String,
    pub selected_by_default: bool,
}

impl KnownRule {
    /// Returns the rule explanation localized for `language`, falling back to English.
    #[must_use]
    pub fn localized_reason(&self, language: AppLanguage) -> &str {
        match language {
            AppLanguage::En => &self.reason,
            AppLanguage::PtBr => {
                if self.reason_pt_br.is_empty() {
                    &self.reason
                } else {
                    &self.reason_pt_br
                }
            }
            AppLanguage::Es => {
                if self.reason_es.is_empty() {
                    &self.reason
                } else {
                    &self.reason_es
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct RuleEngine {
    home_dir: PathBuf,
    canonical_home_dir: Option<PathBuf>,
    protected_prefixes: Vec<PathBuf>,
    rules: Vec<KnownRule>,
}

impl RuleEngine {
    /// Loads the embedded macOS cleanup rules using the current user's home directory.
    ///
    /// # Errors
    /// Returns [`RuleError::MissingHomeDir`] if the home directory cannot be resolved,
    /// or [`RuleError::Parse`] if the embedded TOML is malformed.
    pub fn load_default() -> Result<Self, RuleError> {
        let home_dir = dirs::home_dir().ok_or(RuleError::MissingHomeDir)?;
        Ok(Self::from_toml_str(KNOWN_RULES_TOML, &home_dir)?)
    }

    /// Parses rules and protected prefixes from a TOML string relative to `home_dir`.
    ///
    /// # Errors
    /// Returns an error if `toml_str` is invalid TOML or missing required fields.
    pub fn from_toml_str(toml_str: &str, home_dir: &Path) -> Result<Self, toml::de::Error> {
        let raw: RawRulesFile = toml::from_str(toml_str)?;
        let normalized_home = normalize_path(home_dir);
        let canonical_home_dir = fs::canonicalize(home_dir)
            .ok()
            .map(|p| normalize_path(&p))
            .filter(|canonical| !paths_equal_platform(canonical, &normalized_home));

        let mut protected_prefixes: Vec<PathBuf> = Vec::new();
        let mut push_unique = |path: PathBuf| {
            let norm = normalize_path(&path);
            if !protected_prefixes
                .iter()
                .any(|existing| paths_equal_platform(existing, &norm))
            {
                protected_prefixes.push(norm);
            }
        };

        for entry in &raw.protected.sip_prefixes {
            push_unique(expand_tilde(entry, &normalized_home));
            if let Some(ref canonical_home) = canonical_home_dir {
                if entry == "~" || entry.starts_with("~/") {
                    push_unique(expand_tilde(entry, canonical_home));
                }
            }
        }
        for entry in &raw.protected.tcc_user_paths {
            push_unique(expand_tilde(entry, &normalized_home));
            if let Some(ref canonical_home) = canonical_home_dir {
                push_unique(expand_tilde(entry, canonical_home));
            }
        }

        let rules = raw
            .rule
            .into_iter()
            .map(|entry| KnownRule {
                id: entry.id,
                name: entry.name,
                category: entry.category,
                patterns: entry
                    .patterns
                    .into_iter()
                    .map(|p| split_pattern_components(&p))
                    .filter(|parts| !parts.is_empty())
                    .collect(),
                risk: entry.risk,
                reason: entry.reason,
                reason_pt_br: entry.reason_pt_br,
                reason_es: entry.reason_es,
                selected_by_default: entry.selected_by_default,
            })
            .collect();

        Ok(Self {
            home_dir: normalized_home,
            canonical_home_dir,
            protected_prefixes,
            rules,
        })
    }

    #[must_use]
    pub fn home_dir(&self) -> &Path {
        &self.home_dir
    }

    #[must_use]
    pub fn is_protected_normalized(&self, path: &Path) -> bool {
        if has_relative_components(path) {
            return self.matches_protected(&normalize_path(path));
        }
        self.matches_protected(path)
    }

    #[must_use]
    pub fn is_protected_path(&self, path: &Path) -> bool {
        let normalized = normalize_path(path);
        if self.matches_protected(&normalized) {
            return true;
        }

        if let Ok(canonical) = fs::canonicalize(&normalized) {
            if self.matches_protected(&canonical) {
                return true;
            }
        }

        false
    }

    #[must_use]
    pub fn classify_path(&self, path: &Path) -> Option<&KnownRule> {
        let owned;
        let target = if has_relative_components(path) {
            owned = normalize_path(path);
            owned.as_path()
        } else {
            path
        };

        let last_component = target.components().rev().find_map(|c| match c {
            Component::Normal(part) => Some(part),
            _ => None,
        })?;

        let mut best: Option<(usize, &KnownRule)> = None;
        for rule in &self.rules {
            for pattern in &rule.patterns {
                let Some(last_pat) = pattern.last() else {
                    continue;
                };
                if !os_str_eq_lower(last_component, last_pat) {
                    continue;
                }
                if pattern.len() <= best.map_or(0, |(len, _)| len) {
                    continue;
                }
                if path_ends_with_pattern(target, pattern) {
                    best = Some((pattern.len(), rule));
                }
            }
        }

        best.map(|(_, rule)| rule)
    }

    #[must_use]
    pub fn is_protected_or_ancestor(&self, path: &Path) -> bool {
        let normalized = normalize_path(path);
        if self.matches_protected(&normalized) || self.matches_protected_ancestor(&normalized) {
            return true;
        }

        if let Ok(canonical) = fs::canonicalize(&normalized) {
            if self.matches_protected(&canonical) || self.matches_protected_ancestor(&canonical) {
                return true;
            }
        }

        false
    }

    fn matches_protected(&self, candidate: &Path) -> bool {
        if candidate == Path::new("/")
            || paths_equal_platform(candidate, &self.home_dir)
            || self
                .canonical_home_dir
                .as_deref()
                .is_some_and(|canonical_home| paths_equal_platform(candidate, canonical_home))
        {
            return true;
        }

        self.protected_prefixes
            .iter()
            .any(|prefix| path_starts_with_platform(candidate, prefix))
    }

    fn matches_protected_ancestor(&self, candidate: &Path) -> bool {
        self.protected_prefixes
            .iter()
            .any(|prefix| path_starts_with_platform(prefix, candidate))
    }
}

#[must_use]
const fn pick_localized(
    language: AppLanguage,
    en: &'static str,
    pt_br: &'static str,
    es: &'static str,
) -> &'static str {
    match language {
        AppLanguage::En => en,
        AppLanguage::PtBr => pt_br,
        AppLanguage::Es => es,
    }
}

/// Classifies a relative subfolder path inside a scanned container deterministically in English.
#[must_use]
pub fn classify_subpath(sub_rel_name: &str) -> Option<(RiskLevel, &'static str, bool)> {
    classify_subpath_localized(sub_rel_name, AppLanguage::En)
}

/// Classifies a relative subfolder path inside a scanned container with localized explanations.
#[must_use]
pub fn classify_subpath_localized(
    sub_rel_name: &str,
    language: AppLanguage,
) -> Option<(RiskLevel, &'static str, bool)> {
    let parts: Vec<String> = sub_rel_name
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .map(str::to_lowercase)
        .collect();

    if parts.is_empty() {
        return None;
    }

    if parts
        .windows(2)
        .any(|w| w[0] == "steamapps" && w[1] == "common")
    {
        return Some((
            RiskLevel::Alto,
            pick_localized(
                language,
                "Installed Steam games; removing them requires re-downloading everything.",
                "Jogos instalados da Steam; remover exige baixar tudo novamente.",
                "Juegos instalados de Steam; eliminarlos requiere volver a descargar todo.",
            ),
            false,
        ));
    }

    for part in &parts {
        match part.as_str() {
            "workshop" => {
                return Some((
                    RiskLevel::Alto,
                    pick_localized(
                        language,
                        "Workshop mods and content; review before removing.",
                        "Mods e conteúdo do Workshop; revise antes de remover.",
                        "Mods y contenido de Workshop; revisa antes de eliminar.",
                    ),
                    false,
                ));
            }
            "userdata" => {
                return Some((
                    RiskLevel::Alto,
                    pick_localized(
                        language,
                        "Local saves, profiles, and user settings.",
                        "Saves locais, perfis e configurações do usuário.",
                        "Partidas guardadas, perfiles y ajustes locales del usuario.",
                    ),
                    false,
                ));
            }
            "saves" | "savegames" => {
                return Some((
                    RiskLevel::Alto,
                    pick_localized(
                        language,
                        "Game or application save files.",
                        "Arquivos de salvamento de jogos ou aplicativos.",
                        "Archivos de guardado de juegos o aplicaciones.",
                    ),
                    false,
                ));
            }
            "profiles" => {
                return Some((
                    RiskLevel::Alto,
                    pick_localized(
                        language,
                        "Local profiles storing user preferences and sessions.",
                        "Perfis locais com preferências e sessões do usuário.",
                        "Perfiles locales con preferencias y sesiones del usuario.",
                    ),
                    false,
                ));
            }
            "databases" | "indexeddb" | "local storage" => {
                return Some((
                    RiskLevel::Alto,
                    pick_localized(
                        language,
                        "Local application state database.",
                        "Banco de dados local de estado do aplicativo.",
                        "Base de datos local de estado de la aplicación.",
                    ),
                    false,
                ));
            }
            "backups" | "projects" | "repositories" => {
                return Some((
                    RiskLevel::Alto,
                    pick_localized(
                        language,
                        "Local user projects or backups.",
                        "Projetos ou cópias de segurança locais do usuário.",
                        "Proyectos o copias de seguridad locales del usuario.",
                    ),
                    false,
                ));
            }
            _ => {}
        }
    }

    for part in parts.iter().rev() {
        match part.as_str() {
            "shadercache" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "Compiled shader cache; recreated when launching the game or app.",
                        "Cache de shaders compilados; recriado ao abrir o jogo ou app.",
                        "Caché de shaders compilados; se recrea al abrir el juego o la app.",
                    ),
                    true,
                ));
            }
            "gpucache" | "dawncache" | "grshadercache" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "GPU graphics cache automatically recreated by the app.",
                        "Cache gráfico de GPU recriado automaticamente pelo app.",
                        "Caché gráfica de GPU recreada automáticamente por la app.",
                    ),
                    true,
                ));
            }
            "code cache" | "scriptcache" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "Compiled script cache; safe to remove.",
                        "Cache de scripts compilados; seguro para remover.",
                        "Caché de scripts compilados; segura para eliminar.",
                    ),
                    true,
                ));
            }
            "httpcache" | "webcache" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "HTTP request cache and temporary media.",
                        "Cache de requisições HTTP e mídia temporária.",
                        "Caché de solicitudes HTTP y archivos multimedia temporales.",
                    ),
                    true,
                ));
            }
            "appcache" | "cache" | "caches" | "cache_data" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "Temporary cache recreated by the application when needed.",
                        "Cache temporário recriado pelo aplicativo quando necessário.",
                        "Caché temporal recreada por la aplicación cuando sea necesario.",
                    ),
                    true,
                ));
            }
            "logs" | "log" | "crashpad" | "crashes" | "crashreports" | "diagnosticreports" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "Old diagnostic logs and crash reports.",
                        "Registros antigos de diagnóstico e relatórios de falha.",
                        "Registros antiguos de diagnóstico e informes de fallos.",
                    ),
                    true,
                ));
            }
            "tmp" | "temp" | "downloading" | "updates" | "installers" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "Temporary download or update files.",
                        "Arquivos temporários de download ou atualização.",
                        "Archivos temporales de descarga o actualización.",
                    ),
                    true,
                ));
            }
            "cacheddata" | "cachedextensionvsixs" | "crashreporter" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "Temporary cache or crash reports recreated by the app.",
                        "Cache temporário ou relatórios de falha recriados pelo app.",
                        "Caché temporal o informes de fallos recreados por la app.",
                    ),
                    true,
                ));
            }
            "node_modules" | "target" | ".venv" | "deriveddata" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "Project dependencies or regenerable build artifacts.",
                        "Dependências ou artefatos de build regeneráveis pelo projeto.",
                        "Dependencias o artefactos de compilación regenerables del proyecto.",
                    ),
                    true,
                ));
            }
            "ios devicesupport"
            | "watchos devicesupport"
            | "tvos devicesupport"
            | "visionos devicesupport" => {
                return Some((
                    RiskLevel::Baixo,
                    pick_localized(
                        language,
                        "Old Xcode debug symbols; recreated when reconnecting the device.",
                        "Símbolos de depuração antigos do Xcode; recriados ao reconectar o aparelho.",
                        "Símbolos de depuración antiguos de Xcode; se recrean al reconectar el dispositivo.",
                    ),
                    true,
                ));
            }
            _ => {}
        }
    }

    None
}

fn has_relative_components(path: &Path) -> bool {
    path.components()
        .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
}

#[cfg(target_os = "macos")]
fn component_eq_platform(a: Component<'_>, b: Component<'_>) -> bool {
    match (a, b) {
        (Component::Normal(sa), Component::Normal(sb)) => {
            if let (Some(ta), Some(tb)) = (sa.to_str(), sb.to_str()) {
                if ta.is_ascii() && tb.is_ascii() {
                    return ta.eq_ignore_ascii_case(tb);
                }
                return ta.to_lowercase() == tb.to_lowercase();
            }
            sa.to_string_lossy().to_lowercase() == sb.to_string_lossy().to_lowercase()
        }
        _ => a == b,
    }
}

#[cfg(not(target_os = "macos"))]
fn component_eq_platform(a: Component<'_>, b: Component<'_>) -> bool {
    a == b
}

pub(crate) fn path_starts_with_platform(path: &Path, prefix: &Path) -> bool {
    let mut path_iter = path.components();
    for pref_comp in prefix.components() {
        let Some(path_comp) = path_iter.next() else {
            return false;
        };
        if !component_eq_platform(path_comp, pref_comp) {
            return false;
        }
    }
    true
}

pub(crate) fn paths_equal_platform(a: &Path, b: &Path) -> bool {
    let mut iter_a = a.components();
    let mut iter_b = b.components();
    loop {
        match (iter_a.next(), iter_b.next()) {
            (Some(ca), Some(cb)) => {
                if !component_eq_platform(ca, cb) {
                    return false;
                }
            }
            (None, None) => return true,
            _ => return false,
        }
    }
}

fn os_str_eq_lower(segment: &std::ffi::OsStr, lower_pat: &str) -> bool {
    if let Some(s) = segment.to_str() {
        if s.is_ascii() && lower_pat.is_ascii() {
            return s.eq_ignore_ascii_case(lower_pat);
        }
        return s.to_lowercase() == lower_pat;
    }
    segment.to_string_lossy().to_lowercase() == lower_pat
}

fn path_ends_with_pattern(path: &Path, pattern: &[String]) -> bool {
    let mut path_iter = path.components().rev().filter_map(|c| match c {
        Component::Normal(part) => Some(part),
        _ => None,
    });
    for pat in pattern.iter().rev() {
        let Some(seg) = path_iter.next() else {
            return false;
        };
        if !os_str_eq_lower(seg, pat) {
            return false;
        }
    }
    true
}

fn split_pattern_components(pattern: &str) -> Vec<String> {
    pattern
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn expand_tilde(raw: &str, home_dir: &Path) -> PathBuf {
    if raw == "~" {
        return home_dir.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return home_dir.join(rest);
    }
    PathBuf::from(raw)
}

#[must_use]
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    normalized.components().next_back(),
                    Some(Component::RootDir) | None
                ) {
                    normalized.pop();
                }
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}

#[must_use]
pub(crate) fn has_unsafe_raw_path_syntax(path: &Path) -> bool {
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return true;
    }
    let raw_bytes = path.as_os_str().as_encoded_bytes();
    raw_bytes.len() > 1 && raw_bytes.ends_with(b"/")
}

#[must_use]
pub(crate) fn verified_dir_under_home(canonical_home: &Path, rel: &Path) -> Option<PathBuf> {
    let mut current = canonical_home.to_path_buf();
    let mut final_is_dir = false;

    for component in rel.components() {
        match component {
            Component::Normal(part) => {
                current.push(part);
                let meta = fs::symlink_metadata(&current).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
                final_is_dir = meta.file_type().is_dir();
            }
            Component::CurDir => {}
            _ => return None,
        }
    }

    if !final_is_dir {
        return None;
    }

    let expected = normalize_path(&current);
    let canonical = fs::canonicalize(&expected).ok()?;
    paths_equal_platform(&canonical, &expected).then_some(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_engine() -> RuleEngine {
        RuleEngine::from_toml_str(KNOWN_RULES_TOML, Path::new("/Users/tester"))
            .expect("embedded known.toml should parse")
    }

    #[test]
    fn protected_paths_block_sip_tcc_and_traversal() {
        let engine = test_engine();
        assert!(engine.is_protected_path(Path::new("/System/Library/Caches")));
        assert!(engine.is_protected_path(Path::new("/usr/bin/env")));
        assert!(engine.is_protected_path(Path::new("/Users/tester/Library/Mail")));
        assert!(engine.is_protected_path(Path::new("/Users/tester/Library/Caches/../Safari")));
        assert!(engine.is_protected_path(Path::new("/Users/tester")));
        assert!(engine.is_protected_path(Path::new("/")));
    }

    #[test]
    fn classifies_all_known_heavy_macos_paths_case_insensitively() {
        let engine = test_engine();
        let cases = [
            (
                "/Users/tester/Library/Developer/Xcode/DerivedData",
                "xcode-derived-data",
                RiskLevel::Baixo,
            ),
            (
                "/Users/tester/Library/Developer/CoreSimulator/Caches",
                "coresimulator-caches",
                RiskLevel::Baixo,
            ),
            (
                "/Users/tester/Library/Caches/Homebrew",
                "homebrew",
                RiskLevel::Baixo,
            ),
            ("/Users/tester/.cache/npm", "npm", RiskLevel::Baixo),
            (
                "/Users/tester/Library/Caches/pnpm",
                "pnpm",
                RiskLevel::Baixo,
            ),
            (
                "/Users/tester/.cargo/registry",
                "cargo-registry",
                RiskLevel::Baixo,
            ),
            ("/Users/tester/Library/Caches/pip", "pip", RiskLevel::Baixo),
            (
                "/Users/tester/Library/Caches/go-build",
                "go-build",
                RiskLevel::Baixo,
            ),
            (
                "/Users/tester/Library/Caches/Google/Chrome/Default/Cache",
                "chrome-cache",
                RiskLevel::Baixo,
            ),
            (
                "/Users/tester/Library/Caches/Firefox/Profiles",
                "firefox-profiles",
                RiskLevel::Medio,
            ),
            (
                "/Users/tester/Library/Application Support/Spotify/Data",
                "spotify-data",
                RiskLevel::Baixo,
            ),
            (
                "/Users/tester/Library/Application Support/discord/Cache",
                "discord-cache",
                RiskLevel::Baixo,
            ),
            (
                "/Users/tester/Library/Application Support/Slack/Cache",
                "slack-cache",
                RiskLevel::Baixo,
            ),
            (
                "/Users/tester/.cache/huggingface/hub",
                "huggingface-hub",
                RiskLevel::Medio,
            ),
            (
                "/Users/tester/.ollama/models",
                "ollama-models",
                RiskLevel::Medio,
            ),
        ];

        for (path, expected_id, expected_risk) in cases {
            let matched = engine
                .classify_path(Path::new(path))
                .unwrap_or_else(|| panic!("expected rule match for {path}"));
            assert_eq!(matched.id, expected_id, "path {path}");
            assert_eq!(matched.risk, expected_risk, "path {path}");
        }
    }

    #[test]
    fn subpath_classifier_separates_critical_data_from_safe_caches() {
        let common = classify_subpath("steamapps/common").expect("common");
        assert_eq!(common.0, RiskLevel::Alto);
        assert!(!common.2);

        let shader = classify_subpath("steamapps/shadercache").expect("shadercache");
        assert_eq!(shader.0, RiskLevel::Baixo);
        assert!(shader.2);

        let http = classify_subpath("appcache/httpcache").expect("httpcache");
        assert_eq!(http.0, RiskLevel::Baixo);
        assert!(http.2);

        let logs = classify_subpath("logs").expect("logs");
        assert_eq!(logs.0, RiskLevel::Baixo);
        assert!(logs.2);

        let userdata = classify_subpath("userdata").expect("userdata");
        assert_eq!(userdata.0, RiskLevel::Alto);
        assert!(!userdata.2);
    }

    #[test]
    fn protected_paths_are_case_insensitive_on_macos_and_block_ancestors() {
        let engine = test_engine();
        assert!(engine.is_protected_or_ancestor(Path::new("/Users/tester/Library")));
        assert!(
            engine.is_protected_or_ancestor(Path::new("/Users/tester/Library/Application Support"))
        );
        assert!(engine.is_protected_or_ancestor(Path::new("/Users")));
        assert!(engine.is_protected_or_ancestor(Path::new("/usr")));
        assert!(engine.is_protected_or_ancestor(Path::new("/Users/tester/.ssh")));
        assert!(engine.is_protected_or_ancestor(Path::new("/Users/tester/Library/Keychains")));

        #[cfg(target_os = "macos")]
        {
            assert!(engine.is_protected_normalized(Path::new("/Users/tester/library/MAIL")));
            assert!(engine.is_protected_normalized(Path::new(
                "/Users/tester/Library/Application Support/MOBILESYNC"
            )));
        }
    }

    #[test]
    fn anchored_rules_do_not_hijack_nested_unrelated_folders() {
        let engine = test_engine();
        assert!(engine
            .classify_path(Path::new(
                "/Users/tester/Library/Application Support/GameApp/assets/uv"
            ))
            .is_none());
        assert!(engine
            .classify_path(Path::new(
                "/Users/tester/Library/Application Support/SomeApp/node_modules/npm"
            ))
            .is_none());
        assert_eq!(
            engine
                .classify_path(Path::new("/Users/tester/Library/pnpm/store"))
                .map(|r| r.id.as_str()),
            Some("pnpm")
        );
        assert_eq!(
            engine
                .classify_path(Path::new("/Users/tester/.cache/uv"))
                .map(|r| r.id.as_str()),
            Some("uv-cache")
        );
    }

    #[test]
    fn canonical_home_protects_both_symlinked_and_canonical_home_paths() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "macleaner_rules_canon_{}_{nanos}",
            std::process::id()
        ));
        let real_home = base.join("real_home");
        let link_home = base.join("link_home");
        fs::create_dir_all(real_home.join("Library/Mail")).expect("create mail");
        std::os::unix::fs::symlink(&real_home, &link_home).expect("symlink home");

        let engine = RuleEngine::from_toml_str(KNOWN_RULES_TOML, &link_home).expect("rules");
        let canonical_real = fs::canonicalize(&real_home).expect("canonical real");

        assert!(engine.is_protected_normalized(&link_home));
        assert!(engine.is_protected_normalized(&canonical_real));
        assert!(engine.is_protected_normalized(&link_home.join("Library/Mail")));
        assert!(engine.is_protected_normalized(&canonical_real.join("Library/Mail")));
        assert!(engine.is_protected_or_ancestor(&canonical_real.join("Library")));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn unsafe_raw_path_syntax_rejects_parent_dir_and_trailing_slash() {
        assert!(has_unsafe_raw_path_syntax(Path::new("/Users/tester/foo/")));
        assert!(has_unsafe_raw_path_syntax(Path::new(
            "/Users/tester/../other"
        )));
        assert!(has_unsafe_raw_path_syntax(Path::new("//")));
        assert!(!has_unsafe_raw_path_syntax(Path::new("/")));
        assert!(!has_unsafe_raw_path_syntax(Path::new("/Users/tester/foo")));
    }

    #[test]
    fn verified_dir_under_home_rejects_intermediate_and_leaf_symlinks() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "macleaner_rules_verified_{}_{nanos}",
            std::process::id()
        ));
        let home = base.join("home");
        let outside = base.join("outside");
        fs::create_dir_all(home.join("a/b/c")).expect("create real");
        fs::create_dir_all(outside.join("c")).expect("create outside");
        std::os::unix::fs::symlink(&outside, home.join("a/sym_mid")).expect("mid symlink");
        std::os::unix::fs::symlink(outside.join("c"), home.join("a/sym_leaf"))
            .expect("leaf symlink");

        let canonical_home = fs::canonicalize(&home).expect("canonical home");
        assert!(verified_dir_under_home(&canonical_home, Path::new("a/b/c")).is_some());
        assert!(verified_dir_under_home(&canonical_home, Path::new("a/sym_mid/c")).is_none());
        assert!(verified_dir_under_home(&canonical_home, Path::new("a/sym_leaf")).is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn known_rules_and_subpaths_have_full_i18n_parity() {
        let engine = test_engine();
        assert!(!engine.rules.is_empty());
        for rule in &engine.rules {
            let en = rule.localized_reason(AppLanguage::En);
            let pt = rule.localized_reason(AppLanguage::PtBr);
            let es = rule.localized_reason(AppLanguage::Es);
            assert!(!en.is_empty(), "missing EN reason for {}", rule.id);
            assert!(!pt.is_empty(), "missing PT-BR reason for {}", rule.id);
            assert!(!es.is_empty(), "missing ES reason for {}", rule.id);
            assert_ne!(en, pt, "EN and PT-BR identical for {}", rule.id);
            assert_ne!(en, es, "EN and ES identical for {}", rule.id);
        }

        for sub in [
            "steamapps/common",
            "workshop",
            "userdata",
            "saves",
            "profiles",
            "databases",
            "backups",
            "shadercache",
            "gpucache",
            "code cache",
            "httpcache",
            "cache",
            "logs",
            "tmp",
            "cacheddata",
            "node_modules",
            "ios devicesupport",
        ] {
            let (_, en, _) = classify_subpath_localized(sub, AppLanguage::En).expect("en match");
            let (_, pt, _) =
                classify_subpath_localized(sub, AppLanguage::PtBr).expect("pt-br match");
            let (_, es, _) = classify_subpath_localized(sub, AppLanguage::Es).expect("es match");
            assert_ne!(en, pt, "subpath {sub} EN == PT-BR");
            assert_ne!(en, es, "subpath {sub} EN == ES");
        }
    }

    #[test]
    fn risk_level_deserializes_accented_medio_alias() {
        let parsed: RiskLevel =
            serde_json::from_str("\"médio\"").expect("accented médio deserializes");
        assert_eq!(parsed, RiskLevel::Medio);
    }
}
