//! Windows process-spawn helper for npm-installed CLI tools.
//!
//! npm installs global CLIs as batch shims: `opencode.cmd` (+ `.ps1` and
//! an extensionless sh script) in `%APPDATA%\npm`, pointing at the real
//! executable buried in `node_modules`. `std::process::Command` on
//! Windows goes through `CreateProcess`, which only resolves `.exe`
//! files on PATH — spawning `opencode` directly fails with NotFound
//! even though the tool is installed and works from every shell.
//! Routing such commands through `cmd /d /c` gives the child the same
//! PATH + PATHEXT lookup a user gets when typing the command.

use std::process::Command;

/// Build a `Command` that can launch `program` even when it is an
/// npm-style `.cmd`/`.bat` shim. Windows-only wrapping; other platforms
/// spawn `program` unchanged.
pub fn command(program: &str) -> Command {
    #[cfg(windows)]
    {
        if spawnable_by_create_process(program) {
            return Command::new(program);
        }
        let mut cmd = Command::new("cmd");
        // /d skips registry AutoRun scripts: faster and side-effect free.
        cmd.arg("/d").arg("/c").arg(program);
        cmd
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

/// True when `std::process::Command` can spawn `program` on Windows
/// without a shell. `CreateProcess` searches PATH for `.exe`/`.com`
/// only; batch shims (`.cmd`/`.bat`) and bare names must go through
/// `cmd.exe`, which honors PATHEXT.
#[cfg(windows)]
fn spawnable_by_create_process(program: &str) -> bool {
    let normalized = program.replace('/', "\\");
    let name = normalized.rsplit('\\').next().unwrap_or(&normalized);
    match name.rsplit_once('.') {
        Some((_, ext)) => ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("com"),
        // Bare name without extension: could be a real `.exe`, but it
        // could equally be an npm shim — let cmd.exe decide (it also
        // finds `.exe`, so nothing is lost).
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic regression test: an npm-style `.cmd` shim placed on
    /// PATH must be found by bare name, and its arguments (including cmd
    /// metacharacters inside quoted args) must arrive intact.
    #[cfg(windows)]
    #[test]
    fn bare_npm_shim_name_is_found_and_args_survive() {
        let dir = std::env::temp_dir().join(format!("tc-wincmd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shim = dir.join("tc_fake_shim.cmd");
        // The shim forwards everything (%*), like npm's generated shims.
        std::fs::write(&shim, "@echo off\r\necho START%*END\r\n").unwrap();

        let mut cmd = command("tc_fake_shim");
        let path = std::env::var("PATH").unwrap_or_default();
        cmd.env("PATH", format!("{};{}", dir.display(), path));

        let out = cmd
            .args(["run", "--model", "auto", "hello & world"])
            .output()
            .expect("spawn must succeed");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("STARTrun --model auto \"hello & world\"END")
                || stdout.contains("STARTrun --model auto hello & worldEND"),
            "stdout: {stdout:?}"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Real-world smoke test on machines where opencode is installed via
    /// npm: this is the exact spawn that used to fail with NotFound.
    #[cfg(windows)]
    #[test]
    fn opencode_spawns_via_helper() {
        match command("opencode").arg("--version").output() {
            Ok(out) => {
                assert!(
                    out.status.success(),
                    "opencode --version failed: {:?}",
                    out.status
                );
                let v = String::from_utf8_lossy(&out.stdout);
                assert!(!v.trim().is_empty(), "no version output: {v:?}");
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // opencode not installed on this machine — mechanics are
                // covered by the fake-shim test above.
            }
            Err(e) => panic!("unexpected spawn error: {e}"),
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn plain_names_spawn_unchanged() {
        let out = command("sh").arg("-c").arg("echo ok").output().unwrap();
        assert!(out.status.success());
    }
}
