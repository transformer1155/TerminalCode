//! Security gate + virtual file system (VFS).
//!
//! Every side-effectful agent operation (file write / shell exec) is
//! intercepted here and rendered as an approval card in the TUI. Nothing
//! touches the disk until a human presses [Y]/[N] (or an allow-list policy
//! auto-approves).
//!
//! ```text
//! Worker/Agent ──GateOp──▶ SecurityGate(queue) ──[Y]──▶ VFS.apply() ──▶ disk
//!                                 │
//!                                 └──[N]──▶ denial fed back to the agent
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Gate operations
// ---------------------------------------------------------------------------

/// One interceptable, side-effectful operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateOp {
    /// Overwrite/create a file. `old` = current disk content (None = new).
    WriteFile {
        path: PathBuf,
        old: Option<String>,
        new: String,
    },
    /// Execute a command in the workspace.
    ShellExec {
        program: String,
        args: Vec<String>,
        cwd: PathBuf,
    },
}

impl GateOp {
    /// Short human label for the approval card.
    pub fn label(&self) -> String {
        match self {
            GateOp::WriteFile { path, .. } => format!("write_file {}", path.display()),
            GateOp::ShellExec { program, args, .. } => {
                format!("shell_exec {} {}", program, args.join(" "))
            }
        }
    }

    /// Path this op touches, if any (used for conflict detection).
    pub fn target(&self) -> Option<&Path> {
        match self {
            GateOp::WriteFile { path, .. } => Some(path),
            GateOp::ShellExec { .. } => None,
        }
    }
}

/// A pending approval card.
#[derive(Debug, Clone)]
pub struct Placement {
    pub id: u64,
    pub op: GateOp,
    /// Unified-diff-style preview (write ops only).
    pub diff: Option<String>,
    /// Owner task/agent (display only).
    pub origin: String,
}

/// The decision a human (or policy) makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
    /// Allow this op and auto-allow identical-path ops for the session.
    AllowAll,
}

/// Policy that can auto-resolve placements without a human.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatePolicy {
    /// Auto-allow writes under these roots (absolute or relative to ws).
    pub auto_allow_roots: Vec<PathBuf>,
    /// Auto-allow read-only shells? Default: never auto-allow shell.
    pub auto_allow_shell: bool,
}

impl Default for GatePolicy {
    fn default() -> Self {
        Self {
            auto_allow_roots: Vec::new(),
            auto_allow_shell: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Virtual file system (layered writes + conflict detection)
// ---------------------------------------------------------------------------

/// One file version held in the overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub content: String,
    /// Which task/agent produced this version.
    pub origin: String,
}

/// What happens when two writers touch the same path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MergePolicy {
    /// Second write is rejected; goes to the approval queue as a conflict.
    #[default]
    RejectConflicts,
    /// Last writer wins silently (dangerous; for trusted templates).
    LastWriteWins,
}

#[derive(Debug, Default)]
pub struct Vfs {
    /// path → entry. Single overlay is enough for the skeleton: workers
    /// write here, and only *approved* entries are flushed to disk.
    pub overlay: BTreeMap<PathBuf, FileEntry>,
    pub policy: MergePolicy,
}

impl Vfs {
    /// Stage a write. Returns Err(conflict description) on RejectConflicts
    /// collisions (different origin, different content, same path).
    pub fn stage(
        &mut self,
        path: &Path,
        content: &str,
        origin: &str,
    ) -> Result<(), String> {
        if let Some(existing) = self.overlay.get(path) {
            if existing.content == content {
                return Ok(()); // identical write is a no-op
            }
            match self.policy {
                MergePolicy::LastWriteWins => {}
                MergePolicy::RejectConflicts => {
                    return Err(format!(
                        "VFS conflict: {} already staged by {}",
                        path.display(),
                        existing.origin
                    ));
                }
            }
        }
        self.overlay.insert(
            path.to_path_buf(),
            FileEntry {
                content: content.to_string(),
                origin: origin.to_string(),
            },
        );
        Ok(())
    }

    /// Peek the effective content of a path (overlay first, then disk).
    pub fn read(&self, path: &Path) -> Option<String> {
        if let Some(entry) = self.overlay.get(path) {
            return Some(entry.content.clone());
        }
        std::fs::read_to_string(path).ok()
    }

    /// Flush one approved entry to disk.
    pub fn flush(&self, path: &Path) -> std::io::Result<()> {
        let Some(entry) = self.overlay.get(path) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "nothing staged",
            ));
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, &entry.content)
    }

    /// Drop a staged entry (denied write).
    pub fn discard(&mut self, path: &Path) {
        self.overlay.remove(path);
    }
}

/// A deferred tool call that waits behind its approval.
#[derive(Debug, Clone)]
pub struct Deferred {
    pub placement: Placement,
    /// Serialized tool call to re-run after approval (agent backend).
    pub tool_call_json: Option<serde_json::Value>,
}

// ---------------------------------------------------------------------------
// SecurityGate
// ---------------------------------------------------------------------------

/// The approval queue. UI renders `pending()`; human decisions come back
/// through `decide()`.
#[derive(Debug, Default)]
pub struct SecurityGate {
    counter: u64,
    pub pending: Vec<Placement>,
    /// Tool calls parked until their placement is decided.
    pub deferred: Vec<Deferred>,
    /// Session-wide "allow all" from the [a] key.
    pub allow_all: bool,
    pub policy: GatePolicy,
}

impl SecurityGate {
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Queue an operation for approval. Returns Some(id), or None when the
    /// policy auto-approved it (caller may proceed immediately).
    pub fn request(
        &mut self,
        op: GateOp,
        origin: &str,
        diff: Option<String>,
    ) -> Option<u64> {
        // Policy fast-paths.
        if let GateOp::ShellExec { .. } = &op {
            if !self.policy.auto_allow_shell {
                // fall through to queue
            }
        }
        if let Some(target) = op.target() {
            if self
                .policy
                .auto_allow_roots
                .iter()
                .any(|root| target.starts_with(root))
            {
                return None; // auto-approved by policy
            }
        }
        if self.allow_all {
            return None; // [a] pressed earlier: session-wide pass
        }
        self.counter += 1;
        let id = self.counter;
        self.pending.push(Placement {
            id,
            op,
            diff,
            origin: origin.to_string(),
        });
        Some(id)
    }

    /// Resolve the head placement. Returns the resolved placement so the
    /// caller can execute (Allow) or report denial (Deny).
    pub fn decide(&mut self, decision: Decision) -> Option<Placement> {
        match decision {
            Decision::AllowAll => {
                self.allow_all = true;
                let head = self.pending.pop_front_value();
                head
            }
            Decision::Allow => self.pending.pop_front_value(),
            Decision::Deny => self.pending.pop_front_value(),
        }
    }

    /// Deny everything (Esc on the approval stack).
    pub fn deny_all(&mut self) -> Vec<Placement> {
        std::mem::take(&mut self.pending)
    }
}

/// Tiny helper: Vec::remove(0) without cloning semantics noise.
trait PopFront<T> {
    fn pop_front_value(&mut self) -> Option<T>;
}

impl<T> PopFront<T> for Vec<T> {
    fn pop_front_value(&mut self) -> Option<T> {
        if self.is_empty() {
            None
        } else {
            Some(self.remove(0))
        }
    }
}

// ---------------------------------------------------------------------------
// Diff rendering helper (compact unified diff, no external crate)
// ---------------------------------------------------------------------------

/// Minimal line-level diff summary: counts + per-line +/- markers, capped.
pub fn unified_diff(old: Option<&str>, new: &str, max_lines: usize) -> String {
    let old_lines: Vec<&str> = old.unwrap_or("").lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut out = Vec::new();
    // Cheap LCS-free diff: prefix/suffix trim, then mark the changed span.
    let mut p = 0usize;
    while p < old_lines.len() && p < new_lines.len() && old_lines[p] == new_lines[p] {
        p += 1;
    }
    let mut s_old = old_lines.len();
    let mut s_new = new_lines.len();
    while s_old > p && s_new > p && old_lines[s_old - 1] == new_lines[s_new - 1] {
        s_old -= 1;
        s_new -= 1;
    }
    for (i, line) in old_lines[p..s_old].iter().enumerate() {
        if out.len() >= max_lines {
            break;
        }
        out.push(format!("-{}", line));
        let _ = i;
    }
    for line in new_lines[p..s_new].iter() {
        if out.len() >= max_lines {
            out.push(format!("… (+{} more)", s_new - p - (out.len() - s_new.min(s_new))));
            break;
        }
        out.push(format!("+{}", line));
    }
    format!(
        "--- (−{} +{})\n{}",
        s_old - p,
        s_new - p,
        out.join("\n")
    )
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_queues_and_resolves_in_order() {
        let mut gate = SecurityGate::default();
        let id1 = gate.request(
            GateOp::WriteFile {
                path: PathBuf::from("a.rs"),
                old: None,
                new: "fn a() {}".into(),
            },
            "worker-1",
            None,
        );
        let _id2 = gate.request(
            GateOp::ShellExec {
                program: "cargo".into(),
                args: vec!["test".into()],
                cwd: PathBuf::from("."),
            },
            "worker-2",
            None,
        );
        assert!(!gate.is_empty());
        assert_eq!(id1, Some(1));

        let head = gate.decide(Decision::Allow).unwrap();
        assert!(matches!(head.op, GateOp::WriteFile { .. }));
        // deny the shell op
        let head = gate.decide(Decision::Deny).unwrap();
        assert!(matches!(head.op, GateOp::ShellExec { .. }));
        assert!(gate.is_empty());
    }

    #[test]
    fn allow_all_short_circuits_subsequent_requests() {
        let mut gate = SecurityGate::default();
        gate.decide(Decision::AllowAll); // presses [a]
        let id = gate.request(
            GateOp::WriteFile {
                path: PathBuf::from("b.rs"),
                old: None,
                new: "x".into(),
            },
            "w",
            None,
        );
        assert_eq!(id, None, "[a] must auto-approve");
        assert!(gate.is_empty());
    }

    #[test]
    fn vfs_stages_and_conflicts() {
        let mut vfs = Vfs {
            policy: MergePolicy::RejectConflicts,
            ..Default::default()
        };
        vfs.stage(Path::new("m.rs"), "v1", "worker-A").unwrap();
        // identical write: no-op
        vfs.stage(Path::new("m.rs"), "v1", "worker-A").unwrap();
        // conflicting write from another worker: rejected
        let err = vfs.stage(Path::new("m.rs"), "v2", "worker-B").unwrap_err();
        assert!(err.contains("conflict"));
        // last-write-wins policy accepts
        vfs.policy = MergePolicy::LastWriteWins;
        vfs.stage(Path::new("m.rs"), "v2", "worker-B").unwrap();
        assert_eq!(vfs.read(Path::new("m.rs")).unwrap(), "v2");
    }

    #[test]
    fn unified_diff_marks_changed_span() {
        let diff = unified_diff(Some("a\nb\nc"), "a\nB\nc", 20);
        assert!(diff.contains("-b"));
        assert!(diff.contains("+B"));
        assert!(!diff.contains("-a"));
    }
}