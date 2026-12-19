//! Collaboration template engine: parse `.collab.toml` team definitions
//! into AgentRole sets + gate policy. Templates are shareable artifacts —
//! drop one into a workspace and the Orchestrator picks up the team.

use crate::orchestrator::AgentRole;
use crate::sandbox::GatePolicy;
use std::path::Path;

/// One parsed collaboration template.
#[derive(Debug, Clone, PartialEq)]
pub struct Team {
    pub name: String,
    pub agents: Vec<AgentRole>,
    pub gates: GatePolicy,
    /// Role name that acts as orchestrator (defaults to the first one).
    pub orchestrator: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateError {
    pub message: String,
}

impl std::fmt::Display for TemplateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// Find the first `.collab.toml` in `dir` (or the conventional
/// `.agentrc`/`.collab.toml` pair).
pub fn discover(dir: &Path) -> Option<PathBuf2> {
    let candidate = dir.join(".collab.toml");
    if candidate.exists() {
        return Some(PathBuf2(candidate));
    }
    let agentrc = dir.join(".agentrc");
    if agentrc.exists() {
        return Some(PathBuf2(agentrc));
    }
    None
}

/// Newtype to keep the public API tidy without exposing std::path::PathBuf
/// in every signature.
#[derive(Debug, Clone)]
pub struct PathBuf2(pub std::path::PathBuf);

/// Parse a template file.
pub fn parse_file(path: &Path) -> Result<Team, TemplateError> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| TemplateError { message: format!("read {}: {e}", path.display()) })?;
    parse_str(&raw)
}

/// Parse template text. Unknown keys are ignored (forward compatibility).
pub fn parse_str(raw: &str) -> Result<Team, TemplateError> {
    let value: toml::Value =
        toml::from_str(raw).map_err(|e| TemplateError { message: e.to_string() })?;

    let name = value
        .get("team")
        .and_then(|t| t.get("name"))
        .and_then(toml::Value::as_str)
        .unwrap_or("unnamed-team")
        .to_string();

    let mut agents = Vec::new();
    if let Some(list) = value.get("agents").and_then(toml::Value::as_array) {
        for (index, entry) in list.iter().enumerate() {
            let get = |key: &str| {
                entry
                    .get(key)
                    .and_then(toml::Value::as_str)
                    .map(str::to_string)
            };
            let role_name = get("name")
                .or_else(|| get("role_name"))
                .unwrap_or_else(|| format!("agent-{index}"));
            let kind = get("role_kind")
                .or_else(|| get("kind"))
                .unwrap_or_else(|| "worker".to_string());
            let model = get("model").unwrap_or_else(|| "default".to_string());
            let system_prompt = get("system_prompt")
                .or_else(|| get("prompt"))
                .unwrap_or_else(|| format!("You are the {kind} agent."));
            let max_turns = entry
                .get("max_turns")
                .and_then(toml::Value::as_integer)
                .unwrap_or(8) as u32;
            agents.push(AgentRole {
                name: role_name,
                kind,
                model,
                system_prompt,
                max_turns,
            });
        }
    }
    if agents.is_empty() {
        return Err(TemplateError {
            message: "template defines no [[agents]]".to_string(),
        });
    }

    let orchestrator = value
        .get("team")
        .and_then(|t| t.get("orchestrator"))
        .and_then(toml::Value::as_str)
        .map(str::to_string);

    let gates = GatePolicy {
        auto_allow_roots: Vec::new(),
        auto_allow_shell: value
            .get("gates")
            .and_then(|g| g.get("auto_allow_shell"))
            .and_then(toml::Value::as_bool)
            .unwrap_or(false),
    };

    Ok(Team {
        name,
        agents,
        gates,
        orchestrator,
    })
}

/// Default team used when a workspace has no template.
pub fn default_team() -> Team {
    Team {
        name: "default".to_string(),
        agents: vec![
            AgentRole {
                name: "lead".into(),
                kind: "orchestrator".into(),
                model: "default".into(),
                system_prompt: "You are the orchestrator. Decompose tasks into a DAG of \
                                self-contained worker assignments with explicit file ownership."
                    .into(),
                max_turns: 12,
            },
            AgentRole {
                name: "coder".into(),
                kind: "worker".into(),
                model: "default".into(),
                system_prompt: "You are a stateless coder. You receive ONE assignment with an \
                                immutable contract. Fill in bodies only; never change signatures."
                    .into(),
                max_turns: 8,
            },
            AgentRole {
                name: "reviewer".into(),
                kind: "reviewer".into(),
                model: "default".into(),
                system_prompt: "You are a reviewer. Output a verdict: APPROVE or REQUEST_CHANGES \
                                with reasons. You never write code."
                    .into(),
                max_turns: 6,
            },
        ],
        gates: GatePolicy::default(),
        orchestrator: Some("lead".to_string()),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[team]
name = "feature-crew"
orchestrator = "lead"

[[agents]]
name = "lead"
role_kind = "orchestrator"
model = "qwen2.5:7b"
max_turns = 12

[[agents]]
name = "coder"
role_kind = "worker"
model = "qwen2.5:7b"
system_prompt = "Fill bodies only. Never touch signatures."
max_turns = 6

[[agents]]
name = "reviewer"
role_kind = "reviewer"
model = "qwen2.5:0.5b"

[gates]
auto_allow_shell = false
"#;

    #[test]
    fn parses_team_roles_and_gates() {
        let team = parse_str(SAMPLE).unwrap();
        assert_eq!(team.name, "feature-crew");
        assert_eq!(team.agents.len(), 3);
        assert_eq!(team.orchestrator.as_deref(), Some("lead"));
        let coder = team.agents.iter().find(|a| a.name == "coder").unwrap();
        assert_eq!(coder.kind, "worker");
        assert_eq!(coder.max_turns, 6);
        assert!(coder.system_prompt.contains("Fill bodies only"));
        assert!(!team.gates.auto_allow_shell);
    }

    #[test]
    fn empty_agents_list_is_an_error() {
        let err = parse_str("[team]\nname = \"x\"\n").unwrap_err();
        assert!(err.message.contains("no [[agents]]"));
    }

    #[test]
    fn broken_toml_is_a_clean_error() {
        assert!(parse_str("not [ valid").is_err());
    }

    #[test]
    fn default_team_has_three_roles() {
        let team = default_team();
        assert_eq!(team.agents.len(), 3);
        assert_eq!(team.orchestrator.as_deref(), Some("lead"));
    }
}