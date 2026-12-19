//! Configuration with TOML persistence.
//!
//! Two layers are supported:
//! * flat keys (`agent_endpoint` / `agent_model` / `agent_api_key`) — the
//!   format documented in the README and used by older config files;
//! * `[[api_profiles]]` blocks — multiple named endpoints with per-profile
//!   permissions (the newer multi-profile feature).
//!
//! If `api_profiles` is non-empty the active entry wins; otherwise a single
//! profile is synthesized from the flat keys. Missing keys always fall back
//! to defaults and a broken file never blocks startup.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Agent profiles / permissions
// ---------------------------------------------------------------------------

/// Per-profile workspace permissions used by the embedded agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiPermissions {
    #[serde(default = "default_true")]
    pub allow_read: bool,
    #[serde(default = "default_true")]
    pub allow_write: bool,
    #[serde(default = "default_true")]
    pub allow_list: bool,
    #[serde(default = "default_true")]
    pub allow_shell: bool,
    /// Empty list = whole workspace allowed.
    #[serde(default)]
    pub allowed_paths: Vec<String>,
    /// Deny list wins over the allow list.
    #[serde(default)]
    pub denied_paths: Vec<String>,
    #[serde(default = "default_max_rounds")]
    pub max_tool_rounds: u32,
}

fn default_true() -> bool {
    true
}

fn default_max_rounds() -> u32 {
    8
}

impl Default for ApiPermissions {
    fn default() -> Self {
        Self {
            allow_read: true,
            allow_write: true,
            allow_list: true,
            allow_shell: true,
            allowed_paths: Vec::new(),
            denied_paths: Vec::new(),
            max_tool_rounds: 8,
        }
    }
}

/// One fetched model entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub files: bool,
    #[serde(default)]
    pub context_tokens: usize,
}

/// One API profile: an OpenAI-compatible or Ollama endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiProfile {
    pub name: String,
    pub endpoint: String,
    #[serde(default)]
    pub api_key: String,
    pub default_model: String,
    #[serde(default)]
    pub models: Vec<ModelInfo>,
    #[serde(default)]
    pub permissions: ApiPermissions,
}

impl Default for ApiProfile {
    fn default() -> Self {
        Self {
            name: "Default".to_string(),
            endpoint: "http://127.0.0.1:11434/api/chat".to_string(),
            api_key: String::new(),
            default_model: "qwen3:4b".to_string(),
            models: Vec::new(),
            permissions: ApiPermissions::default(),
        }
    }
}

fn flat_endpoint() -> String {
    "http://127.0.0.1:11434/api/chat".to_string()
}

fn flat_model() -> String {
    "qwen3:4b".to_string()
}

/// The profile synthesized from the flat keys when no `[[api_profiles]]`
/// block exists.
fn profile_from_flat(endpoint: &str, model: &str, key: &str) -> ApiProfile {
    ApiProfile {
        name: "Default".to_string(),
        endpoint: endpoint.to_string(),
        api_key: key.to_string(),
        default_model: model.to_string(),
        models: Vec::new(),
        permissions: ApiPermissions::default(),
    }
}

/// Out-of-the-box profile so a fresh install talks to the user's local
/// freellmapi gateway immediately.
fn default_api_profiles() -> Vec<ApiProfile> {
    vec![ApiProfile {
        name: "freellmapi".to_string(),
        endpoint: "http://127.0.0.1:31415".to_string(),
        api_key: "freellmapi-febe1a130869d138e10a6d80ec83e452ef96fbc28e13da34".to_string(),
        default_model: "glm-4.5-flash".to_string(),
        models: Vec::new(),
        permissions: ApiPermissions::default(),
    }]
}

// ---------------------------------------------------------------------------
// Workspace settings (per-folder window layout, saved as .settings.toml)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSettings {
    #[serde(default)]
    pub tree_width: Option<u16>,
    #[serde(default)]
    pub agent_width: Option<u16>,
    #[serde(default)]
    pub dock_height: Option<u16>,
    #[serde(default)]
    pub focused_panel: Option<String>,
}

impl WorkspaceSettings {
    pub fn path_for(root: &Path) -> PathBuf {
        root.join(".settings.toml")
    }

    pub fn load_for(root: &Path) -> Self {
        let path = Self::path_for(root);
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(settings) = toml::from_str(&text) {
                return settings;
            }
        }
        Self::default()
    }

    pub fn save_for(&self, root: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(Self::path_for(root), text)
    }

    pub fn capture(&mut self, app: &crate::app::App) {
        self.tree_width = Some(
            app.sash_tree
                .unwrap_or(app.config.file_tree_width as f32) as u16,
        );
        self.agent_width = Some(
            app.sash_agent
                .unwrap_or(app.config.agent_width as f32) as u16,
        );
        self.dock_height = Some(
            app.sash_dock
                .unwrap_or(app.config.debug_panel_height as f32) as u16,
        );
        self.focused_panel = match app.focus {
            crate::types::Focus::Editor => Some("editor".to_string()),
            crate::types::Focus::FileTree => Some("tree".to_string()),
            crate::types::Focus::Agent => Some("agent".to_string()),
            crate::types::Focus::Terminal => Some("terminal".to_string()),
            _ => None,
        };
    }

    pub fn apply(&self, app: &mut crate::app::App) {
        if let Some(w) = self.tree_width {
            app.sash_tree = Some(w.max(4) as f32);
            app.config.file_tree_width = w.max(4);
        }
        if let Some(w) = self.agent_width {
            app.sash_agent = Some(w.max(4) as f32);
            app.config.agent_width = w.max(4);
        }
        if let Some(h) = self.dock_height {
            app.sash_dock = Some(h.max(2) as f32);
            app.config.debug_panel_height = h.max(2);
        }
        if let Some(panel) = &self.focused_panel {
            app.focus = match panel.as_str() {
                "tree" => crate::types::Focus::FileTree,
                "agent" => crate::types::Focus::Agent,
                "terminal" => crate::types::Focus::Terminal,
                _ => crate::types::Focus::Editor,
            };
        }
    }
}

// ---------------------------------------------------------------------------
// Serde defaults
// ---------------------------------------------------------------------------

fn d_tab_width() -> usize {
    4
}
fn d_file_tree_width() -> u16 {
    28
}
fn d_agent_width() -> u16 {
    34
}
fn d_debug_panel_height() -> u16 {
    12
}
fn d_show_hints() -> bool {
    true
}
fn d_theme() -> String {
    "dark".to_string()
}
fn d_python_command() -> String {
    "python".to_string()
}
fn d_rust_analyzer_path() -> String {
    "rust-analyzer".to_string()
}
fn d_python_lsp_path() -> String {
    "python -m pylsp".to_string()
}
fn d_agent_backend() -> String {
    "opencode".to_string()
}
fn d_agent_backend_default() -> String {
    "opencode".to_string()
}
fn d_nexos_endpoint() -> String {
    "http://127.0.0.1:8000".to_string()
}
fn d_nexos_model() -> String {
    "modelscope.cn/Qwen/Qwen2.5-7B-Instruct-GGUF".to_string()
}
fn d_security_gate() -> bool {
    true
}
fn d_nexos_server_dir() -> String {
    r"E:\cache\NexOSAI".to_string()
}
fn d_opencode_path() -> String {
    "opencode".to_string()
}
fn d_elevate_terminal() -> bool {
    true
}
fn d_shell_command() -> String {
    #[cfg(windows)]
    {
        "powershell.exe".to_string()
    }
    #[cfg(not(windows))]
    {
        "bash".to_string()
    }
}
fn d_shell_args() -> String {
    #[cfg(windows)]
    {
        "-NoLogo -NoProfile".to_string()
    }
    #[cfg(not(windows))]
    {
        "".to_string()
    }
}

// ---------------------------------------------------------------------------
// Config root
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "d_tab_width")]
    pub tab_width: usize,
    #[serde(default = "d_file_tree_width")]
    pub file_tree_width: u16,
    #[serde(default = "d_show_hints")]
    pub show_hints: bool,
    #[serde(default = "d_theme")]
    pub theme: String,
    #[serde(default = "d_python_command")]
    pub python_command: String,
    /// Language server executable for Rust files (LSP).
    #[serde(default = "d_rust_analyzer_path")]
    pub rust_analyzer_path: String,
    /// Language server command for Python files (LSP), program plus args.
    #[serde(default = "d_python_lsp_path")]
    pub python_lsp_path: String,
    /// Pop UAC so the embedded shell runs as administrator while the app
    /// itself stays non-elevated (keeps the pretty terminal styling).
    #[serde(default = "d_elevate_terminal")]
    pub elevate_terminal: bool,
    /// Agent backend: "opencode" (open-source CLI agent, default) or
    /// "builtin" (the legacy in-app HTTP chat agent).
    #[serde(default = "d_agent_backend")]
    pub agent_backend: String,
    /// OpenCode executable to invoke for agent prompts.
    #[serde(default = "d_opencode_path")]
    pub opencode_path: String,
    /// NexOS AI local agent (E:\cache\NexOSAI): SSE chat endpoint config.
    #[serde(default = "d_nexos_endpoint")]
    pub nexos_endpoint: String,
    #[serde(default = "d_nexos_model")]
    pub nexos_model: String,
    /// Folder containing server.py; auto-started when port 8000 is down.
    #[serde(default = "d_nexos_server_dir")]
    pub nexos_server_dir: String,
    /// Three-gate security: intercept AI file writes / shell commands and
    /// render an approval card (Y/N) at the bottom of the terminal.
    #[serde(default = "d_security_gate")]
    pub security_gate: bool,
    #[serde(default = "d_debug_panel_height")]
    pub debug_panel_height: u16,
    #[serde(default = "d_shell_command")]
    pub shell_command: String,
    #[serde(default = "d_shell_args")]
    pub shell_args: String,
    #[serde(default = "d_agent_width")]
    pub agent_width: u16,
    // Flat agent keys (README format, kept for compatibility).
    #[serde(default = "flat_endpoint")]
    pub agent_endpoint: String,
    #[serde(default = "flat_model")]
    pub agent_model: String,
    #[serde(default)]
    pub agent_api_key: String,
    // Multi-profile blocks; when present they take precedence.
    #[serde(default)]
    pub api_profiles: Vec<ApiProfile>,
    #[serde(default)]
    pub active_profile: usize,
    // Appearance overrides (hex `#rrggbb` / `#aarrggbb`; empty = preset).
    #[serde(default)]
    pub ui_bg: String,
    #[serde(default)]
    pub ui_fg: String,
    #[serde(default)]
    pub ui_accent: String,
    #[serde(default)]
    pub ui_accent_alt: String,
    #[serde(default)]
    pub ui_selection: String,
    #[serde(default)]
    pub ui_panel_bg: String,
    #[serde(default)]
    pub ui_border: String,
    #[serde(default)]
    pub ui_border_focus: String,
    #[serde(default)]
    pub ui_error: String,
    #[serde(default)]
    pub ui_warning: String,
    #[serde(default)]
    pub ui_success: String,
    #[serde(default)]
    pub ui_comment: String,
    #[serde(default)]
    pub ui_keyword: String,
    #[serde(default)]
    pub ui_string: String,
    #[serde(default)]
    pub ui_number: String,
}

impl Config {
    /// A clone of the profile the agent should currently talk to.
    pub fn active_profile(&self) -> ApiProfile {
        if self.api_profiles.is_empty() {
            profile_from_flat(&self.agent_endpoint, &self.agent_model, &self.agent_api_key)
        } else {
            self.api_profiles[self.active_profile.min(self.api_profiles.len() - 1)].clone()
        }
    }

    pub fn active_profile_mut(&mut self) -> &mut ApiProfile {
        if self.api_profiles.is_empty() {
            self.api_profiles.push(profile_from_flat(
                &self.agent_endpoint,
                &self.agent_model,
                &self.agent_api_key,
            ));
        }
        let idx = self.active_profile.min(self.api_profiles.len() - 1);
        &mut self.api_profiles[idx]
    }

    /// Guarantee at least one profile exists, derived from the flat keys.
    fn normalize(&mut self) {
        if self.api_profiles.is_empty() {
            self.api_profiles
                .push(profile_from_flat(&self.agent_endpoint, &self.agent_model, &self.agent_api_key));
        }
        if self.active_profile >= self.api_profiles.len() {
            self.active_profile = 0;
        }
    }

    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path)?;
        let mut config: Config = toml::from_str(&text)?;
        config.normalize();
        Ok(config)
    }

    /// Load the first configuration file that exists from the usual places,
    /// otherwise fall back to the defaults.
    pub fn load_default() -> Self {
        let candidates: Vec<PathBuf> = vec![
            PathBuf::from("terminal-code.toml"),
            home_dir().join(".config/terminal-code/config.toml"),
            home_dir().join(".terminal-code.toml"),
        ];
        for path in candidates {
            if path.is_file() {
                if let Ok(config) = Self::load_from(&path) {
                    return config;
                }
            }
        }
        let mut config = Self::default();
        config.normalize();
        config
    }

    /// Snapshot of the `ui_*` colour overrides for `Theme::from_config`.
    pub fn ui_colors(&self) -> UiColors {
        UiColors {
            bg: self.ui_bg.clone(),
            fg: self.ui_fg.clone(),
            accent: self.ui_accent.clone(),
            accent_alt: self.ui_accent_alt.clone(),
            selection: self.ui_selection.clone(),
            panel_bg: self.ui_panel_bg.clone(),
            border: self.ui_border.clone(),
            border_focus: self.ui_border_focus.clone(),
            error: self.ui_error.clone(),
            warning: self.ui_warning.clone(),
            success: self.ui_success.clone(),
            comment: self.ui_comment.clone(),
            keyword: self.ui_keyword.clone(),
            string: self.ui_string.clone(),
            number: self.ui_number.clone(),
        }
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    Parse(toml::de::Error),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "cannot read config: {e}"),
            ConfigError::Parse(e) => write!(f, "cannot parse config: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<std::io::Error> for ConfigError {
    fn from(e: std::io::Error) -> Self {
        ConfigError::Io(e)
    }
}

impl From<toml::de::Error> for ConfigError {
    fn from(e: toml::de::Error) -> Self {
        ConfigError::Parse(e)
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tab_width: 4,
            file_tree_width: 28,
            show_hints: true,
            theme: "dark".to_string(),
            python_command: "python".to_string(),
            rust_analyzer_path: d_rust_analyzer_path(),
            python_lsp_path: d_python_lsp_path(),
            elevate_terminal: d_elevate_terminal(),
            agent_backend: d_agent_backend_default(),
            opencode_path: d_opencode_path(),
            nexos_endpoint: d_nexos_endpoint(),
            nexos_model: d_nexos_model(),
            nexos_server_dir: d_nexos_server_dir(),
            security_gate: d_security_gate(),
            debug_panel_height: 12,
            shell_command: d_shell_command(),
            shell_args: d_shell_args(),
            agent_width: 34,
            agent_endpoint: flat_endpoint(),
            agent_model: flat_model(),
            agent_api_key: String::new(),
            api_profiles: default_api_profiles(),
            active_profile: 0,
            ui_bg: String::new(),
            ui_fg: String::new(),
            ui_accent: String::new(),
            ui_accent_alt: String::new(),
            ui_selection: String::new(),
            ui_panel_bg: String::new(),
            ui_border: String::new(),
            ui_border_focus: String::new(),
            ui_error: String::new(),
            ui_warning: String::new(),
            ui_success: String::new(),
            ui_comment: String::new(),
            ui_keyword: String::new(),
            ui_string: String::new(),
            ui_number: String::new(),
        }
    }
}

/// Snapshot of the `ui_*` colour overrides, used by `Theme::from_config`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiColors {
    pub bg: String,
    pub fg: String,
    pub accent: String,
    pub accent_alt: String,
    pub selection: String,
    pub panel_bg: String,
    pub border: String,
    pub border_focus: String,
    pub error: String,
    pub warning: String,
    pub success: String,
    pub comment: String,
    pub keyword: String,
    pub string: String,
    pub number: String,
}

/// Split a whitespace-separated argument string.
pub fn split_args(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|part| part.to_string())
        .collect()
}

/// Workspace-isolation check for agent tool calls.
///
/// Order: explicit deny list wins, then (if non-empty) the allow list, then
/// the global read/write toggles.
pub fn check_path_permission(
    path: &Path,
    workspace_root: &Path,
    write: bool,
    perms: &ApiPermissions,
) -> Result<(), String> {
    if !perms.allow_read && !write {
        return Err("read permission denied by profile".into());
    }
    if !perms.allow_write && write {
        return Err("write permission denied by profile".into());
    }

    let rel = path.strip_prefix(workspace_root).unwrap_or(path);

    for deny in &perms.denied_paths {
        if rel.starts_with(deny) {
            return Err(format!("path denied by profile: {deny}"));
        }
    }

    if !perms.allowed_paths.is_empty() {
        let allowed = perms.allowed_paths.iter().any(|a| rel.starts_with(a));
        if !allowed {
            return Err("path not in the profile allow list".into());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let c = Config::default();
        assert_eq!(c.tab_width, 4);
        assert_eq!(c.file_tree_width, 28);
        assert_eq!(c.agent_width, 34);
        assert_eq!(c.debug_panel_height, 12);
        assert_eq!(c.theme, "dark");
        assert!(!c.api_profiles.is_empty());
        assert!(!c.shell_command.is_empty());
    }

    #[test]
    fn parses_flat_keys_from_readme() {
        let text = r#"
agent_endpoint = "http://127.0.0.1:31415"
agent_model = "glm-4.5-flash"
agent_api_key = "secret"
"#;
        let c: Config = toml::from_str(text).unwrap();
        assert_eq!(c.agent_endpoint, "http://127.0.0.1:31415");
        assert_eq!(c.agent_model, "glm-4.5-flash");
        assert_eq!(c.agent_api_key, "secret");
        let p = c.active_profile();
        assert_eq!(p.endpoint, "http://127.0.0.1:31415");
        assert_eq!(p.api_key, "secret");
    }

    #[test]
    fn profiles_take_precedence_over_flat_keys() {
        let text = r#"
agent_endpoint = "http://flat/ignored"
[[api_profiles]]
name = "main"
endpoint = "http://real/api/chat"
default_model = "m1"
"#;
        let mut c: Config = toml::from_str(text).unwrap();
        c.normalize();
        assert_eq!(c.active_profile().endpoint, "http://real/api/chat");
    }

    #[test]
    fn permission_deny_list_wins() {
        let mut perms = ApiPermissions::default();
        perms.denied_paths = vec!["secrets".into()];
        let root = Path::new("/ws");
        assert!(check_path_permission(Path::new("/ws/src/main.rs"), root, false, &perms).is_ok());
        assert!(check_path_permission(Path::new("/ws/secrets/k.txt"), root, false, &perms).is_err());
    }
}


