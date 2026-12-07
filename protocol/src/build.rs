//! Which build a package is, as the safety net tells builds apart. The launcher's heartbeat
//! and the helper both derive it from the package's `build.json` (written by
//! `tools/package.mjs`), so they always agree.

use serde_json::Value;

/// The build's identity: its version, plus `+b<number>` for a dev build and `+g<commit>` for any
/// other build that is not a release (a pull request's CI build, say): these all carry the
/// version being worked on, and a build that looks the same as the last one keeps its helper.
/// A release, or a package without `build.json`, is its plain version.
pub fn identity(version: &str, build: Option<&Value>) -> String {
    let Some(b) = build else {
        return version.to_owned();
    };
    if b["channel"] == "release" {
        return version.to_owned();
    }
    if b["channel"] == "dev" {
        return match b["build"].as_u64() {
            Some(n) if n > 0 && n < 1_000_000_000 => format!("{version}+b{n}"),
            _ => version.to_owned(),
        };
    }
    match b["commit"].as_str() {
        Some(commit) if commit_like(commit) => format!("{version}+g{commit}"),
        _ => version.to_owned(),
    }
}

/// A short commit hash, as `build.json` carries it.
fn commit_like(text: &str) -> bool {
    (7..=12).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dev_builds_are_told_apart() {
        let dev = json!({"channel": "dev", "build": 18, "tag": "dev-b18-abc1234"});
        assert_eq!(identity("0.1.0", Some(&dev)), "0.1.0+b18");
        let release = json!({"channel": "release", "tag": "v0.1.0"});
        assert_eq!(identity("0.1.0", Some(&release)), "0.1.0");
        let odd = json!({"channel": "dev", "build": "18; rm"});
        assert_eq!(identity("0.1.0", Some(&odd)), "0.1.0");
        assert_eq!(identity("0.1.0", None), "0.1.0");
    }

    #[test]
    fn other_builds_are_told_apart_by_their_commit() {
        let pr =
            json!({"version": "0.1.0", "tag": "v0.1.0", "channel": "local", "commit": "e99c3c9"});
        assert_eq!(identity("0.1.0", Some(&pr)), "0.1.0+ge99c3c9");
        let next = json!({"channel": "local", "commit": "4f36281"});
        assert_eq!(identity("0.1.0", Some(&next)), "0.1.0+g4f36281");
        // A release names its commit too, and stays its plain version.
        let release = json!({"channel": "release", "commit": "4f36281"});
        assert_eq!(identity("0.1.0", Some(&release)), "0.1.0");
        // A build made outside CI has no commit.
        let own = json!({"channel": "local", "tag": "v0.1.0"});
        assert_eq!(identity("0.1.0", Some(&own)), "0.1.0");
        for odd in ["E99C3C9", "e99c3", "e99c3c9; rm", "e99c3c9e99c3c9e99"] {
            let build = json!({"channel": "local", "commit": odd});
            assert_eq!(identity("0.1.0", Some(&build)), "0.1.0", "{odd}");
        }
    }
}
