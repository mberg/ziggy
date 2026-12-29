//! Moving the sound to another speaker while the player runs. Only the part that plays is
//! started afresh; the screen and everything on it stay as they are.

use super::*;
use crate::music::index::is_local;

/// Where a move to another speaker is, for Spotify's side of the music.
#[derive(Debug, Default)]
pub(super) struct Switch {
    /// The new player hasn't connected yet, so what's still heard is the old one's.
    waiting: bool,
    /// The new player doesn't have the song on screen: play has to load it.
    reload: bool,
}

impl Switch {
    /// Something else was started, so there's nothing to bring back.
    pub(super) fn started(&mut self, uri: &str) {
        self.reload = false;
        // The card's player isn't replaced, so its reports count.
        if is_local(uri) {
            self.waiting = false;
        }
    }

    /// False for a report from the player being replaced.
    pub(super) fn heard(&mut self, update: &PlayerUpdate, shown: &Playback) -> bool {
        match update {
            PlayerUpdate::Connected => {
                self.waiting = false;
                // Loaded again as soon as it connects.
                if shown.status == PlayStatus::Loading {
                    self.reload = false;
                }
            }
            PlayerUpdate::Disconnected => {}
            _ if self.waiting => return false,
            PlayerUpdate::Playing { .. } => self.reload = false,
            // The new player has a song of its own, such as what a Sonos room was playing.
            PlayerUpdate::TrackChanged(track)
                if shown.track.as_ref().is_some_and(|t| t.uri != track.uri) =>
            {
                self.reload = false;
            }
            _ => {}
        }
        true
    }
}

impl Core {
    /// Saves the new output and moves the sound there. Music carries on at the song that was
    /// playing.
    pub(super) fn switch_output(&mut self, output: Output, fx: &mut Vec<Effect>) {
        let from_sonos = self.playing_on_sonos();
        let to_sonos = matches!(output, Output::Sonos(_));
        self.state.device.saved.output = Some(output.clone());
        if self.state.device.restarting {
            // The restart already on its way picks it up.
            fx.push(Effect::SaveSettings(self.state.device.saved.clone()));
            return;
        }
        self.state.device.speaker = match output {
            Output::Bluetooth(speaker) => Some(speaker),
            Output::Jack | Output::Sonos(_) => None,
        };
        self.state.device.failed = None;
        self.state.speaker_connected = true;
        self.state.pairing_needed = false;
        self.airplay_follows_output(to_sonos, fx);

        let playing = self.state.playback.status == PlayStatus::Playing;
        if self.card_has_the_speaker() {
            // The card's player moves by itself, but can't reach a Sonos room.
            if to_sonos && playing {
                self.state.playback.status = PlayStatus::Paused;
                fx.push(Effect::Player(PlayerCommand::Pause));
            }
        } else {
            if from_sonos && playing {
                // The room would play on by itself.
                fx.push(Effect::Player(PlayerCommand::Pause));
            }
            let context = self.context_to_reload();
            let pb = &mut self.state.playback;
            self.switch = Switch {
                waiting: true,
                reload: context.is_some(),
            };
            if matches!(pb.status, PlayStatus::Playing | PlayStatus::Loading) {
                pb.status = if context.is_some() {
                    pb.position_ms = 0;
                    PlayStatus::Loading
                } else {
                    PlayStatus::Paused
                };
            }
            pb.context_uri = context;
        }

        // Not the volume of a moment when the music is turned down to listen or to fade out.
        let volume = if from_sonos {
            // The room's volume says nothing about this player's.
            self.cfg.initial_volume.min(100)
        } else {
            (self.state.voice.ducked_from)
                .or(self.sleep_volume)
                .unwrap_or(self.state.playback.volume)
        };
        self.sleep_volume = None;
        if !to_sonos {
            self.state.playback.volume = volume;
        }
        fx.push(Effect::SwitchOutput {
            settings: self.state.device.saved.clone(),
            volume,
        });
    }

    /// Play was tapped on a song the new player doesn't have yet. True when it's being loaded.
    pub(super) fn reload_after_switch(&mut self, fx: &mut Vec<Effect>) -> bool {
        if !self.switch.reload {
            return false;
        }
        // Until the new player connects this is dropped, and sent again when it does.
        self.switch.reload = false;
        self.state.playback.status = PlayStatus::Loading;
        self.state.playback.position_ms = 0;
        self.resume_pending_load(fx);
        true
    }

    /// AirPlay plays through this player's own speaker, so not while a Sonos room plays.
    fn airplay_follows_output(&mut self, to_sonos: bool, fx: &mut Vec<Effect>) {
        let available = self.cfg.airplay && !to_sonos;
        let air = &mut self.state.airplay;
        if air.available == available {
            return;
        }
        air.available = available;
        air.enabled = available && self.state.device.saved.airplay == Some(true);
        if !available {
            air.session = None;
        }
        fx.push(Effect::AirPlay(AirPlayCommand::Enable(air.enabled)));
    }

    /// What's on screen comes from the card rather than Spotify.
    fn card_has_the_speaker(&self) -> bool {
        let pb = &self.state.playback;
        !self.cfg.spotify
            || pb.context_uri.as_deref().is_some_and(is_local)
            || pb.track.as_ref().is_some_and(|t| is_local(&t.uri))
    }

    /// The list to load on the new player so the song on screen plays. Someone may have picked
    /// other music in a Spotify app since the last list was started here; then it's the song's
    /// album.
    fn context_to_reload(&self) -> Option<String> {
        let pb = &self.state.playback;
        let Some(track) = &pb.track else {
            return pb.context_uri.clone();
        };
        let has_song = |uri: &String| {
            track.album_uri.as_ref() == Some(uri)
                || self
                    .state
                    .tracks
                    .get(uri)
                    .and_then(|slot| slot.data.as_ref())
                    // A list that isn't loaded can't be checked.
                    .is_none_or(|tracks| tracks.iter().any(|t| t.uri == track.uri))
        };
        pb.context_uri
            .clone()
            .filter(has_song)
            .or_else(|| track.album_uri.clone())
            .or_else(|| Some(track.uri.clone()))
    }
}
