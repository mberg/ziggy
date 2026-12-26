//! Looks for a newer Ziggy on GitHub and installs it when asked. Installing is done by a system
//! service (`deploy/ziggy-update`), which the player may start through sudo; `--fake` mode has a
//! pretend newer version.

use std::time::Duration;

use serde::Deserialize;
use tokio::sync::mpsc::UnboundedSender;

use crate::app::{Input, UpdateNews};

const LATEST: &str = "https://api.github.com/repos/mberg/ziggy/releases/latest";
/// The updater, installed by `ziggy setup` and `ziggy update`.
const UPDATER: &str = "/usr/local/lib/ziggy/update";
/// Written by the updater: the version it took off again because it didn't keep running.
const DIDNT_START: &str = "/usr/local/lib/ziggy/update-failed";
/// The files the updater downloads.
const FILES: [&str; 3] = [
    "SHA256SUMS",
    "ziggy-linux-arm64.tar.gz",
    "ziggy-player-linux-arm64.tar.gz",
];

/// The first look comes once the player has settled after starting.
const FIRST_LOOK: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// After a look that failed, as when the Wi-Fi is down.
const LOOK_AGAIN: Duration = Duration::from_secs(15 * 60);

const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const FAKE_VERSION: &str = "99.0.0";

/// Looks for a newer version now and then. Does nothing where an update can't be installed.
/// Must be called inside the tokio runtime.
pub fn spawn_check(fake: bool, inputs: UnboundedSender<Input>) {
    if !fake && !(cfg!(target_os = "linux") && std::path::Path::new(UPDATER).is_file()) {
        return;
    }
    if !fake && let Ok(version) = std::fs::read_to_string(DIDNT_START) {
        let _ = inputs.send(Input::Update(UpdateNews::DidntStart(
            version.trim().to_string(),
        )));
    }
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        loop {
            let found = if fake {
                Ok(Some(FAKE_VERSION.to_string()))
            } else {
                look().await
            };
            let wait = match found {
                Ok(found) => {
                    if let Some(version) = found
                        && inputs
                            .send(Input::Update(UpdateNews::Available(version)))
                            .is_err()
                    {
                        return;
                    }
                    LOOK_EVERY
                }
                Err(e) => {
                    tracing::info!("couldn't look for a newer Ziggy: {e}");
                    LOOK_AGAIN
                }
            };
            tokio::time::sleep(wait).await;
        }
    });
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

/// The newest release's version, if it's newer than this one.
async fn look() -> reqwest::Result<Option<String>> {
    let release: Release = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        // GitHub refuses requests that don't name a program.
        .user_agent("ziggy-player")
        .build()?
        .get(LATEST)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(newer(&release, INSTALLED))
}

/// The release's version when it's newer than `installed` and has everything an update needs.
fn newer(release: &Release, installed: &str) -> Option<String> {
    let version = release.tag_name.strip_prefix('v')?;
    let complete = FILES
        .iter()
        .all(|file| release.assets.iter().any(|a| a.name == *file));
    (complete && parse(version)? > parse(installed)?).then(|| version.to_string())
}

/// `0.3.2` as numbers, so 0.3.10 is newer than 0.3.9.
fn parse(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// Installs the newest release. When that works, the updater restarts the player and this never
/// reports back.
pub async fn install(fake: bool, inputs: UnboundedSender<Input>) {
    if fake {
        tracing::info!("pretending to update");
        tokio::time::sleep(Duration::from_secs(4)).await;
        crate::platform::restart();
    }
    tracing::info!("updating");
    match tokio::process::Command::new("sudo")
        .args(["-n", "/usr/bin/systemctl", "start", "ziggy-update.service"])
        .status()
        .await
    {
        Ok(status) if status.success() => {
            tracing::warn!("the updater finished without restarting the player");
        }
        Ok(status) => tracing::error!(
            "updating failed ({status}); see `journalctl -u ziggy-update` on the player"
        ),
        Err(e) => tracing::error!("updating failed: {e}"),
    }
    let _ = inputs.send(Input::Update(UpdateNews::Failed));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, files: &[&str]) -> Release {
        serde_json::from_value(serde_json::json!({
            "tag_name": tag,
            "assets": files.iter().map(|f| serde_json::json!({ "name": f })).collect::<Vec<_>>(),
        }))
        .unwrap()
    }

    #[test]
    fn only_a_higher_version_is_newer() {
        for (tag, installed, expected) in [
            ("v0.3.2", "0.3.1", Some("0.3.2")),
            ("v0.3.10", "0.3.9", Some("0.3.10")),
            ("v1.0.0", "0.9.9", Some("1.0.0")),
            ("v0.3.1", "0.3.1", None),
            ("v0.3.0", "0.3.1", None),
            ("v0.4.0-beta", "0.3.1", None),
            ("0.4.0", "0.3.1", None),
            ("nightly", "0.3.1", None),
        ] {
            assert_eq!(
                newer(&release(tag, &FILES), installed).as_deref(),
                expected,
                "{tag} over {installed}"
            );
        }
    }

    #[test]
    fn a_release_without_the_pi_files_isnt_offered() {
        assert_eq!(newer(&release("v9.0.0", &FILES[..2]), "0.3.1"), None);
        assert_eq!(newer(&release("v9.0.0", &[]), "0.3.1"), None);
    }

    #[test]
    fn the_updater_downloads_the_files_checked_for() {
        let updater = include_str!("../../../deploy/ziggy-update");
        for file in FILES {
            assert!(updater.contains(file), "{file}");
        }
        assert!(updater.contains(DIDNT_START));
    }
}
