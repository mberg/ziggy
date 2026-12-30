use super::*;
use crate::model::{
    Account, Collection, CollectionKind, EditOutcome, LIKED_URI, PlayRecord, PlaylistEdit,
    SearchResults, Section, Track,
};
use crate::settings::{Output, Speaker};

pub(crate) fn config() -> CoreConfig {
    CoreConfig {
        dim_after_ms: 60_000,
        off_after_ms: 120_000,
        initial_volume: 50,
        device_name: "Ziggy Test".into(),
        speaker: None,
        saved: Default::default(),
        bluetooth: true,
        books_user: None,
        books_config_url: None,
        voice: true,
        home: Vec::new(),
        airplay: false,
        wifi_picker: true,
        spotify: true,
        my_music: false,
        music_share_available: false,
        music_share_default: false,
    }
}

pub(crate) fn core() -> Core {
    Core::new(config(), 0).0
}

pub(crate) fn playlist(n: u32) -> Collection {
    Collection {
        uri: format!("spotify:playlist:p{n}"),
        kind: CollectionKind::Playlist,
        name: format!("Playlist {n}"),
        subtitle: "Mum".into(),
        image_url: Some(format!("https://i.scdn.co/image/p{n}")),
        ..Default::default()
    }
}

pub(crate) fn track(n: u32) -> Track {
    Track {
        uri: format!("spotify:track:t{n}"),
        name: format!("Song {n}"),
        artists: "Band".into(),
        album: "Album".into(),
        image_url: None,
        duration_ms: 180_000,
        album_uri: Some("spotify:album:a1".into()),
        artist_uri: Some("spotify:artist:r1".into()),
        position: None,
    }
}

pub(crate) fn ui(action: UiAction) -> Input {
    Input::Ui(action)
}

pub(crate) fn with_tracks(core: &mut Core, uri: &str, n: u32) {
    core.handle(
        Input::Library(LibraryUpdate::Tracks {
            collection_uri: uri.into(),
            tracks: (0..n).map(track).collect(),
        }),
        0,
    );
}

#[test]
fn new_requests_initial_sections_and_shows_albums() {
    let (core, effects) = Core::new(config(), 0);
    assert_eq!(core.state().screen, Screen::Grid(Section::Albums));
    assert_eq!(
        effects,
        vec![
            Effect::Library(LibraryRequest::Section(Section::Playlists)),
            Effect::Library(LibraryRequest::Section(Section::Albums)),
            Effect::History(HistoryCommand::LoadRecent),
            Effect::Library(LibraryRequest::Tracks {
                collection_uri: LIKED_URI.into()
            }),
            Effect::Library(LibraryRequest::Account),
            Effect::Display(DisplayMode::Active),
        ]
    );
    assert!(core.state().sections[&Section::Playlists].loading);
    assert_eq!(core.state().playback.volume, 50);
}

#[test]
fn show_section_switches_grid_and_clears_back_stack() {
    let mut c = core();
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    let fx = c.handle(ui(UiAction::ShowSection(Section::Albums)), 0);
    assert_eq!(c.state().screen, Screen::Grid(Section::Albums));
    assert_eq!(c.state().section, Section::Albums);
    assert!(c.state().back_stack.is_empty());
    assert_eq!(
        fx,
        vec![Effect::Library(LibraryRequest::Section(Section::Albums))]
    );
}

#[test]
fn show_liked_opens_liked_detail() {
    let mut c = core();
    let fx = c.handle(ui(UiAction::ShowSection(Section::Liked)), 0);
    assert_eq!(c.state().screen, Screen::Detail(LIKED_URI.into()));
    assert_eq!(c.state().section, Section::Liked);
    assert_eq!(
        fx,
        vec![Effect::Library(LibraryRequest::Tracks {
            collection_uri: LIKED_URI.into()
        })]
    );
}

#[test]
fn open_collection_then_back() {
    let mut c = core();
    let fx = c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    assert_eq!(
        c.state().screen,
        Screen::Detail("spotify:playlist:p1".into())
    );
    assert!(c.state().tracks["spotify:playlist:p1"].loading);
    assert_eq!(
        fx,
        vec![Effect::Library(LibraryRequest::Tracks {
            collection_uri: "spotify:playlist:p1".into()
        })]
    );
    c.handle(ui(UiAction::Back), 0);
    assert_eq!(c.state().screen, Screen::Grid(Section::Albums));
}

#[test]
fn back_on_empty_stack_is_noop() {
    let mut c = core();
    let fx = c.handle(ui(UiAction::Back), 0);
    assert!(fx.is_empty());
    assert_eq!(c.state().screen, Screen::Grid(Section::Albums));
}

#[test]
fn section_update_stores_data_and_marks_online() {
    let mut c = core();
    c.handle(
        Input::Library(LibraryUpdate::SectionFailed {
            section: Section::Albums,
            reason: FailReason::Offline,
        }),
        0,
    );
    assert!(!c.state().online);
    c.handle(
        Input::Library(LibraryUpdate::Section {
            section: Section::Playlists,
            items: vec![playlist(1)],
        }),
        0,
    );
    let slot = &c.state().sections[&Section::Playlists];
    assert_eq!(slot.data.as_deref(), Some(&vec![playlist(1)]));
    assert!(!slot.loading && !slot.failed);
    assert!(c.state().online);
}

#[test]
fn failure_keeps_cached_data_and_only_marks_failed_without_data() {
    let mut c = core();
    c.handle(
        Input::Library(LibraryUpdate::Section {
            section: Section::Playlists,
            items: vec![playlist(1)],
        }),
        0,
    );
    c.handle(
        Input::Library(LibraryUpdate::SectionFailed {
            section: Section::Playlists,
            reason: FailReason::Other,
        }),
        0,
    );
    let slot = &c.state().sections[&Section::Playlists];
    assert!(slot.data.is_some());
    assert!(!slot.failed);

    c.handle(
        Input::Library(LibraryUpdate::SectionFailed {
            section: Section::Albums,
            reason: FailReason::Other,
        }),
        0,
    );
    assert!(c.state().sections[&Section::Albums].failed);
}

// Ruling R11: only the player's login rejection shows the sign-in screen.
#[test]
fn only_player_auth_invalid_sets_auth_needed() {
    let mut c = core();
    c.handle(
        Input::Library(LibraryUpdate::TracksFailed {
            collection_uri: "x".into(),
            reason: FailReason::Auth,
        }),
        0,
    );
    assert!(!c.state().auth_needed);
    assert!(c.state().tracks["x"].failed, "shows Can't load this");
    c.handle(
        Input::Library(LibraryUpdate::SectionFailed {
            section: Section::Albums,
            reason: FailReason::Auth,
        }),
        0,
    );
    assert!(!c.state().auth_needed);
    assert!(c.state().online);
    let mut c = core();
    c.handle(Input::AuthInvalid, 0);
    assert!(c.state().auth_needed);
}

#[test]
fn tracks_update_stores_data() {
    let mut c = core();
    with_tracks(&mut c, "spotify:playlist:p1", 3);
    let slot = &c.state().tracks["spotify:playlist:p1"];
    assert_eq!(slot.data.as_ref().map(|t| t.len()), Some(3));
}

fn load(uri: &str, start: Option<u32>, shuffle: bool) -> Effect {
    Effect::Player(PlayerCommand::Load {
        context_uri: uri.into(),
        start_index: start,
        start_uri: None,
        shuffle,
    })
}

#[test]
fn play_collection_is_optimistic() {
    let mut c = core();
    with_tracks(&mut c, "spotify:playlist:p1", 3);
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    let fx = c.handle(
        ui(UiAction::PlayCollection {
            uri: "spotify:playlist:p1".into(),
            shuffle: false,
        }),
        0,
    );
    assert_eq!(fx, vec![load("spotify:playlist:p1", Some(0), false)]);
    let pb = &c.state().playback;
    assert_eq!(pb.status, PlayStatus::Loading);
    assert_eq!(pb.track, Some(track(0)));
    assert_eq!(pb.context_uri.as_deref(), Some("spotify:playlist:p1"));
    assert_eq!(c.state().screen, Screen::NowPlaying);
    c.handle(ui(UiAction::Back), 0);
    assert_eq!(
        c.state().screen,
        Screen::Detail("spotify:playlist:p1".into())
    );
}

#[test]
fn play_collection_shuffled_has_no_known_first_track() {
    let mut c = core();
    with_tracks(&mut c, "spotify:playlist:p1", 3);
    let fx = c.handle(
        ui(UiAction::PlayCollection {
            uri: "spotify:playlist:p1".into(),
            shuffle: true,
        }),
        0,
    );
    assert_eq!(fx, vec![load("spotify:playlist:p1", None, true)]);
    assert_eq!(c.state().playback.track, None);
    assert!(c.state().playback.shuffle);
}

// Review focus 1: double taps.
#[test]
fn double_tap_play_sends_one_load() {
    let mut c = core();
    let play = UiAction::PlayCollection {
        uri: "spotify:playlist:p1".into(),
        shuffle: false,
    };
    let first = c.handle(ui(play.clone()), 10_000);
    let second = c.handle(ui(play.clone()), 10_400);
    assert_eq!(first, vec![load("spotify:playlist:p1", Some(0), false)]);
    assert!(second.is_empty());
    assert_eq!(c.state().back_stack.len(), 1, "no duplicate navigation");
    let third = c.handle(ui(play), 11_500);
    assert_eq!(third, vec![load("spotify:playlist:p1", Some(0), false)]);
}

#[test]
fn play_track_uses_index_and_current_shuffle() {
    let mut c = core();
    with_tracks(&mut c, "spotify:album:a1", 5);
    c.handle(Input::Player(PlayerUpdate::Shuffle(true)), 0);
    let fx = c.handle(
        ui(UiAction::PlayTrack {
            collection_uri: "spotify:album:a1".into(),
            index: 3,
        }),
        0,
    );
    assert_eq!(fx, vec![load("spotify:album:a1", Some(3), true)]);
    assert_eq!(c.state().playback.track, Some(track(3)));
}

#[test]
fn toggle_play_flips_status_optimistically() {
    let mut c = core();
    assert!(
        c.handle(ui(UiAction::TogglePlay), 0).is_empty(),
        "nothing loaded"
    );
    c.handle(
        ui(UiAction::PlayCollection {
            uri: "spotify:playlist:p1".into(),
            shuffle: false,
        }),
        0,
    );
    c.handle(Input::Player(PlayerUpdate::Playing { position_ms: 0 }), 0);
    let fx = c.handle(ui(UiAction::TogglePlay), 0);
    assert_eq!(fx, vec![Effect::Player(PlayerCommand::Pause)]);
    assert_eq!(c.state().playback.status, PlayStatus::Paused);
    let fx = c.handle(ui(UiAction::TogglePlay), 0);
    assert_eq!(fx, vec![Effect::Player(PlayerCommand::Play)]);
    assert_eq!(c.state().playback.status, PlayStatus::Playing);
}

#[test]
fn player_updates_change_playback() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(7))), 0);
    c.handle(
        Input::Player(PlayerUpdate::Playing { position_ms: 1_000 }),
        0,
    );
    c.handle(
        Input::Player(PlayerUpdate::Position { position_ms: 5_000 }),
        0,
    );
    c.handle(Input::Player(PlayerUpdate::Volume { percent: 120 }), 0);
    c.handle(
        Input::Player(PlayerUpdate::Repeat(crate::model::Repeat::Track)),
        0,
    );
    let pb = &c.state().playback;
    assert_eq!(pb.track, Some(track(7)));
    assert_eq!(pb.status, PlayStatus::Playing);
    assert_eq!(pb.position_ms, 5_000);
    assert_eq!(pb.volume, 100);
    assert_eq!(pb.repeat, crate::model::Repeat::Track);
    c.handle(
        Input::Player(PlayerUpdate::Paused { position_ms: 6_000 }),
        0,
    );
    assert_eq!(c.state().playback.status, PlayStatus::Paused);
    c.handle(Input::Player(PlayerUpdate::Stopped), 0);
    assert_eq!(c.state().playback.status, PlayStatus::Stopped);
}

#[test]
fn controls_emit_commands() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(1))), 0);
    assert_eq!(
        c.handle(ui(UiAction::Next), 0),
        vec![Effect::Player(PlayerCommand::Next)]
    );
    assert_eq!(
        c.handle(ui(UiAction::Previous), 0),
        vec![Effect::Player(PlayerCommand::Previous)]
    );
    assert_eq!(
        c.handle(
            ui(UiAction::Seek {
                position_ms: 999_999
            }),
            0
        ),
        vec![Effect::Player(PlayerCommand::Seek {
            position_ms: 180_000
        })],
        "seek is clamped to the track length"
    );
    assert_eq!(
        c.handle(ui(UiAction::SetVolume { percent: 150 }), 0),
        vec![Effect::Player(PlayerCommand::SetVolume { percent: 100 })]
    );
    assert_eq!(
        c.handle(ui(UiAction::ToggleShuffle), 0),
        vec![Effect::Player(PlayerCommand::SetShuffle(true))]
    );
    assert_eq!(
        c.handle(ui(UiAction::CycleRepeat), 0),
        vec![Effect::Player(PlayerCommand::SetRepeat(
            crate::model::Repeat::Context
        ))]
    );
}

#[test]
fn open_now_playing_needs_something_playing() {
    let mut c = core();
    c.handle(ui(UiAction::OpenNowPlaying), 0);
    assert_eq!(c.state().screen, Screen::Grid(Section::Albums));
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(1))), 0);
    c.handle(ui(UiAction::OpenNowPlaying), 0);
    assert_eq!(c.state().screen, Screen::NowPlaying);
}

#[test]
fn unavailable_shows_notice_that_expires() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::Unavailable), 1_000);
    assert_eq!(c.state().notice, Some(Notice::TrackUnavailable));
    c.handle(Input::Tick, 3_000);
    assert_eq!(c.state().notice, Some(Notice::TrackUnavailable));
    c.handle(Input::Tick, 5_100);
    assert_eq!(c.state().notice, None);
}

#[test]
fn play_while_offline_shows_notice_but_still_loads() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::Disconnected), 0);
    let fx = c.handle(
        ui(UiAction::PlayCollection {
            uri: "spotify:playlist:p1".into(),
            shuffle: false,
        }),
        0,
    );
    assert_eq!(fx, vec![load("spotify:playlist:p1", Some(0), false)]);
    assert_eq!(c.state().notice, Some(Notice::NoInternet));
}

#[test]
fn idle_dims_then_turns_off_and_touch_wakes() {
    let mut c = core();
    assert!(c.handle(Input::Tick, 59_000).is_empty());
    assert_eq!(
        c.handle(Input::Tick, 60_000),
        vec![Effect::Display(DisplayMode::Dim)]
    );
    assert_eq!(
        c.handle(Input::Tick, 120_000),
        vec![Effect::Display(DisplayMode::Off)]
    );
    assert_eq!(c.state().display, DisplayMode::Off);
    let fx = c.handle(ui(UiAction::Touch), 121_000);
    assert_eq!(fx, vec![Effect::Display(DisplayMode::Active)]);
    assert!(c.handle(Input::Tick, 122_000).is_empty());
}

#[test]
fn playing_keeps_screen_awake_and_wakes_it() {
    let mut c = core();
    c.handle(Input::Tick, 60_000);
    assert_eq!(c.state().display, DisplayMode::Dim);
    let fx = c.handle(
        Input::Player(PlayerUpdate::Playing { position_ms: 0 }),
        61_000,
    );
    assert_eq!(fx, vec![Effect::Display(DisplayMode::Active)]);
    assert!(c.handle(Input::Tick, 500_000).is_empty());
    assert_eq!(c.state().display, DisplayMode::Active);
}

// Review focus 5: Wi-Fi down at boot.
#[test]
fn reconnect_rerequests_library_and_open_detail() {
    let mut c = core();
    c.handle(
        Input::Library(LibraryUpdate::SectionFailed {
            section: Section::Playlists,
            reason: FailReason::Offline,
        }),
        0,
    );
    c.handle(ui(UiAction::OpenCollection("spotify:album:a1".into())), 0);
    let fx = c.handle(Input::Player(PlayerUpdate::Connected), 0);
    assert!(c.state().online);
    assert_eq!(
        fx,
        vec![
            Effect::Library(LibraryRequest::Section(Section::Playlists)),
            Effect::Library(LibraryRequest::Section(Section::Albums)),
            Effect::History(HistoryCommand::LoadRecent),
            Effect::Library(LibraryRequest::Tracks {
                collection_uri: "spotify:album:a1".into()
            }),
            Effect::Library(LibraryRequest::Account),
        ]
    );
}

#[test]
fn account_is_stored_and_not_rerequested_on_reconnect() {
    let mut c = core();
    let account = Account {
        id: "1255644".into(),
        name: "Sam".into(),
    };
    c.handle(Input::Library(LibraryUpdate::Account(account.clone())), 0);
    assert_eq!(c.state().account, Some(account));
    let fx = c.handle(Input::Player(PlayerUpdate::Connected), 0);
    assert!(!fx.contains(&Effect::Library(LibraryRequest::Account)));
}

#[test]
fn disconnect_pauses_and_marks_offline() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::Playing { position_ms: 0 }), 0);
    c.handle(Input::Player(PlayerUpdate::Disconnected), 0);
    assert!(!c.state().online);
    assert_eq!(c.state().playback.status, PlayStatus::Paused);
}

#[test]
fn speaker_status_is_tracked() {
    let mut cfg = config();
    cfg.speaker = Some(boombox());
    let mut c = Core::new(cfg, 0).0;
    c.handle(Input::Speaker { connected: false }, 0);
    assert!(!c.state().speaker_connected);
}

#[test]
fn reconnect_reissues_a_pending_load() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::Disconnected), 0);
    c.handle(
        ui(UiAction::PlayCollection {
            uri: "spotify:playlist:p1".into(),
            shuffle: true,
        }),
        0,
    );
    assert_eq!(c.state().playback.status, PlayStatus::Loading);
    let fx = c.handle(Input::Player(PlayerUpdate::Connected), 5_000);
    assert!(fx.contains(&load("spotify:playlist:p1", None, true)));

    // Nothing pending once playback started.
    c.handle(
        Input::Player(PlayerUpdate::Playing { position_ms: 0 }),
        6_000,
    );
    c.handle(Input::Player(PlayerUpdate::Disconnected), 7_000);
    let fx = c.handle(Input::Player(PlayerUpdate::Connected), 8_000);
    assert!(
        !fx.iter()
            .any(|e| matches!(e, Effect::Player(PlayerCommand::Load { .. })))
    );
}

// ---- Search and artists ----

fn searching() -> Core {
    let mut c = core();
    c.handle(ui(UiAction::ShowSection(Section::Search)), 0);
    c
}

fn type_text(c: &mut Core, text: &str, at_ms: u64) {
    c.handle(ui(UiAction::KeyPressed(text.into())), at_ms);
}

fn search_requests(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Library(LibraryRequest::Search(q)) => Some(q.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn search_section_opens_with_keyboard() {
    let c = searching();
    assert_eq!(c.state().screen, Screen::Search);
    assert_eq!(c.state().section, Section::Search);
    assert!(c.state().keyboard_open);
    assert!(c.wants_search_tick());
}

#[test]
fn search_waits_for_a_pause_in_typing_and_sends_once() {
    let mut c = searching();
    type_text(&mut c, "a", 1_000);
    type_text(&mut c, "b", 1_100);
    assert!(search_requests(&c.handle(Input::SearchTick, 1_499)).is_empty());
    assert_eq!(search_requests(&c.handle(Input::SearchTick, 1_500)), ["ab"]);
    assert!(search_requests(&c.handle(Input::SearchTick, 2_000)).is_empty());
    assert!(c.state().search.results.loading);
}

#[test]
fn query_is_trimmed_and_whitespace_only_sends_nothing() {
    let mut c = searching();
    type_text(&mut c, " ", 0);
    assert!(search_requests(&c.handle(Input::SearchTick, 1_000)).is_empty());
    type_text(&mut c, "abba ", 1_000);
    assert_eq!(
        search_requests(&c.handle(Input::SearchTick, 2_000)),
        ["abba"]
    );
}

#[test]
fn clearing_drops_results_without_a_request() {
    let mut c = searching();
    type_text(&mut c, "ab", 0);
    c.handle(Input::SearchTick, 1_000);
    let fx = c.handle(ui(UiAction::ClearSearch), 1_100);
    assert!(search_requests(&fx).is_empty());
    assert_eq!(c.state().search.query, "");
    assert_eq!(c.state().search.results, Slot::default());
}

#[test]
fn stale_results_are_dropped_and_current_ones_kept() {
    let mut c = searching();
    type_text(&mut c, "ab", 0);
    c.handle(Input::SearchTick, 1_000);
    let results = |name: &str| {
        Input::Library(LibraryUpdate::SearchResults {
            query: name.into(),
            results: SearchResults {
                playlists: vec![playlist(1)],
                ..Default::default()
            },
        })
    };
    c.handle(results("a"), 1_000);
    assert!(c.state().search.results.data.is_none());
    c.handle(results("ab"), 1_000);
    assert!(c.state().search.results.data.is_some());
    assert!(!c.state().search.results.loading);
}

#[test]
fn typing_is_ignored_off_the_search_screen() {
    let mut c = core();
    type_text(&mut c, "x", 0);
    assert_eq!(c.state().search.query, "");
}

#[test]
fn leaving_search_closes_the_keyboard() {
    let mut c = searching();
    c.handle(ui(UiAction::OpenCollection("spotify:album:a1".into())), 0);
    assert!(!c.state().keyboard_open);
    c.handle(ui(UiAction::Back), 0);
    assert_eq!(c.state().screen, Screen::Search);
}

#[test]
fn open_artist_requests_albums_and_back_returns_to_search() {
    let mut c = searching();
    let fx = c.handle(ui(UiAction::OpenArtist("spotify:artist:r1".into())), 0);
    assert_eq!(c.state().screen, Screen::Artist("spotify:artist:r1".into()));
    assert!(fx.contains(&Effect::Library(LibraryRequest::ArtistAlbums {
        artist_uri: "spotify:artist:r1".into()
    })));
    c.handle(ui(UiAction::Back), 0);
    assert_eq!(c.state().screen, Screen::Search);
}

#[test]
fn play_song_plays_it_within_its_album() {
    let mut c = searching();
    type_text(&mut c, "song", 0);
    c.handle(Input::SearchTick, 1_000);
    c.handle(
        Input::Library(LibraryUpdate::SearchResults {
            query: "song".into(),
            results: SearchResults {
                tracks: vec![track(7)],
                ..Default::default()
            },
        }),
        1_000,
    );
    let fx = c.handle(ui(UiAction::PlaySong("spotify:track:t7".into())), 2_000);
    assert!(fx.contains(&Effect::Player(PlayerCommand::Load {
        context_uri: "spotify:album:a1".into(),
        start_index: None,
        start_uri: Some("spotify:track:t7".into()),
        shuffle: false,
    })));
    assert_eq!(c.state().playback.track, Some(track(7)));
    assert_eq!(c.state().screen, Screen::NowPlaying);
}

#[test]
fn play_song_without_an_album_plays_the_track_itself() {
    let mut c = searching();
    let mut lonely = track(8);
    lonely.album_uri = None;
    c.state.search.results.data = Some(Arc::new(SearchResults {
        tracks: vec![lonely],
        ..Default::default()
    }));
    let fx = c.handle(ui(UiAction::PlaySong("spotify:track:t8".into())), 0);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Player(PlayerCommand::Load { context_uri, .. }) if context_uri == "spotify:track:t8"
    )));
}

#[test]
fn forbidden_track_list_is_marked_forbidden_not_failed() {
    let mut c = core();
    c.handle(
        Input::Library(LibraryUpdate::TracksFailed {
            collection_uri: "spotify:playlist:p9".into(),
            reason: FailReason::Forbidden,
        }),
        0,
    );
    let slot = &c.state().tracks["spotify:playlist:p9"];
    assert!(slot.forbidden && !slot.failed);
}

#[test]
fn closing_search_returns_to_the_previous_section() {
    let mut c = core();
    c.handle(ui(UiAction::ShowSection(Section::Albums)), 0);
    c.handle(ui(UiAction::ShowSection(Section::Search)), 0);
    c.handle(ui(UiAction::OpenArtist("spotify:artist:r1".into())), 0);
    c.handle(ui(UiAction::Back), 0);
    c.handle(ui(UiAction::CloseSearch), 0);
    assert_eq!(c.state().screen, Screen::Grid(Section::Albums));
    assert_eq!(c.state().section, Section::Albums);
    assert!(!c.state().keyboard_open);
}

// ---- Playlist editing ----

fn me() -> Account {
    Account {
        id: "me".into(),
        name: "Sam".into(),
    }
}

fn mine(n: u32) -> Collection {
    Collection {
        owner_id: Some("me".into()),
        snapshot_id: Some(format!("s{n}")),
        ..playlist(n)
    }
}

/// A core signed in as `me` with playlist 1 (owned, 3 songs) and playlist 2 (someone else's).
fn editor() -> Core {
    let mut c = core();
    c.handle(Input::Library(LibraryUpdate::Account(me())), 0);
    c.handle(
        Input::Library(LibraryUpdate::Section {
            section: Section::Playlists,
            items: vec![mine(1), playlist(2)],
        }),
        0,
    );
    with_tracks(&mut c, "spotify:playlist:p1", 3);
    c
}

fn edit_of(fx: &[Effect]) -> (u64, PlaylistEdit) {
    fx.iter()
        .find_map(|e| match e {
            Effect::Library(LibraryRequest::Edit { id, edit }) => Some((*id, edit.clone())),
            _ => None,
        })
        .expect("an edit")
}

fn track_names(c: &Core, uri: &str) -> Vec<String> {
    c.state().tracks[uri]
        .data
        .as_ref()
        .unwrap()
        .iter()
        .map(|t| t.name.clone())
        .collect()
}

#[test]
fn adding_a_song_shows_at_once_and_reloads_after_success() {
    let mut c = editor();
    c.state.search.results.data = Some(Arc::new(SearchResults {
        tracks: vec![track(9)],
        ..Default::default()
    }));
    c.handle(ui(UiAction::OpenPicker("spotify:track:t9".into())), 0);
    assert_eq!(c.state().picker.as_deref(), Some("spotify:track:t9"));
    let fx = c.handle(ui(UiAction::PickPlaylist("spotify:playlist:p1".into())), 0);
    let (id, edit) = edit_of(&fx);
    assert_eq!(
        edit,
        PlaylistEdit::Add {
            playlist_uri: "spotify:playlist:p1".into(),
            track_uri: "spotify:track:t9".into()
        }
    );
    assert_eq!(c.state().picker, None);
    assert_eq!(
        track_names(&c, "spotify:playlist:p1").last().unwrap(),
        "Song 9"
    );
    assert_eq!(c.state().notice, Some(Notice::AddedTo("Playlist 1".into())));
    let fx = c.handle(
        Input::Library(LibraryUpdate::EditDone {
            id,
            outcome: EditOutcome::Done,
        }),
        0,
    );
    assert!(fx.contains(&Effect::Library(LibraryRequest::ReloadTracks {
        collection_uri: "spotify:playlist:p1".into()
    })));
}

#[test]
fn a_refused_edit_is_undone_with_a_notice() {
    let mut c = editor();
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    c.handle(ui(UiAction::EditPlaylist("spotify:playlist:p1".into())), 0);
    let fx = c.handle(ui(UiAction::RemoveTrack(0)), 0);
    let (id, edit) = edit_of(&fx);
    assert_eq!(
        edit,
        PlaylistEdit::Remove {
            playlist_uri: "spotify:playlist:p1".into(),
            track_uri: "spotify:track:t0".into(),
            snapshot_id: Some("s1".into()),
        }
    );
    assert_eq!(track_names(&c, "spotify:playlist:p1"), ["Song 1", "Song 2"]);
    c.handle(
        Input::Library(LibraryUpdate::EditFailed {
            id,
            reason: FailReason::Forbidden,
        }),
        0,
    );
    assert_eq!(
        track_names(&c, "spotify:playlist:p1"),
        ["Song 0", "Song 1", "Song 2"]
    );
    assert_eq!(c.state().notice, Some(Notice::CouldntSave));
}

#[test]
fn duplicate_add_is_refused_with_a_notice() {
    let mut c = editor();
    c.handle(ui(UiAction::OpenPicker("spotify:track:t1".into())), 0);
    let fx = c.handle(ui(UiAction::PickPlaylist("spotify:playlist:p1".into())), 0);
    assert!(fx.is_empty());
    assert_eq!(
        c.state().notice,
        Some(Notice::AlreadyIn("Playlist 1".into()))
    );
}

#[test]
fn edits_are_refused_offline() {
    let mut c = editor();
    c.handle(Input::Player(PlayerUpdate::Disconnected), 0);
    c.handle(ui(UiAction::OpenPicker("spotify:track:t9".into())), 0);
    let fx = c.handle(ui(UiAction::PickPlaylist("spotify:playlist:p1".into())), 0);
    assert!(fx.is_empty());
    assert_eq!(c.state().notice, Some(Notice::NoInternet));
}

#[test]
fn only_owned_playlists_can_enter_edit_mode() {
    let mut c = editor();
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p2".into())),
        0,
    );
    c.handle(ui(UiAction::EditPlaylist("spotify:playlist:p2".into())), 0);
    assert_eq!(c.state().editing, None);
    c.handle(ui(UiAction::Back), 0);
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    c.handle(ui(UiAction::EditPlaylist("spotify:playlist:p1".into())), 0);
    assert_eq!(c.state().editing.as_deref(), Some("spotify:playlist:p1"));
    c.handle(ui(UiAction::Back), 0);
    assert_eq!(c.state().editing, None);
}

#[test]
fn creating_a_playlist_shows_a_placeholder_then_the_real_one() {
    let mut c = editor();
    c.handle(ui(UiAction::OpenPicker("spotify:track:t1".into())), 0);
    c.handle(ui(UiAction::NewPlaylist), 0);
    assert_eq!(c.state().picker, None);
    for key in ["R", "o", "a", "d"] {
        c.handle(ui(UiAction::KeyPressed(key.into())), 0);
    }
    c.handle(ui(UiAction::Backspace), 0);
    c.handle(ui(UiAction::KeyPressed("d".into())), 0);
    let fx = c.handle(ui(UiAction::KeyboardDone), 0);
    let (id, edit) = edit_of(&fx);
    assert_eq!(
        edit,
        PlaylistEdit::Create {
            name: "Road".into(),
            track_uri: Some("spotify:track:t1".into())
        }
    );
    assert_eq!(c.state().text_entry, None);
    let placeholder = c.state().sections[&Section::Playlists]
        .data
        .as_ref()
        .unwrap()[0]
        .clone();
    assert_eq!(placeholder.name, "Road");
    assert_eq!(track_names(&c, &placeholder.uri), ["Song 1"]);

    let real = mine(7);
    c.handle(
        Input::Library(LibraryUpdate::EditDone {
            id,
            outcome: EditOutcome::Created(real.clone()),
        }),
        0,
    );
    let lists = c.state().sections[&Section::Playlists]
        .data
        .clone()
        .unwrap();
    assert_eq!(lists[0], real);
    assert!(!c.state().tracks.contains_key(&placeholder.uri));
    assert_eq!(track_names(&c, &real.uri), ["Song 1"]);
}

#[test]
fn empty_names_are_not_saved() {
    let mut c = editor();
    c.handle(ui(UiAction::OpenPicker("spotify:track:t1".into())), 0);
    c.handle(ui(UiAction::NewPlaylist), 0);
    c.handle(ui(UiAction::KeyPressed("  ".into())), 0);
    let fx = c.handle(ui(UiAction::KeyboardDone), 0);
    assert!(fx.is_empty());
    assert!(c.state().text_entry.is_some());
    c.handle(ui(UiAction::CancelText), 0);
    assert_eq!(c.state().text_entry, None);
}

#[test]
fn rename_starts_with_the_current_name() {
    let mut c = editor();
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    c.handle(ui(UiAction::EditPlaylist("spotify:playlist:p1".into())), 0);
    c.handle(ui(UiAction::RenamePlaylist), 0);
    assert_eq!(c.state().text_entry.as_ref().unwrap().text, "Playlist 1");
    c.handle(ui(UiAction::KeyPressed("!".into())), 0);
    let fx = c.handle(ui(UiAction::KeyboardDone), 0);
    assert!(
        matches!(edit_of(&fx).1, PlaylistEdit::Rename { ref name, .. } if name == "Playlist 1!")
    );
    assert_eq!(
        c.state().sections[&Section::Playlists]
            .data
            .as_ref()
            .unwrap()[0]
            .name,
        "Playlist 1!"
    );
}

#[test]
fn move_reorders_and_sends_the_snapshot() {
    let mut c = editor();
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    c.handle(ui(UiAction::EditPlaylist("spotify:playlist:p1".into())), 0);
    let fx = c.handle(ui(UiAction::MoveTrack { from: 0, to: 2 }), 0);
    assert_eq!(
        edit_of(&fx).1,
        PlaylistEdit::Move {
            playlist_uri: "spotify:playlist:p1".into(),
            from: 0,
            to: 2,
            snapshot_id: Some("s1".into()),
        }
    );
    assert_eq!(
        track_names(&c, "spotify:playlist:p1"),
        ["Song 1", "Song 2", "Song 0"]
    );
    assert!(
        c.handle(ui(UiAction::MoveTrack { from: 0, to: 9 }), 0)
            .is_empty()
    );
}

/// Songs at 1, 2, 4 and 5 on Spotify; 0 and 3 are a podcast and a local file.
fn with_hidden_entries(c: &mut Core) {
    let tracks = [1, 2, 4, 5]
        .map(|p| Track {
            position: Some(p),
            ..track(p)
        })
        .to_vec();
    let collection_uri = "spotify:playlist:p1".into();
    c.handle(
        Input::Library(LibraryUpdate::Tracks {
            collection_uri,
            tracks,
        }),
        0,
    );
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    c.handle(ui(UiAction::EditPlaylist("spotify:playlist:p1".into())), 0);
}

fn positions(c: &Core) -> Vec<(String, u32)> {
    c.state().tracks["spotify:playlist:p1"]
        .data
        .iter()
        .flat_map(|t| t.iter())
        .map(|t| (t.name.clone(), t.position.unwrap()))
        .collect()
}

#[test]
fn a_song_after_hidden_entries_plays_from_its_place_on_spotify() {
    let mut c = editor();
    with_hidden_entries(&mut c);
    let fx = c.handle(
        ui(UiAction::PlayTrack {
            collection_uri: "spotify:playlist:p1".into(),
            index: 2,
        }),
        0,
    );
    assert!(fx.contains(&Effect::Player(PlayerCommand::Load {
        context_uri: "spotify:playlist:p1".into(),
        start_index: Some(4),
        start_uri: None,
        shuffle: false,
    })));
    let playing = c.state().playback.track.clone().unwrap();
    assert_eq!((playing.name.as_str(), playing.position), ("Song 4", None));
}

#[test]
fn moves_and_removals_count_hidden_entries_too() {
    let mut c = editor();
    with_hidden_entries(&mut c);
    let fx = c.handle(ui(UiAction::MoveTrack { from: 0, to: 2 }), 0);
    let PlaylistEdit::Move { from, to, .. } = edit_of(&fx).1 else {
        panic!("not a move");
    };
    assert_eq!((from, to), (1, 4));
    // Spotify's list is now: podcast, 2, local file, 4, 1, 5.
    let named = |list: &[(u32, u32)]| -> Vec<(String, u32)> {
        list.iter()
            .map(|(n, p)| (format!("Song {n}"), *p))
            .collect()
    };
    assert_eq!(positions(&c), named(&[(2, 1), (4, 3), (1, 4), (5, 5)]));
    c.handle(ui(UiAction::MoveTrack { from: 3, to: 1 }), 0);
    // Now: podcast, 2, local file, 5, 4, 1.
    assert_eq!(positions(&c), named(&[(2, 1), (5, 3), (4, 4), (1, 5)]));
    c.handle(ui(UiAction::RemoveTrack(1)), 0);
    assert_eq!(positions(&c), named(&[(2, 1), (4, 3), (1, 4)]));
}

#[test]
fn a_song_missing_from_a_cut_short_liked_list_is_asked_about() {
    let asks = |loaded: u32, playing: u32| {
        let mut c = core();
        with_tracks(&mut c, LIKED_URI, loaded);
        let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(track(playing))), 0);
        fx.iter()
            .any(|e| matches!(e, Effect::Library(LibraryRequest::IsLiked { .. })))
    };
    assert!(!asks(3, 9), "the whole list is loaded, so it isn't liked");
    assert!(asks(500, 900), "there may be more than was loaded");
    assert!(asks(499, 900), "one that can't be used was left out");
    assert!(!asks(500, 9), "it's in what was loaded");
}

#[test]
fn lists_opened_long_ago_are_let_go_and_load_again_on_the_way_back() {
    let mut c = core();
    with_tracks(&mut c, LIKED_URI, 3);
    for i in 0..200 {
        let uri = format!("spotify:album:x{i}");
        c.handle(ui(UiAction::OpenCollection(uri.clone())), 0);
        with_tracks(&mut c, &uri, 3);
    }
    let tracks = &c.state().tracks;
    assert!(tracks.len() <= 32, "{} lists kept", tracks.len());
    assert!(tracks.contains_key(LIKED_URI));
    assert!(tracks.contains_key("spotify:album:x199"));
    assert!(tracks.contains_key("spotify:album:x198"), "one step back");
    let mut asked = 0;
    for _ in 0..199 {
        let fx = c.handle(ui(UiAction::Back), 0);
        let Screen::Detail(uri) = c.state().screen.clone() else {
            continue;
        };
        if fx.iter().any(|e| {
            matches!(e, Effect::Library(LibraryRequest::Tracks { collection_uri }) if *collection_uri == uri)
        }) {
            asked += 1;
        } else {
            assert!(c.state().tracks[&uri].data.is_some(), "{uri} stays empty");
        }
    }
    assert!(asked > 100, "{asked}");
}

#[test]
fn delete_asks_first_then_removes_and_returns_to_playlists() {
    let mut c = editor();
    c.handle(
        ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
        0,
    );
    c.handle(ui(UiAction::EditPlaylist("spotify:playlist:p1".into())), 0);
    c.handle(ui(UiAction::AskDelete), 0);
    assert_eq!(
        c.state().confirm_delete.as_deref(),
        Some("spotify:playlist:p1")
    );
    c.handle(ui(UiAction::CancelDelete), 0);
    assert_eq!(c.state().confirm_delete, None);
    c.handle(ui(UiAction::AskDelete), 0);
    let fx = c.handle(ui(UiAction::ConfirmDelete), 0);
    assert!(matches!(edit_of(&fx).1, PlaylistEdit::Delete { .. }));
    assert_eq!(c.state().screen, Screen::Grid(Section::Playlists));
    assert_eq!(c.state().editing, None);
    let lists = c.state().sections[&Section::Playlists]
        .data
        .clone()
        .unwrap();
    assert!(lists.iter().all(|p| p.uri != "spotify:playlist:p1"));
}

#[test]
fn keys_go_to_the_name_field_not_search_while_it_is_open() {
    let mut c = editor();
    c.handle(ui(UiAction::ShowSection(Section::Search)), 0);
    c.handle(ui(UiAction::OpenPicker("spotify:track:t1".into())), 0);
    c.handle(ui(UiAction::NewPlaylist), 0);
    c.handle(ui(UiAction::KeyPressed("x".into())), 0);
    assert_eq!(c.state().search.query, "");
    assert_eq!(c.state().text_entry.as_ref().unwrap().text, "x");
}

#[test]
fn heart_likes_the_playing_song_and_undoes_on_failure() {
    let mut c = editor();
    with_tracks(&mut c, LIKED_URI, 2);
    // Liked Songs is loaded, so whether song 5 is liked is known without asking.
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(track(5))), 0);
    assert!(
        !fx.iter()
            .any(|e| matches!(e, Effect::Library(LibraryRequest::IsLiked { .. })))
    );
    c.handle(
        Input::Library(LibraryUpdate::Liked {
            track_uri: "spotify:track:t5".into(),
            liked: false,
        }),
        0,
    );
    let fx = c.handle(ui(UiAction::ToggleLike), 0);
    let (id, edit) = edit_of(&fx);
    assert_eq!(
        edit,
        PlaylistEdit::Like {
            track_uri: "spotify:track:t5".into()
        }
    );
    assert!(c.state().liked["spotify:track:t5"]);
    assert_eq!(track_names(&c, LIKED_URI)[0], "Song 5");
    c.handle(
        Input::Library(LibraryUpdate::EditFailed {
            id,
            reason: FailReason::Other,
        }),
        0,
    );
    assert!(!c.state().liked["spotify:track:t5"]);
    assert_eq!(track_names(&c, LIKED_URI), ["Song 0", "Song 1"]);
}

#[test]
fn a_finished_like_reloads_liked_songs() {
    // Liked Songs isn't loaded yet: liking still has to refresh it from Spotify, or the
    // cached (empty) list keeps showing for half an hour.
    let mut c = editor();
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(5))), 0);
    c.handle(
        Input::Library(LibraryUpdate::Liked {
            track_uri: "spotify:track:t5".into(),
            liked: false,
        }),
        0,
    );
    let fx = c.handle(ui(UiAction::ToggleLike), 0);
    let (id, _) = edit_of(&fx);
    let fx = c.handle(
        Input::Library(LibraryUpdate::EditDone {
            id,
            outcome: EditOutcome::Done,
        }),
        0,
    );
    assert!(fx.contains(&Effect::Library(LibraryRequest::ReloadTracks {
        collection_uri: LIKED_URI.into()
    })));
}

#[test]
fn list_view_toggles() {
    let mut c = core();
    assert!(!c.state().list_view);
    c.handle(ui(UiAction::ToggleListView), 0);
    assert!(c.state().list_view);
}

// ---- Settings ----

fn settings_effects(fx: &[Effect]) -> Vec<crate::settings::Settings> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::ApplySettings(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn found(address: &str, name: &str) -> Input {
    Input::Bluetooth(BtUpdate::Found(FoundSpeaker {
        address: address.into(),
        name: name.into(),
        paired: false,
    }))
}

#[test]
fn settings_opens_from_the_rail() {
    let mut c = core();
    c.handle(ui(UiAction::ShowSection(Section::Settings)), 0);
    assert_eq!(c.state().screen, Screen::Settings);
    assert_eq!(c.state().device.device_name, "Ziggy Test");
}

#[test]
fn renaming_the_device_saves_and_restarts() {
    let mut c = core();
    c.handle(ui(UiAction::ShowSection(Section::Settings)), 0);
    c.handle(ui(UiAction::RenameDevice), 0);
    assert_eq!(c.state().text_entry.as_ref().unwrap().text, "Ziggy Test");
    for _ in 0.."Ziggy Test".len() {
        c.handle(ui(UiAction::Backspace), 0);
    }
    c.handle(ui(UiAction::KeyPressed("Kitchen".into())), 0);
    let fx = c.handle(ui(UiAction::KeyboardDone), 0);
    let saved = settings_effects(&fx);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].device_name.as_deref(), Some("Kitchen"));
    assert!(c.state().device.restarting);
}

#[test]
fn unchanged_device_name_is_not_saved() {
    let mut c = core();
    c.handle(ui(UiAction::RenameDevice), 0);
    let fx = c.handle(ui(UiAction::KeyboardDone), 0);
    assert!(settings_effects(&fx).is_empty());
    assert!(!c.state().device.restarting);
}

#[test]
fn scanning_then_connecting_saves_the_speaker() {
    let mut c = core();
    let fx = c.handle(ui(UiAction::FindSpeakers), 0);
    assert_eq!(
        fx,
        vec![Effect::ScanSonos, Effect::Bluetooth(BtCommand::Scan)]
    );
    assert!(c.state().device.scanning);
    // A second tap while scanning does nothing.
    assert!(c.handle(ui(UiAction::FindSpeakers), 0).is_empty());
    c.handle(found("AA", "Boombox"), 0);
    c.handle(found("BB", "Kitchen"), 0);
    c.handle(found("AA", "Boombox 2"), 0);
    assert_eq!(c.state().device.found.len(), 2);
    c.handle(Input::Bluetooth(BtUpdate::ScanFinished), 0);
    assert!(!c.state().device.scanning);

    let fx = c.handle(ui(UiAction::ConnectSpeaker("AA".into())), 0);
    assert_eq!(fx, vec![Effect::Bluetooth(BtCommand::Connect("AA".into()))]);
    let fx = c.handle(Input::Bluetooth(BtUpdate::Connected("AA".into())), 0);
    assert_eq!(
        switched_to(&fx),
        Some(Output::Bluetooth(Speaker {
            address: "AA".into(),
            name: "Boombox 2".into()
        }))
    );
}

#[test]
fn a_failed_connection_names_the_speaker() {
    let mut c = core();
    c.handle(found("AA", "Boombox"), 0);
    c.handle(ui(UiAction::ConnectSpeaker("AA".into())), 0);
    let fx = c.handle(Input::Bluetooth(BtUpdate::ConnectFailed("AA".into())), 0);
    assert!(settings_effects(&fx).is_empty());
    assert_eq!(c.state().device.failed.as_deref(), Some("Boombox"));
    assert_eq!(c.state().device.connecting, None);
}

#[test]
fn forgetting_the_speaker_switches_to_the_jack() {
    let mut cfg = config();
    cfg.speaker = Some(Speaker {
        address: "AA".into(),
        name: "Boombox".into(),
    });
    let mut c = Core::new(cfg, 0).0;
    let fx = c.handle(ui(UiAction::ForgetSpeaker), 0);
    assert_eq!(fx, vec![Effect::Bluetooth(BtCommand::Forget("AA".into()))]);
    let fx = c.handle(Input::Bluetooth(BtUpdate::Forgotten("AA".into())), 0);
    assert_eq!(switched_to(&fx), Some(Output::Jack));
}

#[test]
fn no_bluetooth_means_no_scan() {
    let mut cfg = config();
    cfg.bluetooth = false;
    let mut c = Core::new(cfg, 0).0;
    // Only the Sonos scan: there's no Bluetooth here.
    assert_eq!(
        c.handle(ui(UiAction::FindSpeakers), 0),
        vec![Effect::ScanSonos]
    );
}

// ---- Library saves ----

#[test]
fn liked_songs_in_the_add_sheet_likes_the_song() {
    let mut c = editor();
    with_tracks(&mut c, LIKED_URI, 2);
    c.state.search.results.data = Some(Arc::new(SearchResults {
        tracks: vec![track(9)],
        ..Default::default()
    }));
    c.handle(ui(UiAction::OpenPicker("spotify:track:t9".into())), 0);
    let fx = c.handle(ui(UiAction::PickLiked), 0);
    assert_eq!(
        edit_of(&fx).1,
        PlaylistEdit::Like {
            track_uri: "spotify:track:t9".into()
        }
    );
    assert_eq!(track_names(&c, LIKED_URI)[0], "Song 9");
    assert_eq!(
        c.state().notice,
        Some(Notice::AddedTo("Liked Songs".into()))
    );
    // Already liked: nothing to do.
    c.handle(ui(UiAction::OpenPicker("spotify:track:t0".into())), 0);
    assert!(c.handle(ui(UiAction::PickLiked), 0).is_empty());
    assert_eq!(
        c.state().notice,
        Some(Notice::AlreadyIn("Liked Songs".into()))
    );
}

#[test]
fn the_album_row_in_the_add_sheet_saves_the_songs_album() {
    let mut c = editor();
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(5))), 0);
    c.handle(ui(UiAction::OpenPicker("spotify:track:t5".into())), 0);
    assert_eq!(
        crate::view::build(c.state())
            .picker
            .unwrap()
            .album
            .as_deref(),
        Some("Album")
    );
    let fx = c.handle(ui(UiAction::PickAlbum), 0);
    assert_eq!(
        edit_of(&fx).1,
        PlaylistEdit::SaveAlbum {
            album_uri: "spotify:album:a1".into()
        }
    );
    assert_eq!(c.state().picker, None);
    assert_eq!(c.state().notice, Some(Notice::AddedTo("Albums".into())));
    // Already saved: nothing to do.
    c.handle(ui(UiAction::OpenPicker("spotify:track:t5".into())), 0);
    assert!(c.handle(ui(UiAction::PickAlbum), 0).is_empty());
    assert_eq!(c.state().notice, Some(Notice::AlreadyIn("Albums".into())));
}

#[test]
fn a_sonos_song_gets_its_album_from_spotify_for_the_add_sheet() {
    // Sonos names the song but not its album or artist.
    let mut c = editor();
    let mut song = track(7);
    song.album_uri = None;
    song.artist_uri = None;
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(song)), 0);
    assert!(fx.contains(&Effect::Library(LibraryRequest::TrackDetails {
        track_uri: "spotify:track:t7".into()
    })));
    c.handle(
        Input::Library(LibraryUpdate::TrackDetails(Track {
            album: "Spotify's Album".into(),
            ..track(7)
        })),
        0,
    );
    let playing = c.state().playback.track.clone().unwrap();
    assert_eq!(playing.album_uri.as_deref(), Some("spotify:album:a1"));
    assert_eq!(playing.artist_uri.as_deref(), Some("spotify:artist:r1"));
    assert_eq!(playing.album, "Album", "what Sonos showed stays");
    c.handle(ui(UiAction::OpenPicker("spotify:track:t7".into())), 0);
    assert_eq!(
        crate::view::build(c.state())
            .picker
            .unwrap()
            .album
            .as_deref(),
        Some("Album")
    );
}

#[test]
fn a_song_without_a_spotify_album_has_no_album_row() {
    let mut c = editor();
    let mut song = track(6);
    song.album_uri = None;
    c.handle(Input::Player(PlayerUpdate::TrackChanged(song)), 0);
    c.handle(ui(UiAction::OpenPicker("spotify:track:t6".into())), 0);
    assert_eq!(crate::view::build(c.state()).picker.unwrap().album, None);
}

#[test]
fn opening_an_album_asks_whether_it_is_saved_and_the_heart_saves_it() {
    let mut c = core();
    let album = Collection {
        uri: "spotify:album:x".into(),
        kind: CollectionKind::Album,
        name: "New Album".into(),
        ..Default::default()
    };
    c.state.search.results.data = Some(Arc::new(SearchResults {
        albums: vec![album.clone()],
        ..Default::default()
    }));
    let fx = c.handle(ui(UiAction::OpenCollection(album.uri.clone())), 0);
    assert!(fx.contains(&Effect::Library(LibraryRequest::IsLiked {
        track_uri: album.uri.clone()
    })));
    c.handle(
        Input::Library(LibraryUpdate::Liked {
            track_uri: album.uri.clone(),
            liked: false,
        }),
        0,
    );
    let fx = c.handle(ui(UiAction::ToggleSaveAlbum(album.uri.clone())), 0);
    let (id, edit) = edit_of(&fx);
    assert_eq!(
        edit,
        PlaylistEdit::SaveAlbum {
            album_uri: album.uri.clone()
        }
    );
    let albums = c.state().sections[&Section::Albums].data.clone().unwrap();
    assert_eq!(albums[0], album);
    // Spotify refuses: the album leaves the list again.
    c.handle(
        Input::Library(LibraryUpdate::EditFailed {
            id,
            reason: FailReason::Other,
        }),
        0,
    );
    assert!(!c.state().liked[&album.uri]);
    let albums = c
        .state()
        .sections
        .get(&Section::Albums)
        .and_then(|s| s.data.clone());
    assert!(albums.is_none_or(|a| a.iter().all(|x| x.uri != album.uri)));
}

// ---- Artists ----

#[test]
fn artists_drill_down_to_albums_and_back() {
    let mut c = core();
    c.handle(ui(UiAction::ShowSection(Section::Artists)), 0);
    assert_eq!(c.state().screen, Screen::Grid(Section::Artists));
    let fx = c.handle(ui(UiAction::OpenCollection("spotify:artist:r1".into())), 0);
    assert_eq!(c.state().screen, Screen::Artist("spotify:artist:r1".into()));
    assert!(fx.contains(&Effect::Library(LibraryRequest::ArtistAlbums {
        artist_uri: "spotify:artist:r1".into()
    })));
    c.handle(ui(UiAction::OpenCollection("spotify:album:a1".into())), 0);
    c.handle(ui(UiAction::Back), 0);
    assert_eq!(c.state().screen, Screen::Artist("spotify:artist:r1".into()));
    c.handle(ui(UiAction::Back), 0);
    assert_eq!(c.state().screen, Screen::Grid(Section::Artists));
}

#[test]
fn following_an_artist_adds_it_to_artists() {
    let mut c = core();
    let artist = Collection {
        uri: "spotify:artist:r1".into(),
        kind: CollectionKind::Artist,
        name: "Band".into(),
        ..Default::default()
    };
    c.state.search.results.data = Some(Arc::new(SearchResults {
        artists: vec![artist.clone()],
        ..Default::default()
    }));
    let fx = c.handle(ui(UiAction::ToggleFollow(artist.uri.clone())), 0);
    assert_eq!(
        edit_of(&fx).1,
        PlaylistEdit::Follow {
            artist_uri: artist.uri.clone()
        }
    );
    assert_eq!(
        c.state().sections[&Section::Artists].data.as_ref().unwrap()[0],
        artist
    );
    c.handle(ui(UiAction::ToggleFollow(artist.uri.clone())), 0);
    assert!(
        c.state().sections[&Section::Artists]
            .data
            .as_ref()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_playing_songs_artist_opens_their_page_with_a_name() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(1))), 0);
    c.handle(ui(UiAction::OpenNowPlaying), 0);
    let fx = c.handle(ui(UiAction::OpenPlayingArtist), 0);
    assert_eq!(c.state().screen, Screen::Artist("spotify:artist:r1".into()));
    assert!(fx.contains(&Effect::Library(LibraryRequest::ArtistAlbums {
        artist_uri: "spotify:artist:r1".into()
    })));
    let v = crate::view::build(c.state());
    assert_eq!(v.artist.unwrap().header.title, "Band");
    c.handle(ui(UiAction::Back), 0);
    assert_eq!(c.state().screen, Screen::NowPlaying);
}

#[test]
fn album_artist_opens_the_artist_or_steps_back_to_them() {
    let mut c = core();
    let album = Collection {
        uri: "spotify:album:x".into(),
        kind: CollectionKind::Album,
        name: "Graceland".into(),
        subtitle: "Paul Simon".into(),
        artist_uri: Some("spotify:artist:ps".into()),
        ..Default::default()
    };
    c.handle(
        Input::Library(LibraryUpdate::Section {
            section: Section::Albums,
            items: vec![album.clone()],
        }),
        0,
    );
    // From Albums: opens the artist page, titled with their name.
    c.handle(ui(UiAction::OpenCollection(album.uri.clone())), 0);
    c.handle(ui(UiAction::OpenAlbumArtist(album.uri.clone())), 0);
    assert_eq!(c.state().screen, Screen::Artist("spotify:artist:ps".into()));
    assert_eq!(
        crate::view::build(c.state()).artist.unwrap().header.title,
        "Paul Simon"
    );
    // From that artist page into the album and back up: no second artist page.
    c.handle(ui(UiAction::OpenCollection(album.uri.clone())), 0);
    let depth = c.state().back_stack.len();
    c.handle(ui(UiAction::OpenAlbumArtist(album.uri.clone())), 0);
    assert_eq!(c.state().screen, Screen::Artist("spotify:artist:ps".into()));
    assert_eq!(c.state().back_stack.len(), depth - 1);
}

#[test]
fn an_album_cached_without_its_artist_finds_them_by_name() {
    let mut c = core();
    let album = Collection {
        uri: "spotify:album:old".into(),
        kind: CollectionKind::Album,
        name: "Graceland".into(),
        subtitle: "Paul Simon, Ladysmith".into(),
        ..Default::default()
    };
    c.handle(
        Input::Library(LibraryUpdate::Section {
            section: Section::Albums,
            items: vec![album.clone()],
        }),
        0,
    );
    c.handle(ui(UiAction::OpenCollection(album.uri.clone())), 0);
    let fx = c.handle(ui(UiAction::OpenAlbumArtist(album.uri.clone())), 0);
    assert!(fx.contains(&Effect::Library(LibraryRequest::FindArtist {
        album_uri: album.uri.clone(),
        name: "Paul Simon".into()
    })));
    let artist = Collection {
        uri: "spotify:artist:ps".into(),
        kind: CollectionKind::Artist,
        name: "Paul Simon".into(),
        ..Default::default()
    };
    c.handle(
        Input::Library(LibraryUpdate::ArtistFound {
            album_uri: album.uri.clone(),
            artist,
        }),
        0,
    );
    assert_eq!(c.state().screen, Screen::Artist("spotify:artist:ps".into()));
    let albums = c.state().sections[&Section::Albums].data.clone().unwrap();
    assert_eq!(albums[0].artist_uri.as_deref(), Some("spotify:artist:ps"));
}

// ---- Sleep timer ----

fn playing_at(volume: u8) -> Core {
    let mut c = core();
    c.handle(ui(UiAction::SetVolume { percent: volume }), 0);
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(1))), 0);
    c.handle(Input::Player(PlayerUpdate::Playing { position_ms: 0 }), 0);
    c
}

#[test]
fn sleep_timer_fades_then_pauses_and_restores_volume() {
    let mut c = playing_at(60);
    // The moon starts it straight away, for the default 30 minutes.
    c.handle(ui(UiAction::TapSleepTimer), 0);
    let ends = 30 * 60_000;
    assert_eq!(c.state().sleep_ends_ms, Some(ends));
    assert_eq!(crate::view::build(c.state()).now.sleep_left, "30 min");
    let player = |fx: Vec<Effect>| -> Vec<Effect> {
        fx.into_iter()
            .filter(|e| matches!(e, Effect::Player(_)))
            .collect()
    };
    // Halfway through the fade the volume is about half.
    assert!(!c.wants_search_tick());
    c.handle(Input::Tick, ends - 5_500);
    assert!(c.wants_search_tick(), "fast ticks for a smooth fade");
    let fx = player(c.handle(Input::SearchTick, ends - 2_500));
    assert_eq!(
        fx,
        vec![Effect::Player(PlayerCommand::SetVolume { percent: 30 })]
    );
    // At the end: pause, then the original volume comes back for next time.
    let fx = player(c.handle(Input::Tick, ends));
    assert_eq!(
        fx,
        vec![
            Effect::Player(PlayerCommand::Pause),
            Effect::Player(PlayerCommand::SetVolume { percent: 60 }),
        ]
    );
    assert_eq!(c.state().playback.status, PlayStatus::Paused);
    assert_eq!(c.state().playback.volume, 60);
    assert_eq!(c.state().sleep_ends_ms, None);
}

#[test]
fn tapping_the_moon_while_running_turns_it_off_and_restores_volume() {
    let mut c = playing_at(60);
    c.handle(ui(UiAction::SetSleepTimer(Some(30))), 0);
    c.handle(Input::Tick, 30 * 60_000 - 3_000);
    let fx = c.handle(ui(UiAction::TapSleepTimer), 30 * 60_000 - 2_000);

    assert!(fx.contains(&Effect::Player(PlayerCommand::SetVolume { percent: 60 })));
    assert_eq!(c.state().sleep_ends_ms, None);
}

#[test]
fn during_a_sleep_timer_the_screen_dims_in_seconds_then_goes_dark_after_a_minute() {
    let mut c = playing_at(60);
    c.handle(ui(UiAction::SetSleepTimer(Some(60))), 10_000);
    c.handle(Input::Tick, 12_000);
    assert_eq!(c.state().display, DisplayMode::Active);
    c.handle(Input::Tick, 13_000);
    assert_eq!(c.state().display, DisplayMode::Dim);
    // A new song doesn't light it up again.
    c.handle(
        Input::Player(PlayerUpdate::Playing { position_ms: 0 }),
        14_000,
    );
    assert_eq!(c.state().display, DisplayMode::Dim);
    c.handle(Input::Tick, 70_000);
    assert_eq!(c.state().display, DisplayMode::Off);
    // A touch wakes it, and the cycle starts again.
    c.handle(ui(UiAction::Touch), 80_000);
    assert_eq!(c.state().display, DisplayMode::Active);
    c.handle(Input::Tick, 83_000);
    assert_eq!(c.state().display, DisplayMode::Dim);
}

#[test]
fn the_sleep_length_comes_from_settings_and_saves_without_a_restart() {
    let mut c = playing_at(60);
    let fx = c.handle(ui(UiAction::SetSleepLength(60)), 0);
    assert!(matches!(&fx[..], [Effect::SaveSettings(s)] if s.sleep_minutes == Some(60)));
    assert!(!c.state().device.restarting);
    c.handle(ui(UiAction::TapSleepTimer), 1_000);
    assert_eq!(c.state().sleep_ends_ms, Some(1_000 + 60 * 60_000));
    c.handle(ui(UiAction::TapSleepTimer), 2_000);
    assert_eq!(c.state().sleep_ends_ms, None);
}

#[test]
fn settings_show_the_temperature_when_there_is_one() {
    let mut c = core();
    assert_eq!(crate::view::build(c.state()).settings.temperature, "");
    c.handle(Input::Temperature(Some(52)), 0);
    let v = crate::view::build(c.state()).settings;
    assert_eq!(v.temperature, "52°C");
    assert!(!v.temperature_hot);
    c.handle(Input::Temperature(Some(71)), 0);
    assert!(crate::view::build(c.state()).settings.temperature_hot);
    c.handle(Input::Temperature(None), 0);
    assert_eq!(crate::view::build(c.state()).settings.temperature, "");
}

#[test]
fn three_songs_failing_quickly_pauses_instead_of_skipping_on() {
    let mut c = playing_at(60);
    let fail = Input::Player(PlayerUpdate::Unavailable);
    assert!(c.handle(fail.clone(), 1_000).is_empty());
    assert_eq!(
        banner(&c).as_deref(),
        Some("That song can't play, skipping")
    );
    assert!(c.handle(fail.clone(), 2_000).is_empty());
    let fx = c.handle(fail.clone(), 3_000);
    assert!(fx.contains(&Effect::Player(PlayerCommand::Pause)), "{fx:?}");
    assert!(banner(&c).unwrap().contains("Ziggy stopped"));
    // Failures spread out (a bad song now and then) don't stop the music.
    let mut c = playing_at(60);
    for t in [0, 40_000, 80_000, 120_000] {
        assert!(c.handle(fail.clone(), t).is_empty());
    }
}

#[test]
fn turn_off_pauses_then_shuts_down_once() {
    let mut c = playing_at(60);
    let fx = c.handle(ui(UiAction::PowerOff), 0);
    assert_eq!(fx, [Effect::Player(PlayerCommand::Pause), Effect::PowerOff]);
    assert!(crate::view::build(c.state()).settings.powering_off);
    assert!(c.handle(ui(UiAction::PowerOff), 10).is_empty(), "only once");
}

#[test]
fn settings_show_the_wifi_and_flag_a_weak_signal() {
    let mut c = core();
    assert_eq!(crate::view::build(c.state()).settings.wifi, "");
    let connected = |signal| {
        Input::Wifi(Some(crate::app::WifiStatus::Connected {
            network: "46Brewer".into(),
            band: "5 GHz".into(),
            signal,
        }))
    };
    c.handle(connected(66), 0);
    let v = crate::view::build(c.state()).settings;
    assert_eq!(v.wifi, "Wi-Fi 46Brewer · 5 GHz · 66%");
    assert!(!v.wifi_weak);
    c.handle(connected(30), 0);
    assert!(crate::view::build(c.state()).settings.wifi_weak);
    c.handle(Input::Wifi(Some(crate::app::WifiStatus::Disconnected)), 0);
    let v = crate::view::build(c.state()).settings;
    assert_eq!(v.wifi, "No Wi-Fi");
    assert!(v.wifi_weak);
}

#[test]
fn picking_a_colour_scheme_saves_without_a_restart() {
    let mut c = core();
    let fx = c.handle(ui(UiAction::SetTheme(1)), 0);
    assert!(matches!(&fx[..], [Effect::SaveSettings(s)] if s.theme == Some(1)));
    assert!(!c.state().device.restarting);
    assert_eq!(crate::view::build(c.state()).theme, 1);
    c.handle(ui(UiAction::SetTheme(9)), 0);
    assert_eq!(crate::view::build(c.state()).theme, 4);
}

// ---- Play history ----

fn history_effects(fx: &[Effect]) -> Vec<HistoryCommand> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::History(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_song_announced_again_is_one_play_unless_it_ended_and_started_over() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(0))), 0);
    c.handle(Input::Player(PlayerUpdate::Playing { position_ms: 0 }), 0);
    // Paused half a minute in, Soloist sends the song again.
    c.handle(
        Input::Player(PlayerUpdate::Position {
            position_ms: 30_000,
        }),
        30_000,
    );
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(track(0))), 30_000);
    assert!(
        history_effects(&fx)
            .iter()
            .all(|h| !matches!(h, HistoryCommand::Start(_)))
    );
    // On repeat, the song reaches its end and starts again: another play.
    c.handle(
        Input::Player(PlayerUpdate::Position {
            position_ms: 179_000,
        }),
        179_000,
    );
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(track(0))), 180_000);
    assert!(
        history_effects(&fx)
            .iter()
            .any(|h| matches!(h, HistoryCommand::Start(_)))
    );
}

#[test]
fn a_song_announced_without_its_details_shows_them_when_they_come() {
    let mut c = core();
    c.handle(Input::Player(PlayerUpdate::TrackChanged(track(0))), 0);
    let blank = |n| Track {
        name: String::new(),
        artists: String::new(),
        album: String::new(),
        ..track(n)
    };
    // A new song without a name isn't kept in the history yet.
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(blank(1))), 1_000);
    assert!(history_effects(&fx).is_empty());
    assert_eq!(c.state().playback.track.as_ref().unwrap().name, "");
    c.handle(
        Input::Player(PlayerUpdate::Position { position_ms: 2_000 }),
        3_000,
    );
    // Its details arrive: shown, logged once, and the clock doesn't jump back.
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(track(1))), 3_000);
    assert!(
        matches!(&history_effects(&fx)[..], [HistoryCommand::Start(r)] if r.track.name == "Song 1")
    );
    assert_eq!(c.state().playback.track.as_ref().unwrap().name, "Song 1");
    assert_eq!(c.state().playback.position_ms, 2_000);
    // The same song sent blank again keeps what's shown.
    c.handle(Input::Player(PlayerUpdate::TrackChanged(blank(1))), 4_000);
    assert_eq!(c.state().playback.track.as_ref().unwrap().name, "Song 1");
}

#[test]
fn each_song_is_logged_with_where_it_played_from_and_how_long() {
    let mut c = core();
    with_tracks(&mut c, "spotify:album:a1", 3);
    c.handle(
        ui(UiAction::PlayCollection {
            uri: "spotify:album:a1".into(),
            shuffle: false,
        }),
        0,
    );
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(track(0))), 0);
    let logged = history_effects(&fx);
    assert!(matches!(&logged[..], [HistoryCommand::Start(r)]
        if r.track.uri == "spotify:track:t0" && r.context_uri.as_deref() == Some("spotify:album:a1")));
    // The same song announced again while loading is still one play.
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(track(0))), 100);
    assert!(history_effects(&fx).is_empty());

    c.handle(
        Input::Player(PlayerUpdate::Playing { position_ms: 0 }),
        1_000,
    );
    // Listening time is saved every 10 seconds of actual play.
    let fx = c.handle(Input::Tick, 11_000);
    assert_eq!(history_effects(&fx), [HistoryCommand::Listened(10_000)]);
    // Paused time doesn't count.
    let fx = c.handle(
        Input::Player(PlayerUpdate::Paused {
            position_ms: 12_000,
        }),
        13_000,
    );
    assert_eq!(history_effects(&fx), [HistoryCommand::Listened(12_000)]);
    c.handle(Input::Tick, 60_000);
    c.handle(
        Input::Player(PlayerUpdate::Playing {
            position_ms: 12_000,
        }),
        60_000,
    );
    // The next song closes the first one's time and starts its own row.
    let fx = c.handle(Input::Player(PlayerUpdate::TrackChanged(track(1))), 65_000);
    let logged = history_effects(&fx);
    assert_eq!(logged[0], HistoryCommand::Listened(17_000));
    assert!(matches!(&logged[1], HistoryCommand::Start(r) if r.track.uri == "spotify:track:t1"));
}

fn play(n: u32, context: Option<&str>, name: &str) -> PlayRecord {
    PlayRecord {
        track: track(n),
        context_uri: context.map(str::to_string),
        context_name: name.into(),
        context_image: None,
        played_at: 1_000,
        listened_ms: 60_000,
    }
}

#[test]
fn recent_comes_from_history_grouped_by_where_songs_played_from() {
    let mut c = core();
    c.handle(
        Input::HistoryRecent(vec![
            play(3, Some("spotify:playlist:p1"), "Road"),
            play(2, Some("spotify:playlist:p1"), "Road"),
            play(1, Some(LIKED_URI), ""),
            play(0, None, ""),
        ]),
        0,
    );
    let recent = c.state().sections[&Section::Recent].data.clone().unwrap();
    let names: Vec<&str> = recent.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Road", "Liked Songs", "Album"]);
    assert_eq!(recent[2].uri, "spotify:album:a1");
}

#[test]
fn a_new_device_borrows_spotifys_recent_list_once() {
    let mut c = core();
    let fx = c.handle(Input::HistoryRecent(vec![]), 0);
    assert!(fx.contains(&Effect::Library(LibraryRequest::Section(Section::Recent))));
    let fx = c.handle(Input::HistoryRecent(vec![]), 0);
    assert!(fx.is_empty());
}

#[test]
fn a_recent_song_plays_from_where_it_was_heard() {
    let mut c = core();
    c.handle(
        Input::HistoryRecent(vec![play(4, Some("spotify:playlist:p1"), "Road")]),
        0,
    );
    c.handle(ui(UiAction::SetRecentSongs(true)), 0);
    assert!(c.state().recent_songs);
    let fx = c.handle(ui(UiAction::PlayRecentSong(0)), 0);
    assert!(fx.contains(&Effect::Player(PlayerCommand::Load {
        context_uri: "spotify:playlist:p1".into(),
        start_index: None,
        start_uri: Some("spotify:track:t4".into()),
        shuffle: false,
    })));
}

// ---- Sonos ----

fn kitchen() -> crate::settings::SonosRoom {
    crate::settings::SonosRoom {
        uuid: "RINCON_K".into(),
        name: "Kitchen".into(),
    }
}

#[test]
fn find_speakers_also_scans_for_sonos_rooms_on_any_device() {
    let mut cfg = config();
    cfg.bluetooth = false;
    let mut c = Core::new(cfg, 0).0;
    let fx = c.handle(ui(UiAction::FindSpeakers), 0);
    assert_eq!(fx, vec![Effect::ScanSonos]);
    assert!(crate::view::build(c.state()).settings.scanning);
    c.handle(Input::SonosRooms(vec![kitchen()]), 0);
    let v = crate::view::build(c.state());
    assert!(!v.settings.scanning);
    assert_eq!(v.settings.sonos_rooms[0].name, "Kitchen");
}

#[test]
fn choosing_a_room_saves_it_and_switches_without_a_restart() {
    let mut c = core();
    c.handle(Input::SonosRooms(vec![kitchen()]), 0);
    let fx = c.handle(ui(UiAction::ChooseSonos("RINCON_K".into())), 0);
    assert_eq!(switched_to(&fx), Some(Output::Sonos(kitchen())));
    assert!(settings_effects(&fx).is_empty());
    assert!(!c.state().device.restarting);
    let v = crate::view::build(c.state());
    assert_eq!(v.settings.output, "Sonos: Kitchen");
}

/// The output a switch goes to.
fn switched_to(fx: &[Effect]) -> Option<Output> {
    fx.iter().find_map(|e| match e {
        Effect::SwitchOutput { settings, .. } => settings.output.clone(),
        _ => None,
    })
}

pub(crate) fn boombox() -> Speaker {
    Speaker {
        address: "AA".into(),
        name: "Boombox".into(),
    }
}

/// Playing the second song of a playlist.
fn playing() -> Core {
    let mut c = core();
    with_tracks(&mut c, "spotify:playlist:p1", 3);
    c.handle(
        ui(UiAction::PlayTrack {
            collection_uri: "spotify:playlist:p1".into(),
            index: 1,
        }),
        0,
    );
    c.handle(
        Input::Player(PlayerUpdate::Playing { position_ms: 9_000 }),
        0,
    );
    c.handle(found("AA", "Boombox"), 0);
    c.handle(Input::SonosRooms(vec![kitchen()]), 0);
    c
}

fn loads(fx: &[Effect]) -> Vec<(String, Option<String>)> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Player(PlayerCommand::Load {
                context_uri,
                start_uri,
                ..
            }) => Some((context_uri.clone(), start_uri.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn music_carries_on_at_the_same_song_on_the_new_speaker() {
    let mut c = playing();
    let song = c.state().playback.track.clone().unwrap().uri;
    let fx = c.handle(Input::Bluetooth(BtUpdate::Connected("AA".into())), 0);
    assert_eq!(switched_to(&fx), Some(Output::Bluetooth(boombox())));
    assert_eq!(c.state().device.speaker, Some(boombox()));
    assert_eq!(c.state().playback.status, PlayStatus::Loading);
    // The old player's last words don't count.
    c.handle(
        Input::Player(PlayerUpdate::Playing { position_ms: 9_500 }),
        0,
    );
    assert_eq!(c.state().playback.status, PlayStatus::Loading);
    let fx = c.handle(Input::Player(PlayerUpdate::Connected), 0);
    assert_eq!(loads(&fx), [("spotify:playlist:p1".into(), Some(song))]);
    c.handle(Input::Player(PlayerUpdate::Playing { position_ms: 0 }), 0);
    assert_eq!(c.state().playback.status, PlayStatus::Playing);
}

#[test]
fn a_song_from_outside_the_list_carries_on_in_its_album() {
    let mut c = playing();
    // Someone picked something else for this player in a Spotify app.
    let mut other = track(9);
    other.uri = "spotify:track:other".into();
    other.album_uri = Some("spotify:album:other".into());
    c.handle(Input::Player(PlayerUpdate::TrackChanged(other)), 0);
    c.handle(Input::Bluetooth(BtUpdate::Connected("AA".into())), 0);
    let fx = c.handle(Input::Player(PlayerUpdate::Connected), 0);
    assert_eq!(
        loads(&fx),
        [(
            "spotify:album:other".into(),
            Some("spotify:track:other".into())
        )]
    );
}

#[test]
fn paused_music_stays_paused_and_play_loads_it_again() {
    let mut c = playing();
    c.handle(ui(UiAction::TogglePlay), 0);
    c.handle(Input::Bluetooth(BtUpdate::Connected("AA".into())), 0);
    let fx = c.handle(Input::Player(PlayerUpdate::Connected), 0);
    assert!(loads(&fx).is_empty());
    assert_eq!(c.state().playback.status, PlayStatus::Paused);
    // The new player has nothing loaded, so a bare Play would do nothing.
    let fx = c.handle(ui(UiAction::TogglePlay), 0);
    assert_eq!(loads(&fx).len(), 1);
    assert_eq!(c.state().playback.status, PlayStatus::Loading);
}

#[test]
fn leaving_a_sonos_room_stops_it_and_puts_the_volume_back() {
    let mut c = playing();
    let fx = c.handle(ui(UiAction::ChooseSonos("RINCON_K".into())), 0);
    assert!(!fx.contains(&Effect::Player(PlayerCommand::Pause)));
    c.handle(Input::Player(PlayerUpdate::Connected), 0);
    c.handle(Input::Player(PlayerUpdate::Playing { position_ms: 0 }), 0);
    c.handle(Input::Player(PlayerUpdate::Volume { percent: 12 }), 0);
    let fx = c.handle(ui(UiAction::UseJack), 0);
    let pause = fx
        .iter()
        .position(|e| *e == Effect::Player(PlayerCommand::Pause))
        .expect("the room stops");
    let switch = fx
        .iter()
        .position(|e| matches!(e, Effect::SwitchOutput { volume: 50, .. }))
        .expect("back to this player's own volume");
    assert!(pause < switch);
    assert_eq!(c.state().playback.volume, 50);
}

#[test]
fn music_from_the_card_plays_on_through_a_switch() {
    let mut c = core();
    c.handle(found("AA", "Boombox"), 0);
    c.handle(Input::SonosRooms(vec![kitchen()]), 0);
    c.handle(ui(UiAction::PlayArtist("local:album:x".into())), 0);
    c.handle(Input::Player(PlayerUpdate::Playing { position_ms: 0 }), 0);
    let fx = c.handle(Input::Bluetooth(BtUpdate::Connected("AA".into())), 0);
    assert!(switched_to(&fx).is_some());
    c.handle(
        Input::Player(PlayerUpdate::Position { position_ms: 4_000 }),
        0,
    );
    assert_eq!(c.state().playback.status, PlayStatus::Playing);
    assert_eq!(c.state().playback.position_ms, 4_000);
    // A Sonos room can't play the card.
    let fx = c.handle(ui(UiAction::ChooseSonos("RINCON_K".into())), 0);
    assert!(fx.contains(&Effect::Player(PlayerCommand::Pause)));
    assert_eq!(c.state().playback.status, PlayStatus::Paused);
}

#[test]
fn airplay_is_off_while_a_sonos_room_plays() {
    let mut cfg = config();
    cfg.airplay = true;
    cfg.saved.airplay = Some(true);
    let mut c = Core::new(cfg, 0).0;
    c.handle(Input::SonosRooms(vec![kitchen()]), 0);
    let fx = c.handle(ui(UiAction::ChooseSonos("RINCON_K".into())), 0);
    assert!(fx.contains(&Effect::AirPlay(AirPlayCommand::Enable(false))));
    assert!(!c.state().airplay.available);
    assert_eq!(c.state().device.saved.airplay, Some(true), "still wanted");
    let fx = c.handle(ui(UiAction::UseJack), 0);
    assert!(fx.contains(&Effect::AirPlay(AirPlayCommand::Enable(true))));
    assert!(c.state().airplay.available && c.state().airplay.enabled);
}

#[test]
fn a_late_report_about_the_old_speaker_is_ignored() {
    let mut cfg = config();
    cfg.speaker = Some(boombox());
    let mut c = Core::new(cfg, 0).0;
    c.handle(Input::Speaker { connected: false }, 0);
    assert!(!c.state().speaker_connected);
    c.handle(ui(UiAction::UseJack), 0);
    assert!(c.state().speaker_connected);
    c.handle(Input::Speaker { connected: false }, 0);
    assert!(c.state().speaker_connected, "the jack is always there");
}

#[test]
fn playing_on_sonos_shows_the_room_and_can_switch_back() {
    let mut cfg = config();
    cfg.saved.output = Some(Output::Sonos(kitchen()));
    let mut c = Core::new(cfg, 0).0;
    c.handle(Input::SonosRooms(vec![kitchen()]), 0);
    let v = crate::view::build(c.state());
    assert_eq!(v.settings.output, "Sonos: Kitchen");
    assert!(v.settings.on_sonos);
    assert_eq!(v.settings.sonos_rooms[0].status, "In use");
    let fx = c.handle(ui(UiAction::UseJack), 0);
    assert_eq!(switched_to(&fx), Some(Output::Jack));
}

#[test]
fn an_empty_playlist_can_be_made_from_playlists() {
    let mut c = editor();
    c.handle(ui(UiAction::NewEmptyPlaylist), 0);
    for key in ["G", "y", "m"] {
        c.handle(ui(UiAction::KeyPressed(key.into())), 0);
    }
    let fx = c.handle(ui(UiAction::KeyboardDone), 0);
    assert_eq!(
        edit_of(&fx).1,
        PlaylistEdit::Create {
            name: "Gym".into(),
            track_uri: None
        }
    );
    let placeholder = c.state().sections[&Section::Playlists]
        .data
        .as_ref()
        .unwrap()[0]
        .clone();
    assert_eq!(placeholder.name, "Gym");
    assert!(track_names(&c, &placeholder.uri).is_empty());
    assert_eq!(c.state().notice, Some(Notice::Created("Gym".into())));
}

// ---- Audiobooks ----

fn books_library() -> crate::audiobooks::types::BooksLibrary {
    use crate::audiobooks::types::{BookProgress, BookSummary, BooksLibrary};
    let book = |id: &str, title: &str, author: &str| BookSummary {
        id: id.into(),
        title: title.into(),
        author: author.into(),
        duration_secs: 7_200.0,
        ..Default::default()
    };
    BooksLibrary {
        books: vec![
            book("b1", "The Hobbit", "Tolkien"),
            book("b2", "Matilda", "Roald Dahl"),
        ],
        progress: [(
            "b2".to_string(),
            BookProgress {
                current_secs: 3_600.0,
                progress: 0.5,
                finished: false,
            },
        )]
        .into_iter()
        .collect(),
        continue_ids: vec!["b2".into()],
    }
}

fn books_core() -> Core {
    let mut cfg = config();
    cfg.books_config_url = Some("http://nas.local:13378".into());
    cfg.books_user = Some("sam".into());
    Core::new(cfg, 0).0
}

#[test]
fn a_config_file_address_turns_books_on_and_opening_books_loads_them() {
    let mut c = books_core();
    assert!(c.state().books.enabled);
    assert!(crate::view::build(c.state()).books_enabled);
    let fx = c.handle(ui(UiAction::ShowSection(Section::Books)), 0);
    assert_eq!(fx, vec![Effect::Books(BooksRequest::Load)]);
    assert_eq!(c.state().screen, Screen::Books);
}

#[test]
fn signing_in_asks_for_username_then_a_hidden_password() {
    let mut cfg = config();
    cfg.books_config_url = Some("http://nas.local:13378".into());
    let mut c = Core::new(cfg, 0).0;
    c.handle(ui(UiAction::BooksSignIn), 0);
    c.handle(ui(UiAction::KeyPressed("sam".into())), 0);
    c.handle(ui(UiAction::KeyboardDone), 0);
    for key in ["p", "w", " ", "1"] {
        c.handle(ui(UiAction::KeyPressed(key.into())), 0);
    }
    let v = crate::view::build(c.state());
    let entry = v.text_entry.unwrap();
    assert_eq!(entry.title, "Password for sam");
    assert_eq!(entry.text, "••••");
    let fx = c.handle(ui(UiAction::KeyboardDone), 0);
    assert_eq!(
        fx,
        vec![Effect::Books(BooksRequest::SignIn {
            url: "http://nas.local:13378".into(),
            username: "sam".into(),
            password: "pw 1".into(),
        })]
    );
    assert!(c.state().books.signing_in);
    let fx = c.handle(
        Input::Books(BooksUpdate::SignedIn {
            username: "sam".into(),
        }),
        0,
    );
    assert_eq!(fx, vec![Effect::Books(BooksRequest::Load)]);
}

#[test]
fn the_books_screen_lists_continue_listening_then_filters_as_you_type() {
    let mut c = books_core();
    c.handle(ui(UiAction::ShowSection(Section::Books)), 0);
    c.handle(Input::Books(BooksUpdate::Library(books_library())), 0);
    let titles = |c: &Core| -> Vec<String> {
        crate::view::build(c.state())
            .books
            .rows
            .into_iter()
            .map(|r| r.title)
            .collect()
    };
    assert_eq!(
        titles(&c),
        [
            "Continue listening",
            "Matilda",
            "All books",
            "The Hobbit",
            "Matilda"
        ]
    );
    let v = crate::view::build(c.state());
    assert_eq!(v.books.rows[1].subtitle, "Roald Dahl · 1 h left");
    c.handle(ui(UiAction::OpenKeyboard), 0);
    assert!(c.state().keyboard_open);
    c.handle(ui(UiAction::KeyPressed("tolk".into())), 0);
    assert_eq!(titles(&c), ["The Hobbit"]);
}

#[test]
fn opening_a_book_loads_its_page() {
    use crate::audiobooks::types::{BookDetail, Chapter};
    let mut c = books_core();
    c.handle(Input::Books(BooksUpdate::Library(books_library())), 0);
    let fx = c.handle(ui(UiAction::OpenBook("b2".into())), 0);
    assert_eq!(fx, vec![Effect::Books(BooksRequest::Detail("b2".into()))]);
    c.handle(
        Input::Books(BooksUpdate::Detail {
            id: "b2".into(),
            detail: BookDetail {
                summary: books_library().books[1].clone(),
                description: String::new(),
                chapters: vec![Chapter {
                    title: "One".into(),
                    start_secs: 3_725.0,
                    end_secs: 4_000.0,
                }],
            },
            progress: None,
        }),
        0,
    );
    let book = crate::view::build(c.state()).book.unwrap();
    assert_eq!(book.title, "Matilda");
    assert_eq!(book.info, "2 h · 1 h left");
    assert_eq!(book.chapters, [("One".to_string(), "1:02:05".to_string())]);
}

// ---- Voice ----

fn voice(update: VoiceUpdate) -> Input {
    Input::Voice(update)
}

fn volumes(fx: &[Effect]) -> Vec<u8> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Player(PlayerCommand::SetVolume { percent }) => Some(*percent),
            _ => None,
        })
        .collect()
}

fn banner(c: &Core) -> Option<String> {
    crate::view::build(c.state()).banner
}

#[test]
fn the_wake_word_lowers_the_music_and_passes_the_library_to_gemini() {
    let mut c = playing_at(60);
    c.handle(
        Input::Library(LibraryUpdate::Section {
            section: Section::Playlists,
            items: vec![playlist(1)],
        }),
        0,
    );
    let fx = c.handle(voice(VoiceUpdate::Woke), 1_000);
    assert_eq!(volumes(&fx), [15]);
    assert_eq!(c.state().voice.phase, VoicePhase::Listening);
    let Some(Effect::VoiceContext(context)) =
        fx.iter().find(|e| matches!(e, Effect::VoiceContext(_)))
    else {
        panic!("no context in {fx:?}")
    };
    assert_eq!(
        context.volume, 60,
        "Gemini hears the real volume, not the lowered one"
    );
    assert_eq!(context.now_playing.as_deref(), Some("Song 1 by Band"));
    assert_eq!(context.items[0].uri, "spotify:playlist:p1");
    assert_eq!(context.items[0].kind, "playlist");
    c.handle(voice(VoiceUpdate::Thinking), 2_000);
    assert_eq!(c.state().voice.phase, VoicePhase::Thinking);
    // Not understood: the music comes back.
    let fx = c.handle(voice(VoiceUpdate::NotUnderstood), 3_000);
    assert_eq!(volumes(&fx), [60]);
    assert_eq!(c.state().voice.phase, VoicePhase::Idle);
    assert_eq!(banner(&c).as_deref(), Some("Didn't catch that"));
    assert!(
        crate::view::build(c.state()).banner_at_bottom,
        "voice replies show at the bottom"
    );
}

#[test]
fn a_voice_request_plays_something_from_the_library() {
    let mut c = playing_at(60);
    c.handle(
        Input::Library(LibraryUpdate::Section {
            section: Section::Playlists,
            items: vec![playlist(1), playlist(2)],
        }),
        0,
    );
    c.handle(voice(VoiceUpdate::Woke), 0);
    let fx = c.handle(
        voice(VoiceUpdate::Command(VoiceCommand::Play(
            "spotify:playlist:p2".into(),
        ))),
        0,
    );
    assert_eq!(volumes(&fx), [60]);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Player(PlayerCommand::Load { context_uri, .. }) if context_uri == "spotify:playlist:p2"
    )));
    assert_eq!(banner(&c).as_deref(), Some("Playing Playlist 2"));
}

#[test]
fn something_gemini_made_up_is_never_played() {
    let mut c = playing_at(60);
    c.handle(voice(VoiceUpdate::Woke), 0);
    let fx = c.handle(
        voice(VoiceUpdate::Command(VoiceCommand::Play(
            "spotify:album:imaginary".into(),
        ))),
        0,
    );
    assert!(
        !fx.iter()
            .any(|e| matches!(e, Effect::Player(PlayerCommand::Load { .. })))
    );
    assert_eq!(volumes(&fx), [60]);
    assert_eq!(banner(&c).as_deref(), Some("Didn't catch that"));
}

#[test]
fn a_voice_search_plays_the_first_result_of_its_kind() {
    let mut c = playing_at(60);
    c.handle(voice(VoiceUpdate::Woke), 0);
    let fx = c.handle(
        voice(VoiceUpdate::Command(VoiceCommand::Search {
            query: "The Paul Simon Songbook".into(),
            kind: SearchKind::Album,
        })),
        0,
    );
    assert!(fx.contains(&Effect::Library(LibraryRequest::Search(
        "The Paul Simon Songbook".into()
    ))));
    assert_eq!(
        banner(&c).as_deref(),
        Some("Looking for The Paul Simon Songbook")
    );
    // The search screen's own timer doesn't search again.
    assert!(c.handle(Input::SearchTick, 5_000).is_empty());
    let album = Collection {
        uri: "spotify:album:songbook".into(),
        kind: CollectionKind::Album,
        name: "The Paul Simon Songbook".into(),
        subtitle: "Paul Simon".into(),
        ..Default::default()
    };
    let fx = c.handle(
        Input::Library(LibraryUpdate::SearchResults {
            query: "The Paul Simon Songbook".into(),
            results: SearchResults {
                tracks: vec![track(1)],
                albums: vec![album],
                ..Default::default()
            },
        }),
        6_000,
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Player(PlayerCommand::Load { context_uri, .. }) if context_uri == "spotify:album:songbook"
    )));
    assert_eq!(
        banner(&c).as_deref(),
        Some("Playing The Paul Simon Songbook by Paul Simon")
    );
    assert_eq!(c.state().voice.pending_search, None);
}

#[test]
fn louder_and_quieter_start_from_the_volume_before_listening() {
    let mut c = playing_at(60);
    c.handle(voice(VoiceUpdate::Woke), 0);
    let fx = c.handle(voice(VoiceUpdate::Command(VoiceCommand::Louder)), 0);
    assert_eq!(volumes(&fx), [75]);
    c.handle(voice(VoiceUpdate::Woke), 0);
    let fx = c.handle(voice(VoiceUpdate::Command(VoiceCommand::Quieter)), 0);
    assert_eq!(volumes(&fx), [60]);
}

#[test]
fn pause_and_resume_only_change_what_needs_changing() {
    let mut c = playing_at(60);
    c.handle(voice(VoiceUpdate::Woke), 0);
    let fx = c.handle(voice(VoiceUpdate::Command(VoiceCommand::Resume)), 0);
    assert!(!fx.contains(&Effect::Player(PlayerCommand::Pause)));
    assert!(!fx.contains(&Effect::Player(PlayerCommand::Play)));
    c.handle(voice(VoiceUpdate::Woke), 0);
    let fx = c.handle(voice(VoiceUpdate::Command(VoiceCommand::Pause)), 0);
    assert!(fx.contains(&Effect::Player(PlayerCommand::Pause)));
}

#[test]
fn a_lost_reply_still_brings_the_music_back() {
    let mut c = playing_at(60);
    c.handle(voice(VoiceUpdate::Woke), 0);
    c.handle(voice(VoiceUpdate::Thinking), 1_000);
    assert!(volumes(&c.handle(Input::Tick, 10_000)).is_empty());
    let fx = c.handle(Input::Tick, 21_000);
    assert_eq!(volumes(&fx), [60]);
    assert_eq!(c.state().voice.phase, VoicePhase::Idle);
}

#[test]
fn paused_music_is_not_lowered_or_raised() {
    let mut c = playing_at(60);
    c.handle(ui(UiAction::TogglePlay), 0);
    let fx = c.handle(voice(VoiceUpdate::Woke), 0);
    assert!(volumes(&fx).is_empty());
    let fx = c.handle(
        voice(VoiceUpdate::Failed("No internet right now".into())),
        0,
    );
    assert!(volumes(&fx).is_empty());
    assert_eq!(banner(&c).as_deref(), Some("No internet right now"));
}

#[test]
fn the_microphone_button_starts_listening_once() {
    let mut c = core();
    c.handle(ui(UiAction::OpenKeyboard), 0);
    let fx = c.handle(ui(UiAction::Listen), 0);
    assert_eq!(fx, vec![Effect::VoiceListen]);
    assert!(!c.state().keyboard_open, "the keyboard gets out of the way");
    assert!(crate::view::build(c.state()).voice_enabled);
    // Already listening: a second tap does nothing.
    c.handle(voice(VoiceUpdate::Woke), 0);
    assert!(
        c.handle(ui(UiAction::Listen), 0)
            .iter()
            .all(|e| *e != Effect::VoiceListen)
    );
    // No voice on this device: no button, and a tap does nothing.
    let mut cfg = config();
    cfg.voice = false;
    let mut c = Core::new(cfg, 0).0;
    assert!(!crate::view::build(c.state()).voice_enabled);
    assert!(c.handle(ui(UiAction::Listen), 0).is_empty());
}

#[test]
fn voice_hearts_the_song_saves_the_album_and_adds_to_a_playlist() {
    let mut c = playing_at(60);
    c.handle(
        Input::Library(LibraryUpdate::Account(Account {
            id: "mum".into(),
            name: "Mum".into(),
        })),
        0,
    );
    let mut mine = playlist(1);
    mine.owner_id = Some("mum".into());
    let mut theirs = playlist(2);
    theirs.owner_id = Some("someone-else".into());
    c.handle(
        Input::Library(LibraryUpdate::Section {
            section: Section::Playlists,
            items: vec![mine, theirs],
        }),
        0,
    );
    let edits = |fx: &[Effect]| -> Vec<PlaylistEdit> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::Library(LibraryRequest::Edit { edit, .. }) => Some(edit.clone()),
                _ => None,
            })
            .collect()
    };
    let fx = c.handle(voice(VoiceUpdate::Command(VoiceCommand::LikeSong)), 0);
    assert_eq!(
        edits(&fx),
        [PlaylistEdit::Like {
            track_uri: "spotify:track:t1".into()
        }]
    );
    assert_eq!(banner(&c).as_deref(), Some("Added to Liked Songs"));
    // Hearting it again doesn't unlike it.
    let fx = c.handle(voice(VoiceUpdate::Command(VoiceCommand::LikeSong)), 0);
    assert!(edits(&fx).is_empty());
    assert_eq!(banner(&c).as_deref(), Some("Already in Liked Songs"));

    let fx = c.handle(voice(VoiceUpdate::Command(VoiceCommand::SaveAlbum)), 0);
    assert_eq!(
        edits(&fx),
        [PlaylistEdit::SaveAlbum {
            album_uri: "spotify:album:a1".into()
        }]
    );
    assert_eq!(banner(&c).as_deref(), Some("Added to Albums"));
    let fx = c.handle(voice(VoiceUpdate::Command(VoiceCommand::SaveAlbum)), 0);
    assert!(edits(&fx).is_empty(), "saving it again doesn't remove it");

    let fx = c.handle(
        voice(VoiceUpdate::Command(VoiceCommand::AddToPlaylist {
            uri: "spotify:playlist:p1".into(),
            heard: "playlist 1".into(),
        })),
        0,
    );
    assert_eq!(
        edits(&fx),
        [PlaylistEdit::Add {
            playlist_uri: "spotify:playlist:p1".into(),
            track_uri: "spotify:track:t1".into()
        }]
    );
    // No playlist named ("add this song"): Gemini's guess is ignored and the song is hearted,
    // which it already is.
    let fx = c.handle(
        voice(VoiceUpdate::Command(VoiceCommand::AddToPlaylist {
            uri: "spotify:playlist:p1".into(),
            heard: "song".into(),
        })),
        0,
    );
    assert!(edits(&fx).is_empty());
    assert_eq!(banner(&c).as_deref(), Some("Already in Liked Songs"));
    // Someone else's playlist can't be changed, even by name.
    let fx = c.handle(
        voice(VoiceUpdate::Command(VoiceCommand::AddToPlaylist {
            uri: "spotify:playlist:p2".into(),
            heard: "playlist 2".into(),
        })),
        0,
    );
    assert!(
        !edits(&fx)
            .iter()
            .any(|e| matches!(e, PlaylistEdit::Add { .. }))
    );
}

fn wifi_up() -> Input {
    Input::Wifi(Some(crate::app::WifiStatus::Connected {
        network: "Home".into(),
        band: "5 GHz".into(),
        signal: 80,
    }))
}

fn library_requests(fx: &[Effect]) -> Vec<&LibraryRequest> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Library(request) => Some(request),
            _ => None,
        })
        .collect()
}

fn offline_core() -> Core {
    let mut c = core();
    c.handle(
        Input::Library(LibraryUpdate::SectionFailed {
            section: Section::Playlists,
            reason: FailReason::Offline,
        }),
        0,
    );
    assert!(!c.state().online);
    c
}

// The Wi-Fi came back after an outage: Spotify playback may still be signed in, so nothing
// else would tell the library to try again.
#[test]
fn wifi_coming_back_reloads_the_library() {
    let mut c = offline_core();
    c.handle(
        Input::Wifi(Some(crate::app::WifiStatus::Disconnected)),
        1_000,
    );
    let fx = c.handle(wifi_up(), 2_000);
    assert!(library_requests(&fx).contains(&&LibraryRequest::Section(Section::Playlists)));
    assert!(library_requests(&fx).contains(&&LibraryRequest::Section(Section::Albums)));
}

#[test]
fn wifi_staying_up_while_online_reloads_nothing() {
    let mut c = core();
    c.handle(wifi_up(), 1_000);
    c.handle(
        Input::Wifi(Some(crate::app::WifiStatus::Disconnected)),
        2_000,
    );
    assert!(library_requests(&c.handle(wifi_up(), 3_000)).is_empty());
}

#[test]
fn offline_with_wifi_up_tries_again_every_30_seconds() {
    let mut c = offline_core();
    c.handle(wifi_up(), 0);
    assert!(library_requests(&c.handle(Input::Tick, 10_000)).is_empty());
    let fx = c.handle(Input::Tick, 30_000);
    assert!(library_requests(&fx).contains(&&LibraryRequest::Section(Section::Playlists)));
    assert!(library_requests(&c.handle(Input::Tick, 40_000)).is_empty());
    assert!(!library_requests(&c.handle(Input::Tick, 60_000)).is_empty());
}

#[test]
fn offline_without_wifi_waits_for_it() {
    let mut c = offline_core();
    c.handle(Input::Wifi(Some(crate::app::WifiStatus::Disconnected)), 0);
    assert!(library_requests(&c.handle(Input::Tick, 90_000)).is_empty());
}

#[test]
fn reconnect_rejoins_the_wifi_once() {
    let mut c = core();
    assert_eq!(c.handle(ui(UiAction::Reconnect), 0), [Effect::Reconnect]);
    assert!(c.state().device.reconnecting);
    assert!(
        c.handle(ui(UiAction::Reconnect), 10).is_empty(),
        "only once"
    );
    assert_eq!(
        crate::view::build(c.state()).settings.message,
        "Reconnecting to the Wi-Fi and Spotify…"
    );
}

// ---- My music ----

fn local_track(n: u32) -> Track {
    Track {
        uri: format!("local:track:t{n}"),
        name: format!("Card song {n}"),
        artists: "Card band".into(),
        album: "Card album".into(),
        image_url: None,
        duration_ms: 120_000,
        album_uri: Some("local:album:a".into()),
        artist_uri: Some("local:artist:b".into()),
        position: None,
    }
}

fn asks_library(fx: &[Effect], wanted: impl Fn(&LibraryRequest) -> bool) -> bool {
    fx.iter()
        .any(|e| matches!(e, Effect::Library(r) if wanted(r)))
}

#[test]
fn my_music_is_off_unless_turned_on() {
    let (core, fx) = Core::new(config(), 0);
    assert!(!core.state().my_music);
    assert!(!asks_library(&fx, |r| *r == LibraryRequest::Section(Section::MyMusic)));
    assert!(!crate::view::build(core.state()).my_music_enabled);

    let mut cfg = config();
    cfg.my_music = true;
    let (core, fx) = Core::new(cfg, 0);
    assert!(asks_library(&fx, |r| *r == LibraryRequest::Section(Section::MyMusic)));
    assert!(asks_library(&fx, |r| *r == LibraryRequest::Section(Section::Playlists)));
    let v = crate::view::build(core.state());
    assert!(v.my_music_enabled && v.spotify);
}

#[test]
fn a_card_only_player_opens_on_my_music_and_never_asks_spotify() {
    let mut cfg = config();
    cfg.spotify = false;
    let (mut core, fx) = Core::new(cfg, 0);
    assert_eq!(core.state().screen, Screen::Grid(Section::MyMusic));
    assert!(core.state().my_music, "always on without Spotify");
    assert!(!asks_library(&fx, |r| matches!(
        r,
        LibraryRequest::Account | LibraryRequest::Tracks { .. }
    )));
    assert!(!asks_library(&fx, |r| *r == LibraryRequest::Section(Section::Albums)));
    // No history yet: Recent is empty rather than waiting for Spotify.
    let fx = core.handle(Input::HistoryRecent(Vec::new()), 0);
    assert!(fx.is_empty());
    assert_eq!(
        core.state().sections[&Section::Recent]
            .data
            .as_deref()
            .map(Vec::len),
        Some(0)
    );
    // My music can't be turned off: there'd be nothing left.
    assert!(core.handle(ui(UiAction::SetMyMusic(false)), 0).is_empty());
    let v = crate::view::build(core.state());
    assert!(!v.spotify && v.my_music_enabled);
}

#[test]
fn turning_my_music_on_saves_and_restarts() {
    let mut core = core();
    let fx = core.handle(ui(UiAction::SetMyMusic(true)), 0);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::ApplySettings(s) if s.my_music == Some(true)
    )));
    assert!(core.state().device.restarting);
}

#[test]
fn the_shared_folder_switch_needs_samba_and_my_music() {
    let mut cfg = config();
    cfg.my_music = true;
    let mut core = Core::new(cfg.clone(), 0).0;
    assert!(core.handle(ui(UiAction::SetMusicShare(true)), 0).is_empty());

    cfg.music_share_available = true;
    let (mut core, fx) = Core::new(cfg, 0);
    // Every start puts the Pi's sharing in line with Settings.
    assert!(fx.contains(&Effect::MusicShare(false)));
    let fx = core.handle(ui(UiAction::SetMusicShare(true)), 0);
    assert!(fx.contains(&Effect::MusicShare(true)));
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::SaveSettings(s) if s.music_share == Some(true)
    )));
    assert!(crate::view::build(core.state()).settings.music_share_on);
}

#[test]
fn a_song_from_the_card_is_marked_and_cant_be_liked() {
    let mut cfg = config();
    cfg.my_music = true;
    let mut core = Core::new(cfg, 0).0;
    core.handle(Input::Player(PlayerUpdate::TrackChanged(local_track(1))), 0);
    let now = crate::view::build(core.state()).now;
    assert!(now.local);
    assert_eq!(
        now.track_uri, "",
        "no heart or add for a song from the card"
    );
    assert!(now.has_artist);
}

#[test]
fn search_shows_matches_on_the_card() {
    let mut cfg = config();
    cfg.my_music = true;
    let mut core = Core::new(cfg, 0).0;
    core.handle(ui(UiAction::ShowSection(Section::Search)), 0);
    core.handle(ui(UiAction::KeyPressed("card".into())), 0);
    let fx = core.handle(Input::Tick, 1_000);
    assert!(asks_library(
        &fx,
        |r| matches!(r, LibraryRequest::Search(q) if q == "card")
    ));
    core.handle(
        Input::Music(MusicUpdate::Search {
            query: "card".into(),
            results: SearchResults {
                tracks: vec![local_track(2)],
                ..Default::default()
            },
        }),
        1_100,
    );
    let rows = crate::view::build(core.state()).search.rows;
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert!(titles.contains(&"On this player"), "{titles:?}");
    assert!(titles.contains(&"Card song 2"), "{titles:?}");
}

#[test]
fn voice_tries_spotify_first_then_the_card() {
    let mut cfg = config();
    cfg.my_music = true;
    let mut core = Core::new(cfg, 0).0;
    let search = |core: &mut Core| {
        core.handle(
            Input::Voice(VoiceUpdate::Command(VoiceCommand::Search {
                query: "card".into(),
                kind: SearchKind::Song,
            })),
            0,
        )
    };
    let card = Input::Music(MusicUpdate::Search {
        query: "card".into(),
        results: SearchResults {
            tracks: vec![local_track(3)],
            ..Default::default()
        },
    });
    // The card answers first, but Spotify's answer is waited for.
    search(&mut core);
    let fx = core.handle(card.clone(), 10);
    assert!(fx.is_empty(), "{fx:?}");
    let fx = core.handle(
        Input::Library(LibraryUpdate::SearchResults {
            query: "card".into(),
            results: SearchResults {
                tracks: vec![track(1)],
                ..Default::default()
            },
        }),
        20,
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Player(PlayerCommand::Load { context_uri, .. }) if context_uri.starts_with("spotify:")
    )), "{fx:?}");

    // Spotify finds nothing: the card's song plays.
    search(&mut core);
    core.handle(card, 30);
    let fx = core.handle(
        Input::Library(LibraryUpdate::SearchResults {
            query: "card".into(),
            results: SearchResults::default(),
        }),
        40,
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Player(PlayerCommand::Load { context_uri, .. }) if context_uri == "local:album:a"
    )), "{fx:?}");
}

#[test]
fn voice_on_a_card_only_player_searches_the_card() {
    let mut cfg = config();
    cfg.spotify = false;
    let mut core = Core::new(cfg, 0).0;
    core.handle(
        Input::Voice(VoiceUpdate::Command(VoiceCommand::Search {
            query: "card".into(),
            kind: SearchKind::Song,
        })),
        0,
    );
    let fx = core.handle(
        Input::Music(MusicUpdate::Search {
            query: "card".into(),
            results: SearchResults {
                tracks: vec![local_track(3)],
                ..Default::default()
            },
        }),
        10,
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Player(PlayerCommand::Load { context_uri, .. }) if context_uri == "local:album:a"
    )), "{fx:?}");
    assert!(!core.voice_context().spotify);
}

// ---- Wi-Fi picker ----

fn wifi_network(name: &str, security: WifiSecurity, saved: bool) -> WifiNetwork {
    WifiNetwork {
        name: name.into(),
        signal: 60,
        security,
        in_use: name == "Home",
        saved,
    }
}

/// Settings open, with the networks found.
fn wifi_core() -> Core {
    let mut c = core();
    c.handle(ui(UiAction::ShowSection(Section::Settings)), 0);
    assert_eq!(
        c.handle(ui(UiAction::FindWifi), 0),
        [Effect::Wifi(WifiCommand::Search)]
    );
    assert!(c.handle(ui(UiAction::FindWifi), 0).is_empty(), "only once");
    c.handle(
        Input::WifiPicker(WifiUpdate::Found(vec![
            wifi_network("Home", WifiSecurity::Wpa, true),
            wifi_network("Cabin", WifiSecurity::Wpa3, true),
            wifi_network("Next Door", WifiSecurity::Wpa, false),
            wifi_network("Cafe", WifiSecurity::Open, false),
            wifi_network("Office", WifiSecurity::Unsupported, false),
        ])),
        0,
    );
    c
}

fn wifi_join(network: &str, security: WifiSecurity, password: Option<&str>) -> Effect {
    Effect::Wifi(WifiCommand::Join {
        network: network.into(),
        security,
        password: password.map(Into::into),
    })
}

#[test]
fn wifi_networks_are_listed_with_what_joining_takes() {
    let c = wifi_core();
    let s = crate::view::build(c.state()).settings;
    assert!(s.wifi_picker && !s.wifi_searching);
    let rows: Vec<_> = s
        .wifi_networks
        .iter()
        .map(|r| (r.name.as_str(), r.status.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Home", "In use"),
            ("Cabin", "Saved · 60%"),
            ("Next Door", "60%"),
            ("Cafe", "No password · 60%"),
            ("Office", "Can't join · 60%"),
        ]
    );
}

#[test]
fn a_new_wifi_network_asks_for_its_password_then_restarts_once_joined() {
    let mut c = wifi_core();
    assert!(
        c.handle(ui(UiAction::PickWifi("Next Door".into())), 0)
            .is_empty()
    );
    for key in ["p", "4", "$", " "] {
        c.handle(ui(UiAction::KeyPressed(key.into())), 0);
    }
    let entry = crate::view::build(c.state()).text_entry.unwrap();
    assert_eq!(entry.title, "Wi-Fi password for Next Door");
    assert_eq!(
        (entry.text.as_str(), entry.show_label.as_str()),
        ("••••", "Show")
    );
    c.handle(ui(UiAction::ToggleTextShown), 0);
    let entry = crate::view::build(c.state()).text_entry.unwrap();
    assert_eq!(
        (entry.text.as_str(), entry.show_label.as_str()),
        ("p4$ ", "Hide")
    );

    // Too short: the field stays open and says why.
    assert!(c.handle(ui(UiAction::KeyboardDone), 0).is_empty());
    let entry = crate::view::build(c.state()).text_entry.unwrap();
    assert!(entry.note.contains("8 to 63"));

    c.handle(ui(UiAction::KeyPressed("word".into())), 0);
    assert_eq!(
        c.handle(ui(UiAction::KeyboardDone), 0),
        [wifi_join("Next Door", WifiSecurity::Wpa, Some("p4$ word"))]
    );
    assert_eq!(c.state().text_entry, None);
    assert!(crate::view::build(c.state()).settings.wifi_joining);
    assert!(
        c.handle(ui(UiAction::PickWifi("Cabin".into())), 0)
            .is_empty(),
        "one at a time"
    );
    assert!(c.handle(ui(UiAction::Reconnect), 0).is_empty());

    let fx = c.handle(Input::WifiPicker(WifiUpdate::Joined("Next Door".into())), 0);
    assert_eq!(fx, [Effect::ApplySettings(c.state().device.saved.clone())]);
    let s = crate::view::build(c.state()).settings;
    assert_eq!(s.wifi_message, "Joined Next Door. Restarting the player…");
    assert_eq!(s.wifi_networks[2].status, "In use");
    assert_eq!(s.wifi_networks[0].status, "Saved · 60%");
}

#[test]
fn saved_and_open_wifi_networks_join_without_asking() {
    let mut c = wifi_core();
    assert_eq!(
        c.handle(ui(UiAction::PickWifi("Cabin".into())), 0),
        [wifi_join("Cabin", WifiSecurity::Wpa3, None)]
    );
    c.handle(Input::WifiPicker(WifiUpdate::JoinFailed("Cabin".into())), 0);
    // Its saved password may be out of date, so a new one can be typed.
    let entry = crate::view::build(c.state()).text_entry.unwrap();
    assert!(entry.note.contains("password has changed"));
    c.handle(ui(UiAction::CancelText), 0);
    assert!(!c.state().device.restarting);
    assert_eq!(
        c.handle(ui(UiAction::PickWifi("open\nCafe".into())), 0),
        [wifi_join("Cafe", WifiSecurity::Open, None)]
    );
}

#[test]
fn a_wrong_wifi_password_asks_again() {
    let mut c = wifi_core();
    // The saved password was changed on the router.
    c.handle(ui(UiAction::PickWifi("Cabin".into())), 0);
    c.handle(
        Input::WifiPicker(WifiUpdate::WrongPassword("Cabin".into())),
        0,
    );
    let entry = crate::view::build(c.state()).text_entry.unwrap();
    assert_eq!(entry.text, "");
    assert_eq!(entry.note, "Cabin didn't accept that password. Try again.");
    c.handle(ui(UiAction::KeyPressed("new password".into())), 0);
    assert_eq!(
        c.handle(ui(UiAction::KeyboardDone), 0),
        [wifi_join("Cabin", WifiSecurity::Wpa3, Some("new password"))]
    );

    // Typing something else when the answer comes: only a message, and nothing is lost.
    c.handle(ui(UiAction::RenameDevice), 0);
    let before = c.state().text_entry.clone();
    c.handle(
        Input::WifiPicker(WifiUpdate::WrongPassword("Cabin".into())),
        0,
    );
    assert_eq!(c.state().text_entry, before);
    assert!(c.state().device.wifi_picker.message.is_some());
}

#[test]
fn the_network_in_use_and_ones_ziggy_cant_join_do_nothing() {
    let mut c = wifi_core();
    assert!(
        c.handle(ui(UiAction::PickWifi("Home".into())), 0)
            .is_empty()
    );
    assert!(
        c.handle(ui(UiAction::PickWifi("Office".into())), 0)
            .is_empty()
    );
    assert_eq!(c.state().text_entry, None);
    assert!(
        crate::view::build(c.state())
            .settings
            .wifi_message
            .starts_with("Ziggy can't join Office")
    );
}

fn newer_version(version: &str) -> Input {
    Input::Update(UpdateNews::Available(version.into()))
}

#[test]
fn a_newer_version_is_asked_about_once_and_stays_in_settings() {
    let mut c = core();
    let s = crate::view::build(c.state()).settings;
    assert_eq!(s.update_version, "");
    assert!(!s.update_waiting);
    c.handle(newer_version("0.4.0"), 0);
    let v = crate::view::build(c.state());
    assert_eq!(v.update_question.as_deref(), Some("0.4.0"));

    let fx = c.handle(ui(UiAction::UpdateLater), 0);
    let saved = c.state().device.saved.clone();
    assert_eq!(saved.update_skipped.as_deref(), Some("0.4.0"));
    assert_eq!(fx, [Effect::SaveSettings(saved.clone())]);
    c.handle(newer_version("0.4.0"), 0);
    let v = crate::view::build(c.state());
    assert_eq!(v.update_question, None);
    assert_eq!(v.settings.update_version, "0.4.0");
    assert!(v.settings.update_waiting, "the dot stays after Later");

    // After a restart "Later" still holds, until there's a newer one again.
    let (mut c, _) = Core::new(CoreConfig { saved, ..config() }, 0);
    c.handle(newer_version("0.4.0"), 0);
    let v = crate::view::build(c.state());
    assert_eq!(v.update_question, None);
    assert!(v.settings.update_waiting);
    c.handle(newer_version("0.4.1"), 0);
    let v = crate::view::build(c.state());
    assert_eq!(v.update_question.as_deref(), Some("0.4.1"));
}

#[test]
fn an_update_installs_once_and_can_be_tried_again() {
    let mut c = core();
    assert!(c.handle(ui(UiAction::InstallUpdate), 0).is_empty());
    c.handle(newer_version("0.4.0"), 0);
    assert_eq!(
        c.handle(ui(UiAction::InstallUpdate), 0),
        [Effect::InstallUpdate]
    );
    assert!(c.handle(ui(UiAction::InstallUpdate), 0).is_empty());
    let v = crate::view::build(c.state());
    assert!(v.settings.updating && v.update_question.is_none());

    c.handle(Input::Update(UpdateNews::Failed), 0);
    let s = crate::view::build(c.state()).settings;
    assert!(!s.updating);
    assert!(s.update_message.contains("nothing has changed"));
    assert_eq!(
        c.handle(ui(UiAction::InstallUpdate), 0),
        [Effect::InstallUpdate]
    );
}

#[test]
fn a_version_that_didnt_start_is_only_offered_in_settings() {
    let mut c = core();
    c.handle(Input::Update(UpdateNews::DidntStart("0.4.0".into())), 0);
    c.handle(newer_version("0.4.0"), 0);
    let v = crate::view::build(c.state());
    assert_eq!(v.update_question, None);
    assert!(v.settings.update_message.contains("didn't start"));
    assert!(!v.settings.update_waiting, "no dot for a broken version");
    c.handle(newer_version("0.4.1"), 0);
    let v = crate::view::build(c.state());
    assert_eq!(v.update_question.as_deref(), Some("0.4.1"));
    assert!(!v.settings.update_message.contains("didn't start"));
    assert!(v.settings.update_waiting);
}

#[test]
fn the_update_question_waits_for_typing_and_sleep() {
    let mut c = core();
    c.handle(ui(UiAction::RenameDevice), 0);
    c.handle(newer_version("0.4.0"), 0);
    assert_eq!(crate::view::build(c.state()).update_question, None);
    c.handle(ui(UiAction::CancelText), 0);
    assert!(crate::view::build(c.state()).update_question.is_some());
    c.handle(ui(UiAction::SetSleepTimer(Some(30))), 0);
    assert_eq!(crate::view::build(c.state()).update_question, None);
}

#[test]
fn an_open_network_with_a_saved_ones_name_is_joined_as_open() {
    let mut c = wifi_core();
    c.handle(ui(UiAction::FindWifi), 0);
    c.handle(
        Input::WifiPicker(WifiUpdate::Found(vec![
            wifi_network("Cabin", WifiSecurity::Wpa, true),
            wifi_network("Cabin", WifiSecurity::Open, false),
        ])),
        0,
    );
    let rows = crate::view::build(c.state()).settings.wifi_networks;
    assert_eq!(rows[0].status, "Saved · 60%");
    assert_eq!(rows[1].status, "No password · 60%");
    assert_eq!(
        c.handle(ui(UiAction::PickWifi(rows[1].address.clone())), 0),
        [wifi_join("Cabin", WifiSecurity::Open, None)]
    );
    let rows = crate::view::build(c.state()).settings.wifi_networks;
    assert_eq!(rows[0].status, "Saved · 60%");
    assert_eq!(rows[1].status, "Joining…");
    c.handle(Input::WifiPicker(WifiUpdate::Joined("Cabin".into())), 0);
    let rows = crate::view::build(c.state()).settings.wifi_networks;
    assert_eq!(rows[0].status, "Saved · 60%");
    assert_eq!(rows[1].status, "In use");
}

#[test]
fn settings_changed_during_a_wifi_join_wait_for_it() {
    for update in [
        WifiUpdate::Joined("Cabin".into()),
        WifiUpdate::JoinFailed("Cabin".into()),
        WifiUpdate::WrongPassword("Cabin".into()),
    ] {
        let mut c = wifi_core();
        c.handle(ui(UiAction::PickWifi("Cabin".into())), 0);
        let fx = c.handle(ui(UiAction::SetMyMusic(true)), 0);
        let saved = c.state().device.saved.clone();
        assert_eq!(saved.my_music, Some(true));
        assert_eq!(fx, [Effect::SaveSettings(saved.clone())]);
        assert!(!c.state().device.restarting);
        let fx = c.handle(Input::WifiPicker(update), 0);
        assert_eq!(fx, [Effect::ApplySettings(saved)]);
        assert!(c.state().device.restarting);
        assert_eq!(c.state().text_entry, None);
    }
}

#[test]
fn the_first_songs_of_a_list_show_while_the_rest_loads() {
    let mut c = core();
    let me = Account {
        id: "me".into(),
        name: "Me".into(),
    };
    c.handle(Input::Library(LibraryUpdate::Account(me)), 0);
    let mut mine = playlist(1);
    mine.owner_id = Some("me".into());
    let uri = mine.uri.clone();
    let section = Section::Playlists;
    let items = vec![mine];
    c.handle(Input::Library(LibraryUpdate::Section { section, items }), 0);
    c.handle(ui(UiAction::OpenCollection(uri.clone())), 0);
    let first = |uri: &str, n: u32| {
        Input::Library(LibraryUpdate::FirstTracks {
            collection_uri: uri.into(),
            tracks: (0..n).map(track).collect(),
        })
    };
    c.handle(first(&uri, 3), 0);
    let detail = |c: &Core| crate::view::build(c.state()).detail.unwrap();
    assert_eq!(detail(&c).tracks.len(), 3);
    assert_eq!(detail(&c).summary, "Loading the rest…");
    c.handle(ui(UiAction::EditPlaylist(uri.clone())), 0);
    assert_eq!(c.state().editing, None, "not until every song is here");

    // The rest doesn't come: say so, and take the start again on the next try.
    c.handle(
        Input::Library(LibraryUpdate::TracksFailed {
            collection_uri: uri.clone(),
            reason: FailReason::Other,
        }),
        0,
    );
    assert_eq!(detail(&c).summary, "Only the first 3 songs loaded");
    c.handle(first(&uri, 4), 0);
    assert_eq!(detail(&c).tracks.len(), 4);

    with_tracks(&mut c, &uri, 9);
    assert_eq!(detail(&c).tracks.len(), 9);
    c.handle(first(&uri, 3), 0);
    assert_eq!(detail(&c).tracks.len(), 9, "a whole list stays whole");
    c.handle(ui(UiAction::EditPlaylist(uri.clone())), 0);
    assert_eq!(c.state().editing, Some(uri));
}

#[test]
fn a_song_missing_from_the_first_liked_songs_may_still_be_liked() {
    let mut c = core();
    let play = |n| Input::Player(PlayerUpdate::TrackChanged(track(n)));
    let asks = |fx: &[Effect]| {
        fx.iter()
            .any(|e| matches!(e, Effect::Library(LibraryRequest::IsLiked { .. })))
    };
    c.handle(
        Input::Library(LibraryUpdate::FirstTracks {
            collection_uri: LIKED_URI.into(),
            tracks: (0..3).map(track).collect(),
        }),
        0,
    );
    assert!(asks(&c.handle(play(8), 0)), "it may be further down");
    assert!(!asks(&c.handle(play(1), 0)), "found");
    with_tracks(&mut c, LIKED_URI, 5);
    assert!(
        !asks(&c.handle(play(7), 0)),
        "the whole list doesn't have it"
    );
}
