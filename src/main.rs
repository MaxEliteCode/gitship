use anyhow::{Context, Result, bail};
use clap::Parser;
use std::process::Command;

#[derive(Parser)]
#[command(name = "gitship", about = "Commit, push, and open a PR in one command")]
struct Args {
    /// Commit message (required unless --reuse-msg is used)
    message: Option<String>,

    /// Reuse the previous commit's message
    #[arg(long)]
    reuse_msg: bool,

    /// Skip creating a pull request
    #[arg(long)]
    no_pr: bool,

    /// Print what would be done without doing it
    #[arg(long)]
    dry_run: bool,

    /// Create a GitHub repo with this name and push to it
    #[arg(long)]
    name: Option<String>,

    /// Create the GitHub repo as public (default: private)
    #[arg(long)]
    public: bool,

    /// Create and push a git tag
    #[arg(long)]
    tag: Option<String>,

    /// Create a GitHub release for --tag
    #[arg(long)]
    release: bool,
}

fn cmd_output(cmd: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .with_context(|| format!("failed to run {cmd}"))?;
    if !out.status.success() {
        bail!(
            "{} {} failed:\n{}",
            cmd,
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn git(args: &[&str]) -> Result<String> {
    cmd_output("git", args)
}

fn git_mut(args: &[&str], dry_run: bool) -> Result<()> {
    if dry_run {
        println!("$ git {}", args.join(" "));
        return Ok(());
    }
    cmd_output("git", args)?;
    Ok(())
}

fn validate_tag(tag: &str) -> Result<()> {
    let valid = Command::new("git")
        .args(["check-ref-format", &format!("refs/tags/{tag}")])
        .output()
        .is_ok_and(|o| o.status.success());
    if valid {
        Ok(())
    } else {
        bail!("invalid tag '{tag}'")
    }
}

fn tag_exists(tag: &str) -> bool {
    cmd_status(
        "git",
        &["rev-parse", "--verify", &format!("refs/tags/{tag}")],
    )
}

fn remote_tag_exists(remote: &str, tag: &str) -> bool {
    let Ok(out) = Command::new("git")
        .args(["ls-remote", "--tags", remote])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let needle = format!("refs/tags/{tag}");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some(needle.as_str()))
}

fn create_release(tag: &str, dry_run: bool) -> Result<()> {
    if dry_run {
        println!("$ gh release create {tag} --title \"{tag}\" --notes \"\" --verify-tag");
        return Ok(());
    }
    let out = cmd_output(
        "gh",
        &[
            "release",
            "create",
            tag,
            "--title",
            tag,
            "--notes",
            "",
            "--verify-tag",
        ],
    )?;
    if !out.is_empty() {
        println!("{out}");
    }
    Ok(())
}

fn handle_tag_release(args: &Args, dry_run: bool) -> Result<()> {
    let Some(tag) = args.tag.as_deref() else {
        return Ok(());
    };
    validate_tag(tag)?;
    if tag_exists(tag) {
        bail!("tag '{tag}' already exists");
    }
    if !dry_run && remote_tag_exists("origin", tag) {
        bail!("tag '{tag}' already exists on origin");
    }
    git_mut(&["tag", tag], dry_run)?;
    if !dry_run {
        println!("tagged {tag}");
    }
    git_mut(&["push", "origin", tag], dry_run)?;
    if !dry_run {
        println!("pushed tag {tag}");
    }
    if args.release {
        create_release(tag, dry_run)?;
    }
    Ok(())
}

fn open_pr(args: &Args, branch: &str, message: &str, dry_run: bool) -> Result<()> {
    if args.no_pr {
        return Ok(());
    }
    let base = default_branch();
    if branch == base {
        if dry_run {
            println!("# on default branch '{base}' — PR would be skipped");
        } else {
            println!("on default branch '{base}' — skipping PR (commit pushed directly)");
        }
        return Ok(());
    }
    if dry_run {
        println!("$ gh pr create --base {base} --head {branch} --title \"{message}\" --body \"\"");
        return Ok(());
    }
    let out = cmd_output(
        "gh",
        &[
            "pr", "create", "--base", &base, "--head", branch, "--title", message, "--body", "",
        ],
    )?;
    if !out.is_empty() {
        println!("{out}");
    }
    Ok(())
}

fn cmd_status(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn current_branch() -> Result<String> {
    // works even on unborn branches (no commits yet)
    git(&["branch", "--show-current"])
}

fn has_changes() -> Result<bool> {
    Ok(!git(&["status", "--porcelain"])?.is_empty())
}

fn remote_exists(remote: &str) -> bool {
    cmd_status("git", &["remote", "get-url", remote])
}

fn default_branch() -> String {
    // Try origin/HEAD first, fall back to main then master
    let out = Command::new("git")
        .args(["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .output();
    if let Ok(o) = out
        && o.status.success()
    {
        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if let Some(b) = s.strip_prefix("origin/") {
            return b.to_string();
        }
    }
    for b in ["main", "master"] {
        if cmd_status("git", &["rev-parse", "--verify", &format!("origin/{b}")]) {
            return b.to_string();
        }
    }
    "main".to_string()
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.release && args.tag.is_none() {
        bail!("--release requires --tag");
    }
    let wants_tag = args.tag.is_some();

    let fresh_init = !cmd_status("git", &["rev-parse"]);
    if fresh_init {
        if args.name.is_none() {
            bail!("not inside a git repository (use --name to create one)");
        }
        git_mut(&["init", "-b", "main"], args.dry_run)?;
    }

    // In dry-run on a fresh dir nothing was actually initialized, so fake the state
    let pretend_repo = fresh_init && args.dry_run;
    let has_head = !pretend_repo && cmd_status("git", &["rev-parse", "--verify", "HEAD"]);

    let dirty = if pretend_repo { true } else { has_changes()? };
    let will_create_repo = args.name.is_some() && !remote_exists("origin");
    if !dirty && !will_create_repo && !wants_tag {
        println!("nothing to commit");
        return Ok(());
    }

    // Resolve commit message
    let message = match (args.message.as_ref(), args.reuse_msg) {
        (Some(m), _) => m.clone(),
        (None, true) if has_head => git(&["log", "-1", "--pretty=%s"])?,
        (None, true) => "initial commit".to_string(),
        (None, false) if !has_head => "initial commit".to_string(),
        (None, false) if !dirty => String::new(),
        (None, false) => bail!("provide a commit message or use --reuse-msg"),
    };

    git_mut(&["add", "-A"], args.dry_run)?;

    if dirty {
        let branch = if pretend_repo {
            "main".to_string()
        } else {
            current_branch()?
        };
        println!("branch: {branch}");

        git_mut(&["commit", "-m", &message], args.dry_run)?;
        if !args.dry_run {
            println!("committed: {message}");
        }
    }

    // Create GitHub repo if requested and no origin exists
    if let Some(name) = &args.name {
        if will_create_repo {
            let vis = if args.public { "--public" } else { "--private" };
            if args.dry_run {
                println!("$ gh repo create {name} {vis} --source=. --remote=origin --push");
                handle_tag_release(&args, args.dry_run)?;
                return Ok(());
            }
            let out = cmd_output(
                "gh",
                &[
                    "repo",
                    "create",
                    name,
                    vis,
                    "--source=.",
                    "--remote=origin",
                    "--push",
                ],
            )?;
            if !out.is_empty() {
                println!("{out}");
            }
            println!("created GitHub repo '{name}' and pushed");
            handle_tag_release(&args, args.dry_run)?;
            return Ok(());
        }
        println!("origin remote already exists — using it");
    }

    if !dirty && !wants_tag {
        println!("nothing to commit");
        return Ok(());
    }

    let branch = if pretend_repo {
        "main".to_string()
    } else {
        current_branch()?
    };

    // Push
    if !remote_exists("origin") {
        bail!("no 'origin' remote configured (use --name to create one)");
    }
    git_mut(&["push", "-u", "origin", &branch], args.dry_run)?;
    if !args.dry_run {
        println!("pushed {branch} to origin");
    }

    if dirty {
        open_pr(&args, &branch, &message, args.dry_run)?;
    }
    handle_tag_release(&args, args.dry_run)?;

    Ok(())
}
