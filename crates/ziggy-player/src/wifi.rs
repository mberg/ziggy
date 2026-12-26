//! The Wi-Fi picker in Settings: lists networks and joins one. On the Pi both go through a
//! root helper (`deploy/ziggy-wifi`) that the service user may run with sudo; `--fake` mode
//! has pretend networks.

use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc::UnboundedSender;

use crate::app::{Input, WifiCommand, WifiNetwork, WifiSecurity, WifiUpdate};
use crate::platform::split_terse;

/// The helper, installed by `ziggy setup` and `ziggy update`.
const HELPER: &str = "/usr/local/lib/ziggy/wifi";

/// The helper's exit status when the network refused the password.
const WRONG_PASSWORD: i32 = 2;

/// Networks can be listed and joined on this device.
pub fn available() -> bool {
    cfg!(target_os = "linux") && std::path::Path::new(HELPER).is_file()
}

/// Runs one command in the background and reports back. Must be called inside the tokio
/// runtime.
pub fn run(command: WifiCommand, fake: bool, inputs: UnboundedSender<Input>) {
    tokio::spawn(async move {
        let update = match command {
            WifiCommand::Search if fake => {
                tokio::time::sleep(Duration::from_millis(800)).await;
                WifiUpdate::Found(fake_networks())
            }
            WifiCommand::Search => search().await,
            WifiCommand::Join {
                network,
                security,
                password,
            } => {
                let joined = if fake {
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                    fake_join(&network, password.as_deref())
                } else {
                    join(&network, security, password.as_deref()).await
                };
                match joined {
                    Ok(()) => WifiUpdate::Joined(network),
                    Err(JoinError::WrongPassword) => WifiUpdate::WrongPassword(network),
                    Err(JoinError::Failed) => WifiUpdate::JoinFailed(network),
                }
            }
        };
        let _ = inputs.send(Input::WifiPicker(update));
    });
}

#[derive(Debug, PartialEq)]
enum JoinError {
    WrongPassword,
    Failed,
}

async fn search() -> WifiUpdate {
    match tokio::process::Command::new("sudo")
        .args(["-n", HELPER, "list"])
        .output()
        .await
    {
        Ok(out) if out.status.success() => {
            WifiUpdate::Found(parse_networks(&String::from_utf8_lossy(&out.stdout)))
        }
        Ok(out) => {
            tracing::warn!(
                "listing Wi-Fi networks failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
            WifiUpdate::SearchFailed
        }
        Err(e) => {
            tracing::warn!("listing Wi-Fi networks failed: {e}");
            WifiUpdate::SearchFailed
        }
    }
}

async fn join(
    network: &str,
    security: WifiSecurity,
    password: Option<&str>,
) -> Result<(), JoinError> {
    let security = match security {
        WifiSecurity::Open => "open",
        WifiSecurity::Wpa => "wpa",
        WifiSecurity::Wpa3 => "sae",
        WifiSecurity::Unsupported => return Err(JoinError::Failed),
    };
    let request = format!("{network}\n{security}\n{}\n", password.unwrap_or_default());
    let output = async {
        let mut child = tokio::process::Command::new("sudo")
            .args(["-n", HELPER, "join"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        // Dropped at the end of the statement, which closes the helper's input.
        child
            .stdin
            .take()
            .expect("stdin is piped")
            .write_all(request.as_bytes())
            .await?;
        child.wait_with_output().await
    }
    .await;
    match output {
        Ok(out) if out.status.success() => {
            tracing::info!("joined Wi-Fi network {network:?}");
            Ok(())
        }
        Ok(out) => {
            tracing::warn!(
                "joining Wi-Fi network {network:?} failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
            if out.status.code() == Some(WRONG_PASSWORD) {
                Err(JoinError::WrongPassword)
            } else {
                Err(JoinError::Failed)
            }
        }
        Err(e) => {
            tracing::warn!("joining Wi-Fi network {network:?} failed: {e}");
            Err(JoinError::Failed)
        }
    }
}

/// Networks from the helper's `list`: an `IN-USE:SIGNAL:SECURITY:SSID` line per access point,
/// `--- saved`, then an `open:SSID` or `password:SSID` line per saved login. A network with
/// several access points is listed once, at its strongest; an open one with the name of one with
/// a password is a different network. The one in use comes first, then saved ones, then by signal.
fn parse_networks(text: &str) -> Vec<WifiNetwork> {
    let (points, saved) = text.split_once("--- saved\n").unwrap_or((text, ""));
    let saved: Vec<&str> = saved.lines().collect();
    let mut networks: Vec<WifiNetwork> = Vec::new();
    for line in points.lines() {
        let fields = split_terse(line);
        let [in_use, signal, security, name] = fields.as_slice() else {
            continue;
        };
        // Hidden networks have no name.
        if name.is_empty() {
            continue;
        }
        let security = parse_security(security);
        let login = match security {
            WifiSecurity::Open => format!("open:{name}"),
            _ => format!("password:{name}"),
        };
        let found = WifiNetwork {
            name: name.clone(),
            signal: signal.parse().unwrap_or(0),
            security,
            in_use: in_use == "*",
            saved: saved.contains(&login.as_str()),
        };
        match networks.iter_mut().find(|n| n.key() == found.key()) {
            Some(known) => {
                known.in_use |= found.in_use;
                if found.signal > known.signal {
                    known.signal = found.signal;
                    known.security = found.security;
                }
            }
            None => networks.push(found),
        }
    }
    networks.sort_by_key(|n| (!n.in_use, !n.saved, std::cmp::Reverse(n.signal)));
    networks
}

/// nmcli's SECURITY column: empty or `--` for none, else words like `WPA1 WPA2` or `WPA3`.
fn parse_security(text: &str) -> WifiSecurity {
    let words: Vec<&str> = text.split_whitespace().collect();
    let has = |word| words.contains(&word);
    if words.is_empty() || words == ["--"] {
        WifiSecurity::Open
    } else if has("802.1X") {
        // Work and school networks that want a username or certificate.
        WifiSecurity::Unsupported
    } else if has("WPA1") || has("WPA2") {
        WifiSecurity::Wpa
    } else if has("WPA3") {
        WifiSecurity::Wpa3
    } else {
        WifiSecurity::Unsupported
    }
}

/// The pretend network whose password is always refused.
const FAKE_FUSSY: &str = "Next Door";
/// The pretend network that never answers.
const FAKE_FAR: &str = "Garden Shed";

fn fake_networks() -> Vec<WifiNetwork> {
    parse_networks(&format!(
        "*:82:WPA2:Home\n :64:WPA2:Home\n :71:WPA2 WPA3:Upstairs\n :58:WPA2:{FAKE_FUSSY}\n \
         :44::Cafe Guest\n :31:WPA2 802.1X:Office\n :18:WPA2:{FAKE_FAR}\n\
         --- saved\npassword:Home\npassword:Upstairs\n"
    ))
}

fn fake_join(network: &str, password: Option<&str>) -> Result<(), JoinError> {
    match network {
        FAKE_FUSSY => Err(JoinError::WrongPassword),
        FAKE_FAR => Err(JoinError::Failed),
        _ => {
            tracing::info!(
                "pretending to join {network:?}{}",
                if password.is_some() {
                    " with a new password"
                } else {
                    ""
                }
            );
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn networks_are_listed_once_with_the_one_in_use_and_saved_ones_first() {
        let networks = parse_networks(
            " :90:WPA2:Neighbour\n*:55:WPA2:Home\n :80:WPA2:Home\n :40:WPA3:Cabin\n \
             :70::Cafe\\: Guest\n :60:WPA2:\n--- saved\npassword:Cabin\npassword:Home\n",
        );
        let rows: Vec<_> = networks
            .iter()
            .map(|n| (n.name.as_str(), n.signal, n.in_use, n.saved))
            .collect();
        assert_eq!(
            rows,
            [
                ("Home", 80, true, true),
                ("Cabin", 40, false, true),
                ("Neighbour", 90, false, false),
                ("Cafe: Guest", 70, false, false),
            ]
        );
    }

    #[test]
    fn an_open_network_with_a_saved_ones_name_is_listed_apart_and_not_as_saved() {
        let networks = parse_networks(
            " :40:WPA2:John’s: café\n :95::John’s: café\n--- saved\npassword:John’s: café\n"
                .replace("s: ", "s\\: ")
                .replace("password:John’s\\:", "password:John’s:")
                .as_str(),
        );
        let rows: Vec<_> = networks
            .iter()
            .map(|n| (n.name.as_str(), n.security, n.saved))
            .collect();
        assert_eq!(
            rows,
            [
                ("John’s: café", WifiSecurity::Wpa, true),
                ("John’s: café", WifiSecurity::Open, false),
            ]
        );
        assert_ne!(networks[0].key(), networks[1].key());
    }

    #[test]
    fn security_is_read_from_nmcli() {
        for (text, security) in [
            ("", WifiSecurity::Open),
            ("--", WifiSecurity::Open),
            ("WPA2", WifiSecurity::Wpa),
            ("WPA1 WPA2", WifiSecurity::Wpa),
            ("WPA2 WPA3", WifiSecurity::Wpa),
            ("WPA3", WifiSecurity::Wpa3),
            ("WPA2 802.1X", WifiSecurity::Unsupported),
            ("WEP", WifiSecurity::Unsupported),
        ] {
            assert_eq!(parse_security(text), security, "{text:?}");
        }
    }

    #[test]
    fn every_kind_of_pretend_network_is_there() {
        let networks = fake_networks();
        assert_eq!(networks.len(), 6);
        assert!(networks[0].in_use);
        assert!(networks.iter().any(|n| n.name == FAKE_FUSSY));
    }
}
