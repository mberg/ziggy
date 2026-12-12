//! A player that drives a Sonos room over the home network.
//!
//! Commands become UPnP actions on the room's group coordinator, and nothing polls Spotify.
//! What's playing comes back as UPnP events, but those can arrive many seconds late, so the
//! speaker is also asked every second for its state, song and position (local calls).
//! Whichever says something first is passed on, once.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{Stream, StreamExt};
use rupnp::ssdp::URN;
use sonor::{RepeatMode, Speaker};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::protocol::{self, Kind};
use crate::app::{Input, PlayerCommand, PlayerUpdate};
use crate::library::cache::{DiskCache, tracks_key};
use crate::model::{Collection, LIKED_URI, Repeat, Track};
use crate::settings::SonosRoom;

const AV_TRANSPORT: URN = URN::service("schemas-upnp-org", "AVTransport", 1);
const RENDERING_CONTROL: URN = URN::service("schemas-upnp-org", "RenderingControl", 1);
/// Event subscriptions last this long and are renewed well before they lapse.
const SUBSCRIPTION_SECS: u32 = 300;
const RENEW_EVERY: Duration = Duration::from_secs(240);
/// How often the speaker is asked for its state, song and position. Sonos sends events
/// seconds late, so the screen follows these answers rather than waiting for events.
const POSITION_EVERY: Duration = Duration::from_secs(1);
/// Liked Songs has no Sonos container, so its songs are queued one by one, up to this many.
const MAX_QUEUED_SONGS: usize = 200;
const DISCOVERY: Duration = Duration::from_secs(5);

pub fn spawn(
    room: SonosRoom,
    cache: Arc<DiskCache>,
    inputs: UnboundedSender<Input>,
) -> UnboundedSender<PlayerCommand> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(run(room, cache, rx, inputs));
    tx
}

/// All Sonos rooms on the network, for the room picker.
pub async fn discover_rooms() -> Vec<SonosRoom> {
    let mut rooms = Vec::new();
    let Ok(speakers) = sonor::discover(DISCOVERY).await else {
        return rooms;
    };
    let mut speakers = std::pin::pin!(speakers);
    while let Some(Ok(speaker)) = speakers.next().await {
        if let (Ok(name), Ok(uuid)) = (speaker.name().await, speaker.uuid().await)
            && rooms.iter().all(|r: &SonosRoom| r.uuid != uuid)
        {
            rooms.push(SonosRoom { uuid, name });
        }
    }
    rooms.sort_by_key(|r| r.name.to_lowercase());
    rooms
}

/// The speaker that leads the room's group: commands must go to it.
async fn find_coordinator(room: &SonosRoom) -> Option<Speaker> {
    let speakers = sonor::discover(DISCOVERY).await.ok()?;
    let mut speakers = std::pin::pin!(speakers);
    let mut found = Vec::new();
    while let Some(Ok(speaker)) = speakers.next().await {
        found.push(speaker);
    }
    let mut uuids = Vec::new();
    for s in &found {
        uuids.push(s.uuid().await.unwrap_or_default());
    }
    // Any speaker can describe every group; ask the first one found.
    let groups = found.first()?.zone_group_state().await.ok()?;
    let coordinator = groups
        .into_iter()
        .find(|(_, members)| members.iter().any(|m| m.uuid() == room.uuid))
        .map(|(coordinator, _)| coordinator)
        .unwrap_or_else(|| room.uuid.clone());
    let index = uuids.iter().position(|u| *u == coordinator)?;
    Some(found.swap_remove(index))
}

fn speaker_base(speaker: &Speaker) -> String {
    let url = speaker.device().url();
    match url.authority() {
        Some(authority) => format!("http://{authority}"),
        None => String::new(),
    }
}

type Events = std::pin::Pin<
    Box<dyn Stream<Item = Result<std::collections::HashMap<String, String>, rupnp::Error>> + Send>,
>;

async fn subscribe(speaker: &Speaker, service: &URN) -> Option<(String, Events)> {
    let device = speaker.device();
    let service = device.find_service(service)?;
    match service.subscribe(device.url(), SUBSCRIPTION_SECS).await {
        Ok((sid, stream)) => Some((sid, Box::pin(stream))),
        Err(e) => {
            tracing::warn!("Sonos event subscription failed: {e}");
            None
        }
    }
}

async fn renew(speaker: &Speaker, service: &URN, sid: &str) {
    let device = speaker.device();
    if let Some(service) = device.find_service(service)
        && let Err(e) =
            within(service.renew_subscription(device.url(), sid, SUBSCRIPTION_SECS)).await
    {
        tracing::warn!("renewing Sonos events failed: {e}");
    }
}

/// What the player has told the core, so events only send real changes.
#[derive(Default)]
struct Seen {
    track_uri: Option<String>,
    /// Whether the song told to the core came with its name.
    track_named: bool,
    /// Whether the last check could read the playing song. While it can, the check alone says
    /// which song is playing: an event, coming late, may name one it has already moved past.
    checks_see_songs: bool,
    playing: bool,
    /// The transport state last told to the core ("PLAYING", "PAUSED_PLAYBACK", ...).
    state: Option<String>,
    position_ms: u32,
    duration_ms: u32,
}

async fn run(
    room: SonosRoom,
    cache: Arc<DiskCache>,
    mut commands: UnboundedReceiver<PlayerCommand>,
    inputs: UnboundedSender<Input>,
) {
    let send = |update| {
        let _ = inputs.send(Input::Player(update));
    };
    loop {
        let Some(speaker) = find_coordinator(&room).await else {
            tracing::warn!("Sonos room {} not found; retrying", room.name);
            send(PlayerUpdate::Disconnected);
            tokio::time::sleep(Duration::from_secs(15)).await;
            continue;
        };
        tracing::info!("playing through Sonos room {}", room.name);
        send(PlayerUpdate::Connected);
        let base = speaker_base(&speaker);
        let uuid = speaker.uuid().await.unwrap_or_else(|_| room.uuid.clone());
        let Some((av_sid, mut av_events)) = subscribe(&speaker, &AV_TRANSPORT).await else {
            send(PlayerUpdate::Disconnected);
            tokio::time::sleep(Duration::from_secs(15)).await;
            continue;
        };
        let rc = subscribe(&speaker, &RENDERING_CONTROL).await;
        let (rc_sid, mut rc_events) = match rc {
            Some((sid, events)) => (Some(sid), Some(events)),
            None => (None, None),
        };
        let mut seen = Seen::default();
        let mut renew_tick = tokio::time::interval(RENEW_EVERY);
        renew_tick.tick().await;
        let mut position_tick = tokio::time::interval(POSITION_EVERY);
        let lost = loop {
            tokio::select! {
                command = commands.recv() => match command {
                    None => return,
                    Some(command) => {
                        let what = format!("{command:?}");
                        if let Err(e) = apply(&speaker, &uuid, &cache, command).await {
                            tracing::warn!("Sonos command failed: {what}: {e}");
                            send(PlayerUpdate::Unavailable);
                        }
                        // Show the result straight away instead of waiting for events.
                        position_tick.reset_immediately();
                    }
                },
                event = av_events.next() => match event {
                    Some(Ok(vars)) => {
                        if let Some(xml) = vars.get("LastChange") {
                            let change = protocol::parse_transport_change(xml);
                            if on_transport(&change, Report::Event, &base, &mut seen, &send) {
                                // It names another song: ask the speaker which one plays now.
                                position_tick.reset_immediately();
                            }
                        }
                    }
                    _ => break true,
                },
                event = async {
                    match rc_events.as_mut() {
                        Some(events) => events.next().await,
                        None => std::future::pending().await,
                    }
                } => {
                    if let Some(Ok(vars)) = event
                        && let Some(percent) = vars.get("LastChange").and_then(|x| protocol::parse_volume_change(x))
                    {
                        send(PlayerUpdate::Volume { percent });
                    }
                },
                _ = position_tick.tick() => poll(&speaker, &base, &mut seen, &send).await,
                _ = renew_tick.tick() => {
                    renew(&speaker, &AV_TRANSPORT, &av_sid).await;
                    if let Some(sid) = &rc_sid {
                        renew(&speaker, &RENDERING_CONTROL, sid).await;
                    }
                },
            }
        };
        if lost {
            tracing::warn!("lost Sonos events from {}; reconnecting", room.name);
            send(PlayerUpdate::Disconnected);
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

/// Asks the speaker for its play state, song and position, and tells the core what changed.
async fn poll(speaker: &Speaker, base: &str, seen: &mut Seen, send: &impl Fn(PlayerUpdate)) {
    let device = speaker.device();
    let Some(service) = device.find_service(&AV_TRANSPORT) else {
        return;
    };
    let ask = |action| within(service.action(device.url(), action, "<InstanceID>0</InstanceID>"));
    let state = match ask("GetTransportInfo").await {
        Ok(mut vars) => vars.remove("CurrentTransportState"),
        Err(_) => return,
    };
    let info = ask("GetPositionInfo")
        .await
        .ok()
        .map(|vars| protocol::parse_position_info(&vars));
    on_position(info, state, base, seen, send);
}

/// What one poll found: the song first, so a new song's clock starts from its own zero, then
/// the position, then the play state.
fn on_position(
    info: Option<(protocol::TransportChange, Option<u32>)>,
    state: Option<String>,
    base: &str,
    seen: &mut Seen,
    send: &impl Fn(PlayerUpdate),
) {
    seen.checks_see_songs = info
        .as_ref()
        .is_some_and(|(change, _)| change.track_didl.is_some());
    if let Some((change, position_ms)) = info {
        on_transport(&change, Report::Check, base, seen, send);
        if let Some(position_ms) = position_ms
            && position_ms != seen.position_ms
        {
            seen.position_ms = position_ms;
            if seen.playing && state.as_deref() == Some("PLAYING") {
                send(PlayerUpdate::Position { position_ms });
            }
        }
    }
    if state.is_some() && state != seen.state {
        set_state(state.as_deref(), seen, send);
    }
}

/// Tells the core about a transport state it hasn't heard yet.
fn set_state(state: Option<&str>, seen: &mut Seen, send: &impl Fn(PlayerUpdate)) {
    seen.state = state.map(str::to_string);
    match state {
        Some("PLAYING") => {
            seen.playing = true;
            send(PlayerUpdate::Playing {
                position_ms: seen.position_ms,
            });
        }
        Some("PAUSED_PLAYBACK") => {
            seen.playing = false;
            send(PlayerUpdate::Paused {
                position_ms: seen.position_ms,
            });
        }
        Some("STOPPED") => {
            seen.playing = false;
            send(PlayerUpdate::Stopped);
        }
        Some("TRANSITIONING") => send(PlayerUpdate::Loading),
        _ => {}
    }
}

/// Where a transport change came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Report {
    /// The one-second check: what the speaker says now.
    Check,
    /// A UPnP event, which can be many seconds old.
    Event,
}

/// Tells the core what a transport change says. True when an event named a song other than
/// the one shown while checks can read songs: it was left out, and a check should run now.
fn on_transport(
    change: &protocol::TransportChange,
    from: Report,
    base: &str,
    seen: &mut Seen,
    send: &impl Fn(PlayerUpdate),
) -> bool {
    let duration_ms = change.duration_ms.unwrap_or(seen.duration_ms);
    let track = change.track_didl.as_deref().and_then(|didl| {
        protocol::parse_track_didl(didl, change.track_uri.as_deref(), duration_ms, base)
    });
    let new_song = track
        .as_ref()
        .is_some_and(|t| seen.track_uri.as_deref() != Some(t.uri.as_str()));
    // A late event can bring back a song the check has moved past; only the check says
    // which song plays. An event can still name the song shown, or stand in when checks
    // can't read songs.
    let stale = from == Report::Event && seen.checks_see_songs && new_song;
    if !stale {
        seen.duration_ms = duration_ms;
        if let Some(track) = track {
            // The same song again only matters when its name was missing and has now come.
            let named_now = !seen.track_named && !track.name.is_empty();
            if new_song || named_now {
                if new_song {
                    seen.position_ms = 0;
                }
                seen.track_uri = Some(track.uri.clone());
                seen.track_named = !track.name.is_empty();
                send(PlayerUpdate::TrackChanged(track));
            }
        }
    }
    if let Some(mode) = &change.play_mode {
        let (shuffle, repeat) = protocol::parse_play_mode(mode);
        send(PlayerUpdate::Shuffle(shuffle));
        send(PlayerUpdate::Repeat(repeat));
    }
    if change.state.is_some() && change.state != seen.state {
        set_state(change.state.as_deref(), seen, send);
    }
    stale
}

/// How long the speaker gets to answer one request. It usually takes a few hundredths of a
/// second. The Sonos libraries wait forever, and a speaker that lost power mid-request never
/// answers or closes the connection, which would stall this player until it restarted.
const REQUEST_LIMIT: Duration = Duration::from_secs(2);

/// Why a request to the speaker didn't work.
#[derive(Debug, thiserror::Error)]
enum RequestError {
    #[error("{0}")]
    Failed(String),
    #[error("no answer within {0:?}")]
    TimedOut(Duration),
}

/// One request to the speaker, given `REQUEST_LIMIT` to answer.
async fn within<T, E: std::fmt::Display>(
    request: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, RequestError> {
    within_limit(REQUEST_LIMIT, request).await
}

async fn within_limit<T, E: std::fmt::Display>(
    limit: Duration,
    request: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, RequestError> {
    match tokio::time::timeout(limit, request).await {
        Ok(result) => result.map_err(|e| RequestError::Failed(e.to_string())),
        Err(_) => Err(RequestError::TimedOut(limit)),
    }
}

/// Passes a result through, logging which step of a Sonos command failed.
fn step<T>(name: &str, result: Result<T, RequestError>) -> Result<T, RequestError> {
    if let Err(e) = &result {
        tracing::warn!("Sonos step failed: {name}: {e}");
    }
    result
}

/// Queues a Spotify album, playlist or song, trying each Spotify service type.
async fn enqueue(speaker: &Speaker, uri: &str, title: &str) -> Result<(), RequestError> {
    let mut last = None;
    for service in protocol::SPOTIFY_SERVICES {
        let Some((enqueued, didl)) = protocol::enqueue_item(uri, title, service) else {
            break;
        };
        // sonor puts argument values into the SOAP body as they are, so escape them here;
        // unescaped DIDL arrives as stray XML and Sonos answers 500.
        let (uri_arg, didl_arg) = (protocol::xml_escape(&enqueued), protocol::xml_escape(&didl));
        match within(speaker.queue_end(&uri_arg, &didl_arg)).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                tracing::warn!("Sonos refused to queue {enqueued} as service {service}: {e}");
                last = Some(e);
            }
        }
    }
    match last {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Loads what the core asked for into the speaker's queue and starts it.
async fn load(
    speaker: &Speaker,
    uuid: &str,
    cache: &DiskCache,
    context_uri: &str,
    start_index: Option<u32>,
    start_uri: Option<&str>,
    shuffle: bool,
) -> Result<(), RequestError> {
    step("clear the queue", within(speaker.clear_queue()).await)?;
    match protocol::kind_of(context_uri) {
        Some(Kind::Album | Kind::Playlist | Kind::Track) => {
            enqueue(speaker, context_uri, "").await?
        }
        _ if context_uri == LIKED_URI => {
            // No Sonos container for Liked Songs: queue the cached list.
            let tracks: Vec<Track> = cache.read(&tracks_key(LIKED_URI)).unwrap_or_default();
            for track in tracks.iter().take(MAX_QUEUED_SONGS) {
                enqueue(speaker, &track.uri, &track.name).await?;
            }
        }
        _ => {
            // Artists have no container either: play their first cached album.
            let albums: Vec<Collection> = cache.read(&tracks_key(context_uri)).unwrap_or_default();
            if let Some(album) = albums.first() {
                enqueue(speaker, &album.uri, &album.name).await?;
            }
        }
    }
    step(
        "play from the queue",
        within(speaker.set_transport_uri(&protocol::queue_uri(uuid), "")).await,
    )?;
    step("set shuffle", within(speaker.set_shuffle(shuffle)).await)?;
    let track_no = match (start_uri, start_index) {
        (Some(uri), _) => step("read the queue", within(speaker.queue()).await)?
            .iter()
            .position(|t| protocol::spotify_track_in(t.uri()).as_deref() == Some(uri))
            .map(|i| i as u32 + 1),
        (None, Some(index)) => Some(index + 1),
        (None, None) => None,
    };
    if let Some(n) = track_no {
        step("jump to the song", within(speaker.seek_track(n)).await)?;
    }
    step("play", within(speaker.play()).await)
}

async fn apply(
    speaker: &Speaker,
    uuid: &str,
    cache: &DiskCache,
    command: PlayerCommand,
) -> Result<(), RequestError> {
    match command {
        PlayerCommand::Load {
            context_uri,
            start_index,
            start_uri,
            shuffle,
        } => {
            load(
                speaker,
                uuid,
                cache,
                &context_uri,
                start_index,
                start_uri.as_deref(),
                shuffle,
            )
            .await
        }
        PlayerCommand::Play => within(speaker.play()).await,
        PlayerCommand::Pause => within(speaker.pause()).await,
        PlayerCommand::Next => within(speaker.next()).await,
        PlayerCommand::Previous => within(speaker.previous()).await,
        PlayerCommand::Seek { position_ms } => within(speaker.skip_to(position_ms / 1000)).await,
        PlayerCommand::SetVolume { percent } => {
            within(speaker.set_volume(u16::from(percent))).await
        }
        PlayerCommand::SetShuffle(shuffle) => within(speaker.set_shuffle(shuffle)).await,
        PlayerCommand::SetRepeat(repeat) => {
            within(speaker.set_repeat_mode(match repeat {
                Repeat::Off => RepeatMode::None,
                Repeat::Context => RepeatMode::All,
                Repeat::Track => RepeatMode::One,
            }))
            .await
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    const BASE: &str = "http://10.0.0.5:1400";

    /// A `GetPositionInfo` answer for a Spotify song, as a Sonos speaker gives it.
    fn position_info(id: &str, title: &str, rel_time: &str) -> HashMap<String, String> {
        let uri = format!("x-sonos-spotify:spotify%3atrack%3a{id}?sid=12&flags=8224&sn=2");
        let didl = format!(
            concat!(
                r#"<DIDL-Lite xmlns:dc="http://purl.org/dc/elements/1.1/" "#,
                r#"xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/" "#,
                r#"xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/">"#,
                r#"<item id="-1" parentID="-1" restricted="true"><res>{res}</res>"#,
                r#"<upnp:albumArtURI>/getaa?s=1&amp;u={id}</upnp:albumArtURI>"#,
                r#"<dc:title>{title}</dc:title><dc:creator>Band</dc:creator>"#,
                r#"<upnp:album>Album</upnp:album></item></DIDL-Lite>"#
            ),
            res = protocol::xml_escape(&uri),
            id = id,
            title = title,
        );
        [
            ("Track", "3"),
            ("TrackDuration", "0:03:51"),
            ("TrackMetaData", didl.as_str()),
            ("TrackURI", uri.as_str()),
            ("RelTime", rel_time),
            ("AbsTime", "NOT_IMPLEMENTED"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    /// Runs polls through `on_position` and returns what the core heard.
    struct Polls {
        seen: Seen,
        heard: RefCell<Vec<PlayerUpdate>>,
    }

    impl Polls {
        fn new() -> Self {
            Polls {
                seen: Seen::default(),
                heard: RefCell::new(Vec::new()),
            }
        }

        fn poll(&mut self, info: HashMap<String, String>, state: &str) -> Vec<PlayerUpdate> {
            let heard = &self.heard;
            let send = |u| heard.borrow_mut().push(u);
            on_position(
                Some(protocol::parse_position_info(&info)),
                Some(state.to_string()),
                BASE,
                &mut self.seen,
                &send,
            );
            heard.take()
        }

        fn event(&mut self, info: HashMap<String, String>) -> Vec<PlayerUpdate> {
            self.event_asks_for_check(info).0
        }

        /// What the core heard from an event, and whether the event asked for a check now.
        fn event_asks_for_check(
            &mut self,
            info: HashMap<String, String>,
        ) -> (Vec<PlayerUpdate>, bool) {
            let heard = &self.heard;
            let send = |u| heard.borrow_mut().push(u);
            let (change, _) = protocol::parse_position_info(&info);
            let check_now = on_transport(&change, Report::Event, BASE, &mut self.seen, &send);
            (heard.take(), check_now)
        }
    }

    fn songs(updates: &[PlayerUpdate]) -> Vec<(String, String)> {
        updates
            .iter()
            .filter_map(|u| match u {
                PlayerUpdate::TrackChanged(t) => Some((t.uri.clone(), t.name.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn position_info_reads_the_song_and_the_clock() {
        let (change, position) =
            protocol::parse_position_info(&position_info("A1", "Doors", "0:01:05"));
        assert_eq!(position, Some(65_000));
        assert_eq!(change.duration_ms, Some(231_000));
        assert_eq!(
            change.state, None,
            "the play state comes from GetTransportInfo"
        );
        let track = protocol::parse_track_didl(
            change.track_didl.as_deref().unwrap(),
            change.track_uri.as_deref(),
            231_000,
            BASE,
        )
        .unwrap();
        assert_eq!(track.uri, "spotify:track:A1");
        assert_eq!(track.name, "Doors");
        assert_eq!(track.artists, "Band");
        assert!(
            track
                .image_url
                .unwrap()
                .starts_with("http://10.0.0.5:1400/getaa?")
        );

        let mut empty = position_info("A1", "Doors", "NOT_IMPLEMENTED");
        empty.insert("TrackMetaData".into(), "NOT_IMPLEMENTED".into());
        let (change, position) = protocol::parse_position_info(&empty);
        assert_eq!((change.track_didl, position), (None, None));
    }

    #[test]
    fn the_next_song_shows_from_a_poll_without_waiting_for_its_event() {
        let mut p = Polls::new();
        let first = p.poll(position_info("A1", "One", "0:03:49"), "PLAYING");
        assert_eq!(songs(&first), [("spotify:track:A1".into(), "One".into())]);
        assert!(first.contains(&PlayerUpdate::Playing {
            position_ms: 229_000
        }));

        // Sonos moved on; no event yet.
        let next = p.poll(position_info("B2", "Two", "0:00:01"), "PLAYING");
        assert_eq!(songs(&next), [("spotify:track:B2".into(), "Two".into())]);
        // The song comes before its clock, so the screen doesn't count from the old one.
        assert!(matches!(next[0], PlayerUpdate::TrackChanged(_)));
        assert_eq!(next[1], PlayerUpdate::Position { position_ms: 1_000 });

        // The late event, and later polls, say nothing new.
        assert!(songs(&p.event(position_info("B2", "Two", "0:00:01"))).is_empty());
        assert!(songs(&p.poll(position_info("B2", "Two", "0:00:02"), "PLAYING")).is_empty());
    }

    #[test]
    fn a_song_first_seen_without_its_name_is_sent_again_once_named() {
        let mut p = Polls::new();
        let blank = p.poll(position_info("A1", "", "0:00:00"), "TRANSITIONING");
        assert_eq!(songs(&blank), [("spotify:track:A1".into(), String::new())]);
        let named = p.event(position_info("A1", "One", "0:00:00"));
        assert_eq!(songs(&named), [("spotify:track:A1".into(), "One".into())]);
        // A blank copy after that changes nothing.
        assert!(songs(&p.poll(position_info("A1", "", "0:00:02"), "PLAYING")).is_empty());
    }

    #[test]
    fn an_event_first_then_the_poll_is_one_song() {
        let mut p = Polls::new();
        assert_eq!(
            songs(&p.event(position_info("A1", "One", "0:00:00"))).len(),
            1
        );
        assert!(songs(&p.poll(position_info("A1", "One", "0:00:01"), "PLAYING")).is_empty());
    }

    #[test]
    fn a_late_event_never_brings_back_a_song_already_passed() {
        let mut p = Polls::new();
        // Quick skips: the checks see A, B, then C.
        for (id, name) in [("A1", "One"), ("B2", "Two"), ("C3", "Three")] {
            p.poll(position_info(id, name, "0:00:01"), "PLAYING");
        }
        // B's event arrives late.
        let (heard, check_now) = p.event_asks_for_check(position_info("B2", "Two", "0:00:01"));
        assert!(songs(&heard).is_empty(), "the screen stays on C");
        assert!(check_now, "a check runs now to confirm");
        assert_eq!(p.seen.track_uri.as_deref(), Some("spotify:track:C3"));
        // The check still says C: nothing new.
        assert!(songs(&p.poll(position_info("C3", "Three", "0:00:02"), "PLAYING")).is_empty());
    }

    #[test]
    fn events_name_songs_when_checks_cant_read_them() {
        let mut p = Polls::new();
        let mut blind = position_info("A1", "One", "0:00:05");
        blind.insert("TrackMetaData".into(), "NOT_IMPLEMENTED".into());
        assert!(songs(&p.poll(blind, "PLAYING")).is_empty());
        let (heard, check_now) = p.event_asks_for_check(position_info("B2", "Two", "0:00:00"));
        assert_eq!(songs(&heard), [("spotify:track:B2".into(), "Two".into())]);
        assert!(!check_now);
    }

    #[tokio::test]
    async fn a_speaker_that_never_answers_is_given_up_on() {
        let limit = Duration::from_millis(20);
        let silent = std::future::pending::<Result<(), sonor::Error>>();
        let started = std::time::Instant::now();
        let result = within_limit(limit, silent).await;
        assert!(matches!(result, Err(RequestError::TimedOut(_))));
        assert!(started.elapsed() < Duration::from_secs(1));

        let answered = within_limit(limit, async { Ok::<_, sonor::Error>(7) }).await;
        assert_eq!(answered.unwrap(), 7);
        let refused = within_limit(limit, async { Err::<(), _>("refused") }).await;
        assert_eq!(refused.unwrap_err().to_string(), "refused");
    }
}
