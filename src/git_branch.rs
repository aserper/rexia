//! The git branch checked out where a directory is: what the herdr-style session list
//! shows under each session. Read from the repository's files, without running git.
use std::path::{Path, PathBuf};

/// The branch checked out in the repository `dir` is in, or `None` outside one or when
/// no branch is checked out, as in a jj checkout or a detached HEAD.
pub fn branch_at(dir: &Path) -> Option<String> {
    let git = git_dir(dir)?;
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    head.trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_owned)
        .filter(|branch| !branch.is_empty())
}

/// The `.git` directory for `dir`: the nearest `.git` above it, following a worktree's or
/// submodule's `.git` file to the directory it names.
fn git_dir(dir: &Path) -> Option<PathBuf> {
    for ancestor in dir.ancestors() {
        let candidate = ancestor.join(".git");
        if candidate.is_dir() {
            return Some(candidate);
        }
        if candidate.is_file() {
            let text = std::fs::read_to_string(&candidate).ok()?;
            let target = text.trim().strip_prefix("gitdir:")?.trim();
            let target = Path::new(target);
            return Some(if target.is_absolute() {
                target.to_path_buf()
            } else {
                ancestor.join(target)
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches_are_read_from_head_and_worktree_files() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let nested = repo.join("src/deep");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/fix/reflection\n").unwrap();
        assert_eq!(branch_at(&nested).as_deref(), Some("fix/reflection"));

        // A worktree's .git is a file naming its git directory.
        let worktree = dir.path().join("worktree");
        let worktree_git = repo.join(".git/worktrees/w");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::create_dir_all(&worktree_git).unwrap();
        std::fs::write(worktree_git.join("HEAD"), "ref: refs/heads/feature\n").unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", worktree_git.display()),
        )
        .unwrap();
        assert_eq!(branch_at(&worktree).as_deref(), Some("feature"));

        // A detached HEAD, as jj leaves it, has no branch.
        std::fs::write(repo.join(".git/HEAD"), "1234567890abcdef\n").unwrap();
        assert_eq!(branch_at(&nested), None);
        assert_eq!(branch_at(dir.path()), None);
    }
}
