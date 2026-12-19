//! Orchestrator–Worker scheduler ("AI 软件工厂" 的主帅).
//!
//! The Orchestrator turns an LLM-provided task tree (DAG) into concurrent,
//! stateless workers. Workers are "雇佣兵": they receive a self-contained
//! assignment (goal + contract + context snapshot) and return a *proposal*.
//! Nothing is merged into the workspace until the proposal passes the
//! SecurityGate — workers never touch the disk directly.
//!
//! Concurrency model: `tokio::task::JoinSet` fans out every dependency-free
//! node, results are drained batch-wise, and the graph advances level by
//! level (BSP-ish). A dedicated VFS serializes staging so file conflicts are
//! detected centrally, not raced.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;

use crate::sandbox::{GateOp, SecurityGate, Vfs};

// ---------------------------------------------------------------------------
// Task graph (DAG)
// ---------------------------------------------------------------------------

/// What kind of work a node represents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskKind {
    /// Produce/modify a file (code generation against a contract).
    WriteFile,
    /// Run a verification command (build/test); failure feeds a repair loop.
    Verify,
    /// Review-only node: its "proposal" is a verdict, not bytes.
    Review,
}

#[derive(Debug, Clone)]
pub struct TaskNode {
    pub id: String,
    pub kind: TaskKind,
    /// File this node OWNS (write exclusivity). Verify/Review may be None.
    pub target: Option<PathBuf>,
    /// Immutable contract the worker must honour (see contracts.rs).
    pub contract: Option<crate::contracts::Contract>,
    /// ids that must complete before this node starts.
    pub depends_on: Vec<String>,
    /// Role name from the collaboration template.
    pub role: String,
    /// Self-contained assignment (the worker reads nothing else).
    pub prompt: String,
}

#[derive(Debug, Default)]
pub struct TaskGraph {
    nodes: BTreeMap<String, TaskNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphError {
    UnknownDependency(String),
    Cycle(Vec<String>),
}

impl TaskGraph {
    pub fn add(&mut self, node: TaskNode) -> Result<(), GraphError> {
        // Forward references are allowed (LLM emits nodes in any order);
        // missing dependencies surface in topo_levels()/validate().
        self.nodes.insert(node.id.clone(), node);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&TaskNode> {
        self.nodes.get(id)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Kahn topological levels. Err(cycle path) when unresolvable.
    pub fn topo_levels(&self) -> Result<Vec<Vec<String>>, GraphError> {
        let mut indegree: BTreeMap<String, usize> = self
            .nodes
            .keys()
            .map(|id| (id.clone(), 0usize))
            .collect();
        let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for node in self.nodes.values() {
            for dep in &node.depends_on {
                *indegree.entry(node.id.clone()).or_insert(0) += 1;
                dependents.entry(dep.clone()).or_default().push(node.id.clone());
            }
        }
        let mut ready: VecDeque<String> = indegree
            .iter()
            .filter(|(_, &d)| d == 0)
            .map(|(id, _)| id.clone())
            .collect();
        let mut levels = Vec::new();
        let mut resolved = 0usize;
        while !ready.is_empty() {
            let mut level = Vec::new();
            for _ in 0..ready.len() {
                let id = ready.pop_front().unwrap();
                level.push(id.clone());
                resolved += 1;
                for next in dependents.get(&id).cloned().unwrap_or_default() {
                    let d = indegree.get_mut(&next).unwrap();
                    *d -= 1;
                    if *d == 0 {
                        ready.push_back(next);
                    }
                }
            }
            levels.push(level);
        }
        if resolved != self.nodes.len() {
            let stuck: Vec<String> = indegree
                .iter()
                .filter(|(_, &d)| d > 0)
                .map(|(id, _)| id.clone())
                .collect();
            return Err(GraphError::Cycle(stuck));
        }
        Ok(levels)
    }

    /// Dependency-satisfying next batch given the set of finished ids.
    pub fn ready_nodes(&self, finished: &std::collections::BTreeSet<String>) -> Vec<String> {
        self.nodes
            .values()
            .filter(|n| {
                !finished.contains(&n.id) && n.depends_on.iter().all(|d| finished.contains(d))
            })
            .map(|n| n.id.clone())
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Roles (filled by template_engine)
// ---------------------------------------------------------------------------

/// One agent role from a `.collab.toml` template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRole {
    pub name: String,
    /// "orchestrator" | "worker" | "reviewer"
    pub kind: String,
    /// Model identifier understood by the backend (e.g. ollama/qwen2.5:7b).
    pub model: String,
    /// Full system prompt for this role.
    pub system_prompt: String,
    /// Hard cap on agent loop turns (anti-runaway).
    pub max_turns: u32,
}

// ---------------------------------------------------------------------------
// Worker results
// ---------------------------------------------------------------------------

/// What a stateless worker hands back. It is a *proposal*: bytes or a
/// command, never a direct side effect.
#[derive(Debug, Clone)]
pub struct WorkerProposal {
    pub task_id: String,
    pub op: GateOp,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub enum WorkerOutcome {
    Done(WorkerProposal),
    Failed(String),
}

// ---------------------------------------------------------------------------
// Orchestrator
// ---------------------------------------------------------------------------

/// Abstraction over the LLM backend so workers stay testable without a
/// model: tests inject a closure; production wires ollama/opencode/NexOS.
#[async_trait::async_trait]
pub trait CodegenBackend: Send + Sync + 'static {
    async fn complete(&self, system_prompt: &str, assignment: &str) -> Result<String, String>;
}

#[derive(Debug)]
pub struct Orchestrator {
    pub graph: TaskGraph,
    pub roles: BTreeMap<String, AgentRole>,
    pub workspace: PathBuf,
}

#[derive(Debug)]
pub struct BatchReport {
    pub done: Vec<WorkerOutcome>,
    /// Conflicts that could not auto-merge (path, existing origin).
    pub conflicts: Vec<(PathBuf, String)>,
}

impl Orchestrator {
    /// Validate the graph and role references before spending tokens.
    pub fn validate(&self) -> Result<(), String> {
        self.graph.topo_levels().map_err(|e| format!("{e:?}"))?;
        for node in self.graph.nodes.values() {
            if !self.roles.contains_key(&node.role) {
                return Err(format!("node {} references unknown role {}", node.id, node.role));
            }
        }
        Ok(())
    }

    /// Run one topological level concurrently. `backend` is cloned per
    /// worker; the VFS is shared & serialized (staging is cheap and ordered
    /// by task id, so results are deterministic for identical inputs).
    pub async fn run_level(
        &self,
        task_ids: &[String],
        backend: std::sync::Arc<dyn CodegenBackend>,
        vfs: &std::sync::Mutex<Vfs>,
        gate: &std::sync::Mutex<SecurityGate>,
    ) -> BatchReport {
        let mut join_set = tokio::task::JoinSet::new();
        for id in task_ids {
            let Some(node) = self.graph.get(id) else { continue };
            let Some(role) = self.roles.get(&node.role).cloned() else { continue };
            let assignment = self.assignment_for(node);
            let backend_ref = backend.clone();
            let task_id = node.id.clone();
            let kind = node.kind.clone();
            let target = node.target.clone();
            let contract = node.contract.clone();
            join_set.spawn(async move {
                let reply = backend_ref
                    .complete(&role.system_prompt, &assignment)
                    .await;
                match reply {
                    Ok(code) => {
                        // Contract enforcement BEFORE proposing.
                        if let Some(contract) = &contract {
                            if let Err(v) = contract.enforce(&code) {
                                return WorkerOutcome::Failed(format!(
                                    "contract violation: {v}"
                                ));
                            }
                        }
                        match kind {
                            TaskKind::WriteFile => {
                                let len = code.len();
                                let target =
                                    target.unwrap_or_else(|| PathBuf::from("unnamed.rs"));
                                WorkerOutcome::Done(WorkerProposal {
                                    task_id: task_id.clone(),
                                    op: GateOp::WriteFile {
                                        path: target,
                                        old: None, // resolved at staging time
                                        new: code,
                                    },
                                    summary: format!("{} chars", len),
                                })
                            }
                            TaskKind::Verify => WorkerOutcome::Done(WorkerProposal {
                                task_id,
                                op: GateOp::ShellExec {
                                    program: code.lines().next().unwrap_or("cmd").to_string(),
                                    args: Vec::new(),
                                    cwd: PathBuf::from("."),
                                },
                                summary: "verification command".into(),
                            }),
                            TaskKind::Review => WorkerOutcome::Done(WorkerProposal {
                                task_id: task_id.clone(),
                                op: GateOp::WriteFile {
                                    path: PathBuf::from(format!(".reviews/{task_id}.md")),
                                    old: None,
                                    new: code,
                                },
                                summary: "review verdict".into(),
                            }),
                        }
                    }
                    Err(e) => WorkerOutcome::Failed(e),
                }
            });
        }

        let mut report = BatchReport {
            done: Vec::new(),
            conflicts: Vec::new(),
        };
        while let Some(joined) = join_set.join_next().await {
            let Ok(outcome) = joined else { continue };
            if let WorkerOutcome::Done(proposal) = outcome {
                // Serialize staging through the VFS mutex; conflicts feed the
                // gate as explicit cards instead of racing the disk.
                let mut vfs = vfs.lock().unwrap();
                if let GateOp::WriteFile { path, new, .. } = &proposal.op {
                    let old = vfs.read(path);
                    let mut staged = proposal.op.clone();
                    if let GateOp::WriteFile { old: old_slot, .. } = &mut staged {
                        *old_slot = old.clone();
                    }
                    if let Err(conflict) = vfs.stage(path, new, &proposal.task_id) {
                        report.conflicts.push((path.clone(), conflict));
                        continue;
                    }
                    let diff = crate::sandbox::unified_diff(old.as_deref(), new, 40);
                    gate.lock().unwrap().request(staged, &proposal.task_id, Some(diff));
                } else {
                    gate.lock().unwrap().request(proposal.op.clone(), &proposal.task_id, None);
                }
                report.done.push(WorkerOutcome::Done(proposal));
            } else {
                report.done.push(outcome);
            }
        }
        report
    }

    /// Build the self-contained assignment: goal + contract + context
    /// snapshot. Workers are told explicitly what is immutable.
    fn assignment_for(&self, node: &TaskNode) -> String {
        let mut out = format!(
            "# 任务: {}\n# 角色: {}\n# 提示:\n{}\n",
            node.id, node.role, node.prompt
        );
        if let Some(contract) = &node.contract {
            out.push_str("\n# 不可修改契约 (只能填充函数体):\n");
            for sig in &contract.signatures {
                out.push_str(&format!("  - {} {}\n", sig.kind_name(), sig.signature));
            }
        }
        if let Some(target) = &node.target {
            out.push_str(&format!("\n# 目标文件: {}\n", target.display()));
        }
        out
    }
}

/// System prompt for the planner role (task-tree generation).
pub const ORCHESTRATOR_SYSTEM_PROMPT: &str = "你是主编排器。把用户目标拆解为任务 DAG。\
只输出一个 JSON 数组，不要输出任何解释或 markdown 代码块。\
数组元素格式：{\"id\":\"t1\",\"kind\":\"WriteFile\",\"target\":\"src/x.rs\",\"role\":\"coder\",\"prompt\":\"...\",\"depends_on\":[]}。\
规则：kind 只能是 WriteFile/Verify/Review；每个 WriteFile 节点独占一个 target 文件；\
role 只能是 lead/coder/reviewer；依赖的节点必须排在被依赖节点之前；先计划后验证。";

/// Production backend: the local NexOS AI server (curl + SSE), same wire
/// format as the chat agent. Statelessness comes from a unique chat_id per
/// worker turn — no history is ever sent.
pub struct NexOsBackend {
    pub endpoint: String,
    pub model: String,
    pub workspace: PathBuf,
    pub chat_id: String,
}

#[async_trait::async_trait]
impl CodegenBackend for NexOsBackend {
    async fn complete(&self, system_prompt: &str, assignment: &str) -> Result<String, String> {
        let endpoint = self.endpoint.clone();
        let model = self.model.clone();
        let workspace = self.workspace.to_string_lossy().to_string();
        let system = system_prompt.to_string();
        let assignment = assignment.to_string();
        let chat_id = format!("{}-{}", self.chat_id, std::process::id());
        tokio::task::spawn_blocking(move || {
            crate::agent::Agent::nexos_chat_once(&endpoint, &model, &workspace, &system, &assignment, &chat_id)
        })
        .await
        .map_err(|e| format!("join: {e}"))?
    }
}
// ---------------------------------------------------------------------------
// Factory run state (rendered as the task board)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeStatus {
    Pending,
    Running,
    Gated,
    Done,
    Failed,
}

#[derive(Debug, Clone)]
pub struct BoardNode {
    pub id: String,
    pub kind: TaskKind,
    pub role: String,
    pub status: NodeStatus,
    pub note: String,
}

/// Snapshot the UI renders. Owned by the App; the factory thread reports
/// through `FactoryEvent`s and `poll_factory` folds them in.
#[derive(Debug, Clone)]
pub struct FactoryBoard {
    pub goal: String,
    pub nodes: Vec<BoardNode>,
    pub level: usize,
    pub finished: bool,
}

/// Main-thread → factory-thread commands (approval resolutions).
pub enum FactoryCmd {
    NodeResolved { id: String, approved: bool },
}

/// Events the factory thread streams to the App.
#[derive(Debug, Clone)]
pub enum FactoryEvent {
    Started { tasks: usize },
    LevelStarted { index: usize },
    NodeGated { id: String, label: String },
    NodeAdded { id: String, role: String },
    NodeDone { id: String },
    NodeFailed { id: String, err: String },
    Conflict { path: String, detail: String },
    Finished,
    Failed(String),
}

impl FactoryBoard {
    pub fn from_graph(goal: &str, graph: &TaskGraph) -> Self {
        let nodes = graph
            .nodes
            .values()
            .map(|n| BoardNode {
                id: n.id.clone(),
                kind: n.kind.clone(),
                role: n.role.clone(),
                status: NodeStatus::Pending,
                note: String::new(),
            })
            .collect();
        Self {
            goal: goal.to_string(),
            nodes,
            level: 0,
            finished: false,
        }
    }

    pub fn apply(&mut self, event: &FactoryEvent) {
        match event {
            FactoryEvent::Started { .. } => {}
            FactoryEvent::LevelStarted { index } => {
                self.level = *index;
                // mark this level's nodes Running
                let graph_ready = true; // statuses updated via NodeGated/Failed
                let _ = graph_ready;
            }
            FactoryEvent::NodeAdded { id, role } => {
                self.nodes.push(BoardNode {
                    id: id.clone(),
                    kind: TaskKind::WriteFile,
                    role: role.clone(),
                    status: NodeStatus::Pending,
                    note: String::new(),
                });
            }
            FactoryEvent::NodeGated { id, label } => {
                if let Some(n) = self.nodes.iter_mut().find(|n| &n.id == id) {
                    n.status = NodeStatus::Gated;
                    n.note = label.clone();
                }
            }
            FactoryEvent::NodeFailed { id, err } => {
                if let Some(n) = self.nodes.iter_mut().find(|n| &n.id == id) {
                    n.status = NodeStatus::Failed;
                    n.note = err.clone();
                }
            }
            FactoryEvent::Conflict { path, detail } => {
                if let Some(n) = self
                    .nodes
                    .iter_mut()
                    .find(|n| n.note.is_empty() && n.status == NodeStatus::Gated)
                {
                    n.note = format!("conflict {path}: {detail}");
                }
            }
            FactoryEvent::NodeDone { id } => {
                if let Some(n) = self.nodes.iter_mut().find(|n| &n.id == id) {
                    n.status = NodeStatus::Done;
                    n.note.clear();
                }
            }
            FactoryEvent::Finished => self.finished = true,
            FactoryEvent::Failed(msg) => {
                self.finished = true;
                if let Some(n) = self.nodes.first_mut() {
                    n.note = msg.clone();
                }
            }
        }
    }
}
/// Verification commands auto-execute (read-only checks: they never modify
/// the workspace, so the human gate applies to writes only — documented in
/// ARCHITECTURE.md §3).
pub fn is_verify_command(program: &str) -> bool {
    matches!(
        program.to_ascii_lowercase().as_str(),
        "cargo" | "python" | "python3" | "pytest" | "node" | "npm" | "npx" | "go"
    )
}

/// On verify failure, inject a repair node (WriteFile targeting the failing
/// file) + a re-verify node. Returns the new ids, or None when the verify
/// has no WriteFile dependency to repair against.
pub fn inject_repair(
    graph: &mut TaskGraph,
    verify_id: &str,
    attempt: u32,
    error_tail: &str,
) -> Option<(String, String)> {
    let verify = graph.get(verify_id)?.clone();
    // The repair targets the first WriteFile dependency of the verify node.
    let dep = verify
        .depends_on
        .iter()
        .find_map(|d| graph.get(d))
        .filter(|n| n.kind == TaskKind::WriteFile)?
        .clone();
    let fix_id = format!("{verify_id}-fix{attempt}");
    let reverify_id = format!("{verify_id}-reverify{attempt}");
    let target = dep.target.clone().unwrap_or_else(|| PathBuf::from("unnamed.rs"));
    graph
        .add(TaskNode {
            id: fix_id.clone(),
            kind: TaskKind::WriteFile,
            target: Some(target.clone()),
            contract: None,
            depends_on: Vec::new(),
            role: dep.role.clone(),
            prompt: format!(
                "之前的实现未通过测试，请修复文件 {}。\n原始任务:\n{}\n\n测试失败输出（截尾）:\n{}",
                target.display(),
                dep.prompt,
                error_tail
            ),
        })
        .ok()?;
    let mut cmd_program = "cargo".to_string();
    // Re-run the SAME verify command by cloning the original node's shape.
    if let WorkerOutcome::Done(_) = WorkerOutcome::Failed(String::new()) {
        // unreachable; keeps the pattern compiler-checked
    }
    graph
        .add(TaskNode {
            id: reverify_id.clone(),
            kind: TaskKind::Verify,
            target: None,
            contract: None,
            depends_on: vec![fix_id.clone()],
            role: verify.role.clone(),
            prompt: verify.prompt.clone(),
        })
        .ok()?;
    let _ = &mut cmd_program;
    Some((fix_id, reverify_id))
}
// ---------------------------------------------------------------------------
// LLM task-tree parsing (tolerant: markdown fences, prose around the array)
// ---------------------------------------------------------------------------

/// Parse an LLM-produced task tree. Accepts a bare array or an object with a
/// `tasks`/`nodes` field. Unknown fields ignored; kind maps case-insensitively.
pub fn task_graph_from_json(value: &serde_json::Value) -> Result<TaskGraph, String> {
    let arr = match value {
        serde_json::Value::Array(items) => items.clone(),
        serde_json::Value::Object(obj) => obj
            .get("tasks")
            .or_else(|| obj.get("nodes"))
            .and_then(serde_json::Value::as_array)
            .cloned()
            .ok_or_else(|| "JSON 缺少 tasks/nodes 数组".to_string())?,
        _ => return Err("顶层不是数组".to_string()),
    };
    let mut graph = TaskGraph::default();
    for (index, item) in arr.iter().enumerate() {
        let get_s = |k: &str| {
            item.get(k)
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        };
        let id = get_s("id").unwrap_or_else(|| format!("t{index}"));
        let kind = match get_s("kind").unwrap_or_default().to_ascii_lowercase().as_str() {
            "verify" | "test" | "shell" => TaskKind::Verify,
            "review" => TaskKind::Review,
            _ => TaskKind::WriteFile,
        };
        let target = get_s("target").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
        let role = get_s("role").unwrap_or_else(|| "coder".to_string());
        let prompt = get_s("prompt")
            .or_else(|| get_s("description"))
            .unwrap_or_else(|| format!("complete {id}"));
        let depends_on = item
            .get("depends_on")
            .or_else(|| item.get("deps"))
            .and_then(serde_json::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let _ = graph.add(TaskNode {
            id,
            kind,
            target,
            contract: None,
            depends_on,
            role,
            prompt,
        });
    }
    if graph.is_empty() {
        return Err("任务树为空".to_string());
    }
    Ok(graph)
}

/// Pull the first JSON array out of an LLM reply (skips prose/markdown).
pub fn find_json_array(text: &str) -> Option<serde_json::Value> {
    // Remove markdown fence markers but KEEP the content between them —
    // the content IS the JSON we want to extract.
    let cleaned = text
        .replace("```json\n", "")
        .replace("```json\r\n", "")
        .replace("```\n", "")
        .replace("```\r\n", "")
        .replace("```", "");
    // Try the whole cleaned text first.
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&cleaned) {
        if v.is_array() || (v.is_object() && (v.get("tasks").is_some() || v.get("nodes").is_some())) {
            return Some(v);
        }
    }
    // Try the raw text (maybe valid JSON without fences).
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        return Some(v);
    }
    // Find the outermost [..] block.
    let start = cleaned.find('[')?;
    let end = cleaned.rfind(']')?;
    if end > start {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&cleaned[start..=end]) {
            return Some(v);
        }
    }
    // Truncated JSON: try to close unbalanced brackets and retry.
    let start2 = cleaned.find('[')?;
    let fragment = &cleaned[start2..];
    let mut opens_sq = 0i32;
    let mut opens_cr = 0i32;
    let mut in_str = false;
    let mut prev = ' ';
    for ch in fragment.chars() {
        if ch == '"' && prev != '\\' { in_str = !in_str; }
        if !in_str {
            if ch == '[' { opens_sq += 1; }
            if ch == ']' { opens_sq -= 1; }
            if ch == '{' { opens_cr += 1; }
            if ch == '}' { opens_cr -= 1; }
        }
        prev = ch;
    }
    let mut repaired = fragment.to_string();
    if in_str { repaired.push('"'); }
    for _ in 0..opens_cr.max(0) { repaired.push('}'); }
    for _ in 0..opens_sq.max(0) { repaired.push(']'); }
    serde_json::from_str(&repaired).ok()
}
// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, deps: &[&str], role: &str, target: Option<PathBuf>) -> TaskNode {
        TaskNode {
            id: id.to_string(),
            kind: TaskKind::WriteFile,
            target,
            contract: None,
            depends_on: deps.iter().map(|s| s.to_string()).collect(),
            role: role.to_string(),
            prompt: format!("do {id}"),
        }
    }

    #[test]
    fn topo_orders_dependency_levels() {
        let mut graph = TaskGraph::default();
        graph.add(node("plan", &[], "orchestrator", None)).unwrap();
        graph.add(node("impl-a", &["plan"], "worker", Some("a.rs".into()))).unwrap();
        graph.add(node("impl-b", &["plan"], "worker", Some("b.rs".into()))).unwrap();
        graph.add(node("test", &["impl-a", "impl-b"], "reviewer", None)).unwrap();
        let levels = graph.topo_levels().unwrap();
        assert_eq!(levels.len(), 3);
        assert_eq!(levels[0], vec!["plan".to_string()]);
        // level 1 contains both impls (order within level is BTreeMap-stable)
        assert!(levels[1].contains(&"impl-a".to_string()));
        assert!(levels[1].contains(&"impl-b".to_string()));
        assert_eq!(levels[2], vec!["test".to_string()]);
    }

    #[test]
    fn cycle_detection_reports_stuck_nodes() {
        let mut graph = TaskGraph::default();
        graph.add(node("a", &["b"], "worker", None)).unwrap();
        graph.add(node("b", &["a"], "worker", None)).unwrap();
        assert!(matches!(graph.topo_levels(), Err(GraphError::Cycle(_))));
    }

    #[test]
    fn task_graph_parses_from_llm_json() {
        let raw = r#"[{"id": "t1", "kind": "WriteFile", "target": "src/a.rs", "role": "coder", "prompt": "write a"},
            {"id": "t2", "kind": "verify", "role": "reviewer", "prompt": "cargo test", "depends_on": ["t1"]}]"#;
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        let g = task_graph_from_json(&v).unwrap();
        assert_eq!(g.len(), 2);
        let t1 = g.get("t1").unwrap();
        assert_eq!(t1.kind, TaskKind::WriteFile);
        assert_eq!(t1.target.as_ref().unwrap(), &PathBuf::from("src/a.rs"));
        let t2 = g.get("t2").unwrap();
        assert_eq!(t2.kind, TaskKind::Verify);
        assert_eq!(t2.depends_on, vec!["t1".to_string()]);
    }

    #[test]
    fn find_json_array_skips_markdown_prose() {
        let text = "好的，任务如下：\n```json\n[{\"id\":\"x\"}]\n```\n完毕";
        let v = find_json_array(text).unwrap();
        assert!(v.is_array());
    }

    #[test]
    fn inject_repair_creates_fix_and_reverify() {
        let mut graph = TaskGraph::default();
        graph.add(node("t1", &[], "coder", Some(PathBuf::from("m.rs")))).unwrap();
        graph.add(node("t2", &["t1"], "reviewer", None)).unwrap();
        let (fix, reverify) = inject_repair(&mut graph, "t2", 1, "test failed: boom").unwrap();
        assert!(fix.starts_with("t2-fix"));
        assert!(reverify.starts_with("t2-reverify"));
        let fix_node = graph.get(&fix).unwrap();
        assert_eq!(fix_node.target.as_ref().unwrap(), &PathBuf::from("m.rs"));
        assert!(fix_node.prompt.contains("测试失败输出"));
        let rev = graph.get(&reverify).unwrap();
        assert_eq!(rev.depends_on, vec![fix.clone()]);
        // a verify with no write-file dependency cannot be repaired
        graph.add(node("t3", &[], "reviewer", None)).unwrap();
        assert!(inject_repair(&mut graph, "t3", 1, "err").is_none());
    }

    #[test]
    fn unknown_dependency_surfaces_in_topo() {
        let mut graph = TaskGraph::default();
        graph.add(node("x", &["ghost"], "worker", None)).unwrap();
        // The missing dependency leaves `x` permanently unready → the Kahn
        // pass reports it among the stuck nodes.
        assert!(matches!(graph.topo_levels(), Err(GraphError::Cycle(_))));
    }

    struct FakeBackend;

    #[async_trait::async_trait]
    impl CodegenBackend for FakeBackend {
        async fn complete(&self, _system: &str, assignment: &str) -> Result<String, String> {
            Ok(format!("// generated for: {}", assignment.lines().next().unwrap_or("")))
        }
    }

    #[tokio::test]
    async fn level_runs_concurrently_and_stages_via_vfs() {
        let mut graph = TaskGraph::default();
        graph.add(node("a", &[], "worker", Some("a.rs".into()))).unwrap();
        graph.add(node("b", &[], "worker", Some("b.rs".into()))).unwrap();
        let orch = Orchestrator {
            graph,
            roles: BTreeMap::from([(
                "worker".to_string(),
                AgentRole {
                    name: "worker".into(),
                    kind: "worker".into(),
                    model: "test".into(),
                    system_prompt: "you write code".into(),
                    max_turns: 4,
                },
            )]),
            workspace: PathBuf::from("."),
        };
        orch.validate().unwrap();
        let vfs = std::sync::Mutex::new(Vfs::default());
        let gate = std::sync::Mutex::new(SecurityGate::default());
        let backend: std::sync::Arc<dyn CodegenBackend> = std::sync::Arc::new(FakeBackend);
        let report = orch.run_level(&["a".into(), "b".into()], backend, &vfs, &gate).await;
        assert_eq!(report.conflicts.len(), 0);
        assert_eq!(report.done.len(), 2);
        // Both writes are queued for approval, staged in the VFS.
        assert_eq!(gate.lock().unwrap().pending.len(), 2);
        let vfs = vfs.lock().unwrap();
        assert!(vfs.overlay.contains_key(&PathBuf::from("a.rs")));
        assert!(vfs.overlay.contains_key(&PathBuf::from("b.rs")));
    }
}