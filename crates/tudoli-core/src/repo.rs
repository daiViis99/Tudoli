//! Read-only view of a project's repository folder: file tree, key documents and recent history.
//!
//! This is what lets Tudoli (and the agents it starts) understand what a project is about
//! without the user explaining it. Everything stays inside the repository folder; likely secrets
//! (`.env`, keys, credentials) are never listed or read.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::runner;

const MAX_FILES: usize = 400;
const MAX_DOC_CHARS: usize = 4000;
const MAX_DOCS_TOTAL: usize = 24_000;
const MAX_READ_BYTES: u64 = 64 * 1024;
const MAX_WALK_FILES: usize = 20_000;

/// Directories that never contain anything worth showing.
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    "__pycache__",
    ".gradle",
    ".idea",
    ".vscode",
    "vendor",
    "coverage",
    ".cache",
    ".turbo",
    ".svelte-kit",
];

/// Documents that explain a project, in the order they are shown.
const DOC_NAMES: &[&str] = &[
    "README.md",
    "README",
    "README.rst",
    "README.txt",
    "CLAUDE.md",
    "AGENTS.md",
    "CONTRIBUTING.md",
    "ARCHITECTURE.md",
    "package.json",
    "Cargo.toml",
    "pyproject.toml",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "composer.json",
    "Gemfile",
    "Makefile",
    "docker-compose.yml",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RepoDoc {
    pub path: String,
    pub excerpt: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RepoContext {
    pub root: String,
    pub is_git: bool,
    pub branch: Option<String>,
    /// Last commits, newest first (`<hash> <subject>`).
    pub recent_commits: Vec<String>,
    /// Uncommitted changes (`git status --short`), if any.
    pub changes: Vec<String>,
    pub file_count: usize,
    /// Relative paths (forward slashes), at most 400; `files_truncated` tells if there are more.
    pub files: Vec<String>,
    pub files_truncated: bool,
    /// Number of files per extension, most common first.
    pub languages: Vec<(String, usize)>,
    pub docs: Vec<RepoDoc>,
}

/// True for files that probably contain secrets: never listed, never read.
pub fn is_secret_path(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    name == ".env"
        || name.starts_with(".env.")
            && !name.ends_with(".example")
            && !name.ends_with(".sample")
            && !name.ends_with(".template")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.ends_with(".p12")
        || name.ends_with(".pfx")
        || name.ends_with(".keystore")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
        || name == ".npmrc"
        || name == ".pypirc"
        || name == ".netrc"
        || name.contains("credentials")
        || name.contains("secret")
        || lower
            .split('/')
            .any(|p| p == ".ssh" || p == ".aws" || p == ".gnupg")
}

fn normalize_rel(path: &Path, root: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(path);
                }
            } else if ft.is_file() {
                if let Some(rel) = normalize_rel(&path, root) {
                    out.push(rel);
                }
            }
            if out.len() >= MAX_WALK_FILES {
                return out;
            }
        }
    }
    out
}

/// All files of the repository (tracked and untracked-but-not-ignored when it is a git repo).
fn list_files(root: &Path, is_git: bool) -> Vec<String> {
    let mut files: Vec<String> = if is_git {
        runner::git_text(
            root,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
            ],
        )
        .map(|t| {
            t.split('\0')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| walk(root))
    } else {
        walk(root)
    };
    files.retain(|f| !is_secret_path(f) && !f.split('/').any(|p| SKIP_DIRS.contains(&p)));
    files.sort();
    files.dedup();
    files
}

fn excerpt(path: &Path) -> Option<(String, bool)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes).to_string();
    if text.chars().count() > MAX_DOC_CHARS {
        Some((text.chars().take(MAX_DOC_CHARS).collect(), true))
    } else {
        Some((text, false))
    }
}

/// Summarize the repository at `root`.
pub fn scan(root: &Path) -> Result<RepoContext> {
    if !root.is_dir() {
        return Err(Error::not_found(format!(
            "repository folder {}",
            root.display()
        )));
    }
    let is_git = runner::git_text(root, &["rev-parse", "--is-inside-work-tree"])
        .is_some_and(|t| t.trim() == "true");
    let all = list_files(root, is_git);

    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for f in &all {
        let name = f.rsplit('/').next().unwrap_or(f);
        if let Some((_, ext)) = name.rsplit_once('.') {
            if !ext.is_empty() && ext.len() <= 8 {
                *counts.entry(ext.to_ascii_lowercase()).or_default() += 1;
            }
        }
    }
    let mut languages: Vec<(String, usize)> = counts.into_iter().collect();
    languages.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    languages.truncate(8);

    let mut docs = Vec::new();
    let mut total = 0;
    for name in DOC_NAMES {
        // Root documents, plus docs/ one level deep for the markdown ones.
        let candidates: Vec<String> = all
            .iter()
            .filter(|f| {
                f.as_str() == *name
                    || (name.ends_with(".md") && f.eq_ignore_ascii_case(&format!("docs/{name}")))
            })
            .cloned()
            .collect();
        for rel in candidates {
            if total >= MAX_DOCS_TOTAL {
                break;
            }
            if let Some((text, truncated)) = excerpt(&root.join(&rel)) {
                total += text.len();
                docs.push(RepoDoc {
                    path: rel,
                    excerpt: text,
                    truncated,
                });
            }
        }
    }

    let (branch, recent_commits, changes) = if is_git {
        (
            runner::git_text(root, &["rev-parse", "--abbrev-ref", "HEAD"])
                .map(|b| b.trim().to_string())
                .filter(|b| !b.is_empty()),
            runner::git_text(root, &["log", "-n", "10", "--pretty=format:%h %s"])
                .map(|t| t.lines().map(str::to_string).collect())
                .unwrap_or_default(),
            runner::git_text(root, &["status", "--short"])
                .map(|t| {
                    t.lines()
                        .take(40)
                        .map(str::to_string)
                        .filter(|l| !is_secret_path(l.get(3..).unwrap_or(l)))
                        .collect()
                })
                .unwrap_or_default(),
        )
    } else {
        (None, Vec::new(), Vec::new())
    };

    let file_count = all.len();
    let files_truncated = file_count > MAX_FILES;
    Ok(RepoContext {
        root: root.display().to_string(),
        is_git,
        branch,
        recent_commits,
        changes,
        file_count,
        files: all.into_iter().take(MAX_FILES).collect(),
        files_truncated,
        languages,
        docs,
    })
}

impl RepoContext {
    /// Compact text form for prompts (agents, the voice assistant).
    pub fn to_prompt(&self, max_files: usize) -> String {
        let mut s = format!("Repository: {}\n", self.root);
        if let Some(b) = &self.branch {
            s.push_str(&format!("Branch: {b}\n"));
        }
        if !self.languages.is_empty() {
            let langs: Vec<String> = self
                .languages
                .iter()
                .map(|(e, n)| format!(".{e}: {n}"))
                .collect();
            s.push_str(&format!(
                "Files: {} ({})\n",
                self.file_count,
                langs.join(", ")
            ));
        }
        if !self.recent_commits.is_empty() {
            s.push_str("\nRecent commits:\n");
            for c in &self.recent_commits {
                s.push_str(&format!("- {c}\n"));
            }
        }
        s.push_str("\nFile tree:\n");
        for f in self.files.iter().take(max_files) {
            s.push_str(&format!("{f}\n"));
        }
        if self.file_count > max_files {
            s.push_str(&format!(
                "… and {} more files\n",
                self.file_count - max_files.min(self.file_count)
            ));
        }
        for d in &self.docs {
            s.push_str(&format!(
                "\n--- {} ---\n{}{}\n",
                d.path,
                d.excerpt.trim_end(),
                if d.truncated { "\n[…truncated]" } else { "" }
            ));
        }
        s
    }
}

/// Read one text file inside `root`. Refuses paths outside the repository, likely secrets,
/// binaries and very large files.
pub fn read_file(root: &Path, rel: &str) -> Result<String> {
    let rel = rel.trim().trim_start_matches(['/', '\\']);
    if rel.is_empty() {
        return Err(Error::validation("a file path is required"));
    }
    if is_secret_path(&rel.replace('\\', "/")) {
        return Err(Error::PermissionDenied {
            agent: "tudoli".into(),
            action: format!("read {rel} (it may contain secrets)"),
        });
    }
    let root_c: PathBuf = std::fs::canonicalize(root)?;
    let full = std::fs::canonicalize(root_c.join(rel))
        .map_err(|_| Error::not_found(format!("file '{rel}'")))?;
    if !full.starts_with(&root_c) {
        return Err(Error::validation("that path is outside the project folder"));
    }
    let rel_norm = full
        .strip_prefix(&root_c)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    if is_secret_path(&rel_norm) || rel_norm.split('/').any(|p| p == ".git") {
        return Err(Error::PermissionDenied {
            agent: "tudoli".into(),
            action: format!("read {rel_norm}"),
        });
    }
    let meta = std::fs::metadata(&full)?;
    if !meta.is_file() {
        return Err(Error::validation(format!("'{rel}' is not a file")));
    }
    if meta.len() > MAX_READ_BYTES {
        return Err(Error::validation(format!(
            "'{rel}' is too large to read ({} KB, limit 64 KB)",
            meta.len() / 1024
        )));
    }
    let bytes = std::fs::read(&full)?;
    if bytes.contains(&0) {
        return Err(Error::validation(format!(
            "'{rel}' looks like a binary file"
        )));
    }
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_secret_paths() {
        for p in [
            ".env",
            "app/.env.local",
            "id_rsa",
            "certs/server.pem",
            "config/credentials.json",
            ".ssh/config",
            "secrets.yml",
            ".npmrc",
        ] {
            assert!(is_secret_path(p), "{p}");
        }
        for p in [
            ".env.example",
            "src/main.rs",
            "README.md",
            "docs/secretary.md".replace("secretary", "guide").as_str(),
        ] {
            assert!(!is_secret_path(p), "{p}");
        }
    }

    #[test]
    fn walks_plain_folders_and_reads_files_safely() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::write(root.join("README.md"), "# Demo\nA demo project").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("node_modules/x/index.js"), "x").unwrap();
        std::fs::write(root.join(".env"), "KEY=secret").unwrap();
        std::fs::write(root.join("blob.bin"), [0u8, 1, 2]).unwrap();

        let ctx = scan(root).unwrap();
        assert!(!ctx.is_git);
        assert_eq!(ctx.files, ["README.md", "blob.bin", "src/main.rs"]);
        assert_eq!(ctx.docs[0].path, "README.md");
        assert!(ctx.to_prompt(10).contains("A demo project"));

        assert_eq!(read_file(root, "src/main.rs").unwrap(), "fn main() {}");
        assert!(read_file(root, ".env").is_err());
        assert!(read_file(root, "../outside.txt").is_err());
        assert!(read_file(root, "blob.bin")
            .unwrap_err()
            .to_string()
            .contains("binary"));
        assert!(read_file(root, "src").is_err());
        assert!(read_file(root, "missing.txt").is_err());
    }
}
