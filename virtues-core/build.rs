use chrono::Utc;

fn main() {
    // Recompile if migrations change
    println!("cargo:rerun-if-changed=migrations");

    // Rerun when the commit changes, so GIT_COMMIT, GIT_DESCRIBE and BUILD_TIME
    // follow it. A path cargo cannot find counts as changed, so a wrong path
    // here reruns this script on every cargo command, and its new BUILD_TIME
    // recompiles the whole crate each time.
    for path in git_files_naming_the_commit() {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=GIT_COMMIT");

    // Get git commit SHA
    let output = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output();

    let commit = match output {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => std::env::var("GIT_COMMIT").unwrap_or_else(|_| "unknown".to_string()),
    };

    println!("cargo:rustc-env=GIT_COMMIT={}", commit);

    // Full release tag for `--version`, e.g. "v0.1.0-staging.43" (or with an
    // offset/`-dirty` for local builds between tags). CI sets VIRTUES_BUILD_VERSION
    // to the exact release tag because its checkout is shallow and has no tags;
    // local builds derive it from `git describe`. Empty when neither is available.
    println!("cargo:rerun-if-env-changed=VIRTUES_BUILD_VERSION");
    let describe = std::env::var("VIRTUES_BUILD_VERSION")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::process::Command::new("git")
                .args(["describe", "--tags", "--always", "--dirty", "--match", "v*"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=GIT_DESCRIBE={}", semver_safe(&describe));

    // Get build timestamp in ISO 8601 format
    let built_at = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    println!("cargo:rustc-env=BUILD_TIME={}", built_at);
}

/// The files git rewrites when the checked-out commit changes: HEAD, and the
/// branch HEAD points to, which a commit moves without touching HEAD. A packed
/// branch lives in packed-refs. Git resolves the paths, which differ in a
/// worktree. Empty outside a git checkout.
fn git_files_naming_the_commit() -> Vec<String> {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let existing = |path: String| std::fs::canonicalize(&path).ok().map(|p| p.display().to_string());

    let mut paths = Vec::new();
    paths.extend(git(&["rev-parse", "--git-path", "HEAD"]).and_then(existing));
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        match git(&["rev-parse", "--git-path", &branch]).and_then(existing) {
            Some(loose) => paths.push(loose),
            None => paths.extend(git(&["rev-parse", "--git-path", "packed-refs"]).and_then(existing)),
        }
    }
    paths
}

// The reshaper lives in src/ so it is reachable from BOTH here and the library.
// `cargo` does not run `#[cfg(test)]` inside a build script — a test module in
// this file compiles, never executes, and reads like coverage that does not
// exist. Declared as a module by lib.rs, the same tests actually run.
include!("src/version_shape.rs");
