//! The Wi-Fi picker in Settings: listing networks, asking for a password, and joining.

use super::*;

/// Wi-Fi passwords are 8 to 63 characters; 64 hexadecimal digits are a ready-made key.
fn valid_password(password: &str) -> bool {
    let printable = password.chars().all(|c| (' '..='~').contains(&c));
    match password.len() {
        8..=63 => printable,
        64 => password.chars().all(|c| c.is_ascii_hexdigit()),
        _ => false,
    }
}

impl Core {
    /// A join or restart is under way, so another can't start.
    fn wifi_busy(&self) -> bool {
        let d = &self.state.device;
        !d.wifi_picker.available
            || d.wifi_picker.joining.is_some()
            || d.connecting.is_some()
            || d.restarting
            || d.reconnecting
    }

    pub(super) fn find_wifi(&mut self, fx: &mut Vec<Effect>) {
        if self.wifi_busy() || self.state.device.wifi_picker.searching {
            return;
        }
        let picker = &mut self.state.device.wifi_picker;
        picker.searching = true;
        picker.message = None;
        fx.push(Effect::Wifi(WifiCommand::Search));
    }

    pub(super) fn pick_wifi(&mut self, key: String, fx: &mut Vec<Effect>) {
        if self.wifi_busy() {
            return;
        }
        let picker = &mut self.state.device.wifi_picker;
        let Some(network) = picker.networks.iter().find(|n| n.key() == key) else {
            return;
        };
        let name = network.name.clone();
        if network.in_use {
            return;
        }
        match network.security {
            WifiSecurity::Unsupported => {
                picker.message = Some(format!(
                    "Ziggy can't join {name}: it needs more than a password, or its security is too old."
                ));
            }
            WifiSecurity::Wpa | WifiSecurity::Wpa3 if !network.saved => {
                self.ask_wifi_password(name, String::new());
            }
            _ => self.join_wifi(&key, None, fx),
        }
    }

    fn ask_wifi_password(&mut self, network: String, problem: String) {
        self.state.device.wifi_picker.message = None;
        self.state.text_entry = Some(TextEntry {
            purpose: TextPurpose::WifiPassword {
                network,
                shown: false,
                problem,
            },
            text: String::new(),
        });
    }

    /// True when the text field holds something that can't be a Wi-Fi password; the field then
    /// says so and stays open.
    pub(super) fn wifi_password_refused(&mut self) -> bool {
        let Some(TextEntry {
            purpose: TextPurpose::WifiPassword { problem, .. },
            text,
        }) = &mut self.state.text_entry
        else {
            return false;
        };
        if valid_password(text) {
            return false;
        }
        *problem = "A Wi-Fi password has 8 to 63 letters, numbers and symbols.".into();
        true
    }

    pub(super) fn toggle_wifi_password_shown(&mut self) {
        if let Some(TextEntry {
            purpose: TextPurpose::WifiPassword { shown, .. },
            ..
        }) = &mut self.state.text_entry
        {
            *shown = !*shown;
        }
    }

    /// Joins the network with this key; for one with a password, that's its name.
    pub(super) fn join_wifi(&mut self, key: &str, password: Option<String>, fx: &mut Vec<Effect>) {
        if self.wifi_busy() {
            return;
        }
        let picker = &mut self.state.device.wifi_picker;
        let Some(network) = picker.networks.iter().find(|n| n.key() == key) else {
            return;
        };
        picker.with_saved = password.is_none() && network.security != WifiSecurity::Open;
        fx.push(Effect::Wifi(WifiCommand::Join {
            network: network.name.clone(),
            security: network.security,
            password,
        }));
        picker.joining = Some(key.to_string());
        picker.message = None;
    }

    pub(super) fn on_wifi_picker(&mut self, update: WifiUpdate, fx: &mut Vec<Effect>) {
        let picker = &mut self.state.device.wifi_picker;
        match update {
            WifiUpdate::Found(networks) => {
                picker.searching = false;
                picker.message = networks
                    .is_empty()
                    .then(|| "No Wi-Fi networks found. Try again in a moment.".into());
                picker.networks = networks;
            }
            WifiUpdate::SearchFailed => {
                picker.searching = false;
                picker.message = Some("Couldn't look for networks. Try again in a moment.".into());
            }
            WifiUpdate::Joined(name) => {
                let key = picker.joining.take().unwrap_or_else(|| name.clone());
                for network in &mut picker.networks {
                    network.in_use = network.key() == key;
                    network.saved |= network.in_use;
                }
                picker.message = Some(format!("Joined {name}. Restarting the player…"));
                // Spotify, Sonos and AirPlay all hold on to the old network's address, so the
                // player starts afresh, as Reconnect does.
                self.state.device.restarting = true;
                fx.push(Effect::ApplySettings(self.state.device.saved.clone()));
            }
            WifiUpdate::WrongPassword(name) => {
                picker.joining = None;
                self.restart_if_waiting(fx);
                let problem = format!("{name} didn't accept that password. Try again.");
                // Don't take the keyboard from something else being typed meanwhile.
                if self.state.screen == Screen::Settings
                    && self.state.text_entry.is_none()
                    && !self.state.device.restarting
                {
                    self.ask_wifi_password(name, problem);
                } else {
                    self.state.device.wifi_picker.message = Some(problem);
                }
            }
            WifiUpdate::JoinFailed(name) => {
                picker.joining = None;
                let with_saved = picker.with_saved;
                picker.message = Some(format!("Couldn't join {name}. It may be too far away."));
                self.restart_if_waiting(fx);
                // The router may have a new password, which it doesn't always say.
                if with_saved
                    && !self.state.device.restarting
                    && self.state.screen == Screen::Settings
                    && self.state.text_entry.is_none()
                {
                    self.ask_wifi_password(
                        name,
                        "Couldn't join. It may be too far away. If its password has changed, type the new one.".into(),
                    );
                }
            }
        }
    }

    /// A join that failed doesn't restart the player, so settings waiting for one do it now.
    fn restart_if_waiting(&mut self, fx: &mut Vec<Effect>) {
        if std::mem::take(&mut self.state.device.wifi_picker.restart_after) {
            self.restart_to_apply(fx);
        }
    }
}
