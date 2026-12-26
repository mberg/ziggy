//! Updates: asking whether to install a newer version, and installing it.

use super::*;

impl Core {
    pub(super) fn on_update_news(&mut self, news: UpdateNews) {
        let d = &mut self.state.device;
        match news {
            UpdateNews::Available(version) => {
                if d.update.installing || d.update.available.as_ref() == Some(&version) {
                    return;
                }
                // Asked once for each version; Settings offers it after that. A version that
                // didn't work here is only offered in Settings.
                d.update.asking = d.saved.update_skipped.as_ref() != Some(&version)
                    && d.update.didnt_start.as_ref() != Some(&version);
                d.update.available = Some(version);
                d.update.failed = false;
            }
            UpdateNews::DidntStart(version) => d.update.didnt_start = Some(version),
            UpdateNews::Failed => {
                d.update.installing = false;
                d.update.failed = true;
            }
        }
    }

    pub(super) fn install_update(&mut self, fx: &mut Vec<Effect>) {
        let d = &mut self.state.device;
        if d.update.available.is_none()
            || d.update.installing
            || d.powering_off
            || d.restarting
            || d.reconnecting
            || d.wifi_picker.joining.is_some()
        {
            return;
        }
        d.update.asking = false;
        d.update.failed = false;
        d.update.installing = true;
        fx.push(Effect::InstallUpdate);
    }

    pub(super) fn update_later(&mut self, fx: &mut Vec<Effect>) {
        let d = &mut self.state.device;
        if !d.update.asking {
            return;
        }
        d.update.asking = false;
        d.saved.update_skipped = d.update.available.clone();
        fx.push(Effect::SaveSettings(d.saved.clone()));
    }
}
