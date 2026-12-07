//! Which build a package is, as the safety net tells builds apart. The launcher's heartbeat
//! and the helper both derive it from the package's `build.json` (written by
//! `tools/package.mjs`), so they always agree.

use serde_json::Value;

/// The build's identity: its version, plus `+b<number>` for a dev build (every dev build carries
/// the version being worked on). A release, or a package without `build.json`, is its plain
/// version.
pub fn identity(version: &str, build: Option<&Value>) -> String {
    match build {
        Some(b) if b["channel"] == "dev" => match b["build"].as_u64() {
            Some(n) if n > 0 && n < 1_000_000_000 => format!("{version}+b{n}"),
            _ => version.to_owned(),
        },
        _ => version.to_owned(),
    }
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
}
