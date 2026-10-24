//! Process helpers for agent dispatch: command templates, program lookup (Windows `PATHEXT`
//! aware), git worktrees, and killing whole process trees. No database access here.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Error, Result};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Command template used when the user hasn't configured one for an agent.
/// These are only *defaults*: they are editable per agent in the settings.
pub fn default_command(agent: &str) -> Option<&'static str> {
    let a = agent.to_ascii_lowercase();
    if a.starts_with("claude") {
        Some(
            r#"claude -p --permission-mode acceptEdits --allowedTools "Bash(tudoli *)" "Bash(git *)""#,
        )
    } else if a.starts_with("codex") {
        Some("codex exec")
    } else {
        None
    }
}

/// How the prompt reaches the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptMode {
    /// `{prompt}` appears in the template: passed as one argument.
    Argument,
    /// `{prompt_file}` appears in the template: path of a file with the prompt.
    File,
    /// Neither placeholder: the prompt is written to the agent's standard input.
    Stdin,
}

pub fn prompt_mode(template: &str) -> PromptMode {
    if template.contains("{prompt}") {
        PromptMode::Argument
    } else if template.contains("{prompt_file}") {
        PromptMode::File
    } else {
        PromptMode::Stdin
    }
}

/// Split a command template into arguments (single/double quotes, no shell, backslashes are
/// literal so Windows paths survive; `\"` inside double quotes is a quote).
pub fn split_command(input: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if q == '"' && c == '\\' && matches!(chars.peek(), Some('"')) {
                    cur.push('"');
                    chars.next();
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    in_token = true;
                }
                c if c.is_whitespace() => {
                    if in_token {
                        out.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                }
                _ => {
                    cur.push(c);
                    in_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err(Error::validation("unterminated quote in the agent command"));
    }
    if in_token {
        out.push(cur);
    }
    if out.is_empty() {
        return Err(Error::validation("the agent command is empty"));
    }
    Ok(out)
}

/// Substitute `{prompt}`, `{prompt_file}`, `{ref}` and `{cwd}` in every argument.
pub fn fill_placeholders(
    args: &[String],
    prompt: &str,
    prompt_file: &Path,
    task_ref: &str,
    cwd: &Path,
) -> Vec<String> {
    args.iter()
        .map(|a| {
            a.replace("{prompt_file}", &prompt_file.to_string_lossy())
                .replace("{prompt}", prompt)
                .replace("{ref}", task_ref)
                .replace("{cwd}", &cwd.to_string_lossy())
        })
        .collect()
}

#[cfg(windows)]
fn executable_extensions() -> Vec<String> {
    std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
        .split(';')
        .filter(|e| !e.is_empty())
        .map(|e| e.to_string())
        .collect()
}

fn is_executable_file(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Find `program` the way a shell would: explicit paths as given, otherwise search `search_path`
/// (default: `$PATH`). On Windows every `PATHEXT` extension is tried, so npm shims such as
/// `claude.cmd` are found. `extra_dirs` are searched first (e.g. the folder of the `tudoli` binary).
pub fn resolve_program(
    program: &str,
    extra_dirs: &[PathBuf],
    search_path: Option<&OsStr>,
) -> Option<PathBuf> {
    let candidates = |dir: &Path| -> Vec<PathBuf> {
        let base = dir.join(program);
        #[cfg(windows)]
        {
            let mut v = Vec::new();
            if Path::new(program).extension().is_some() {
                v.push(base.clone());
            }
            for ext in executable_extensions() {
                v.push(PathBuf::from(format!("{}{}", base.display(), ext)));
            }
            v
        }
        #[cfg(not(windows))]
        {
            vec![base]
        }
    };
    if program.contains('/') || program.contains('\\') {
        return candidates_for_path(Path::new(program));
    }
    let path_var: OsString = search_path
        .map(OsStr::to_os_string)
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let dirs: Vec<PathBuf> = extra_dirs
        .iter()
        .cloned()
        .chain(std::env::split_paths(&path_var))
        .collect();
    dirs.iter()
        .flat_map(|d| candidates(d))
        .find(|c| is_executable_file(c))
}

fn candidates_for_path(p: &Path) -> Option<PathBuf> {
    if is_executable_file(p) {
        return Some(p.to_path_buf());
    }
    #[cfg(windows)]
    {
        for ext in executable_extensions() {
            let c = PathBuf::from(format!("{}{}", p.display(), ext));
            if is_executable_file(&c) {
                return Some(c);
            }
        }
    }
    None
}

/// Build a `Command` that doesn't pop up a console window on Windows.
pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Put the child in its own process group so the whole tree can be signalled (Unix).
pub fn isolate_process_group(c: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = c;
    }
}

/// Terminate a process and everything it started. `force` = SIGKILL on Unix (Windows is always forced).
pub fn kill_tree(pid: u32, force: bool) -> Result<()> {
    #[cfg(windows)]
    {
        let _ = force;
        let status = command(Path::new("taskkill"))
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(Error::Conflict(format!(
                "could not stop process {pid} (already finished?)"
            )));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let sig = if force { "-KILL" } else { "-TERM" };
        // Negative pid = the whole process group (the runner starts agents in their own group).
        let group = Command::new("kill")
            .args([sig, "--", &format!("-{pid}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !group.success() {
            let single = Command::new("kill")
                .args([sig, &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()?;
            if !single.success() {
                return Err(Error::Conflict(format!(
                    "could not stop process {pid} (already finished?)"
                )));
            }
        }
        Ok(())
    }
}

pub fn pid_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let out = command(Path::new("tasklist"))
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output();
        match out {
            Ok(o) => String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")),
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

fn git(repo: &Path) -> Result<Command> {
    let program = resolve_program("git", &[], None).ok_or_else(|| {
        Error::validation("git was not found on PATH (needed for isolated worktrees)")
    })?;
    let mut c = command(&program);
    c.arg("-C").arg(repo).stdin(Stdio::null());
    Ok(c)
}

fn git_output(mut c: Command) -> Result<(bool, String)> {
    let out = c.output()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok((out.status.success(), text.trim().to_string()))
}

/// Create (or reuse) a worktree for `branch` at `path`. Returns the worktree path.
pub fn ensure_worktree(repo: &Path, path: &Path, branch: &str) -> Result<()> {
    if path.join(".git").exists() {
        return Ok(()); // reuse an earlier worktree for the same task
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut check = git(repo)?;
    check.args([
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("refs/heads/{branch}"),
    ]);
    let branch_exists = git_output(check)?.0;

    let mut add = git(repo)?;
    add.args(["worktree", "add"]);
    if branch_exists {
        add.arg(path).arg(branch);
    } else {
        add.arg("-b").arg(branch).arg(path);
    }
    let (ok, text) = git_output(add)?;
    if !ok {
        return Err(Error::validation(format!(
            "git worktree add failed: {text}\n(does the repository have at least one commit?)"
        )));
    }
    Ok(())
}

/// stdout of `git -C <repo> <args>` when it succeeds.
pub fn git_text(repo: &Path, args: &[&str]) -> Option<String> {
    let mut c = git(repo).ok()?;
    c.args(args).stderr(Stdio::null());
    let out = c.output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

/// Is `dir` inside a git work tree?
pub fn is_git_repo(dir: &Path) -> bool {
    git(dir)
        .map(|mut c| {
            c.args(["rev-parse", "--is-inside-work-tree"]);
            git_output(c).map(|(ok, _)| ok).unwrap_or(false)
        })
        .unwrap_or(false)
}

/// Check that an agent command can be started: the program must be found and spawn. Its
/// `--version` output is shown when available (not every program supports the flag).
pub fn probe_command(template: &str, extra_dirs: &[PathBuf]) -> Result<String> {
    let args = split_command(template)?;
    let program = resolve_program(&args[0], extra_dirs, None)
        .ok_or_else(|| Error::not_found(format!("'{}' was not found on PATH", args[0])))?;
    let mut c = command(&program);
    c.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| {
        Error::validation(format!("{} could not be started: {e}", program.display()))
    })?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait()? {
            let out = child.wait_with_output()?;
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let first = text.lines().next().unwrap_or("").trim().to_string();
            return Ok(if status.success() && !first.is_empty() {
                format!("{} — {first}", program.display())
            } else {
                format!("found {} (no version information)", program.display())
            });
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            return Ok(format!(
                "found {} (it did not answer --version)",
                program.display()
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_commands() {
        assert_eq!(
            split_command("claude -p --permission-mode acceptEdits").unwrap(),
            ["claude", "-p", "--permission-mode", "acceptEdits"]
        );
        assert_eq!(
            split_command(r#"sh -c "echo 'a b' && echo \"q\"""#).unwrap(),
            ["sh", "-c", "echo 'a b' && echo \"q\""]
        );
        assert_eq!(
            split_command(r"C:\Users\me\bin\claude.cmd -p").unwrap(),
            [r"C:\Users\me\bin\claude.cmd", "-p"]
        );
        assert_eq!(split_command(r#"tool '' x"#).unwrap(), ["tool", "", "x"]);
        assert!(split_command("a 'b").is_err());
        assert!(split_command("   ").is_err());
    }

    #[test]
    fn detects_prompt_modes_and_fills_placeholders() {
        assert_eq!(prompt_mode("claude -p"), PromptMode::Stdin);
        assert_eq!(prompt_mode("x {prompt}"), PromptMode::Argument);
        assert_eq!(prompt_mode("x --file {prompt_file}"), PromptMode::File);
        let args = split_command("x {prompt} {prompt_file} {ref} {cwd}").unwrap();
        let out = fill_placeholders(
            &args,
            "do it",
            Path::new("/tmp/p.md"),
            "WEB-1",
            Path::new("/repo"),
        );
        assert_eq!(out, ["x", "do it", "/tmp/p.md", "WEB-1", "/repo"]);
    }

    #[test]
    fn default_commands() {
        assert!(default_command("claude").unwrap().starts_with("claude -p"));
        assert!(default_command("Claude-Code").is_some());
        assert_eq!(default_command("codex"), Some("codex exec"));
        assert!(default_command("someone").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn resolves_programs_on_unix() {
        let sh = resolve_program("sh", &[], None).unwrap();
        assert!(sh.is_absolute());
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("myagent");
        std::fs::write(&script, "#!/bin/sh\necho hi\n").unwrap();
        assert!(
            resolve_program("myagent", &[dir.path().to_path_buf()], None).is_none(),
            "not executable yet"
        );
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            resolve_program("myagent", &[dir.path().to_path_buf()], None).unwrap(),
            script
        );
        assert!(resolve_program("definitely-not-a-program-xyz", &[], None).is_none());
        assert!(probe_command("sh", &[]).is_ok());
        assert!(probe_command("definitely-not-a-program-xyz -p", &[]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn resolves_cmd_shims_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("fakeagent.cmd"), "@echo off\r\necho hi\r\n").unwrap();
        let found = resolve_program("fakeagent", &[dir.path().to_path_buf()], None).unwrap();
        assert!(found
            .to_string_lossy()
            .to_lowercase()
            .ends_with("fakeagent.cmd"));
        assert!(resolve_program("cmd", &[], None).is_some());
    }
}
