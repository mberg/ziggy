//! The window after each change, compared with building everything afresh: rows that are kept
//! must be the right ones, and a dark screen must be up to date once it wakes.

use slint::{ComponentHandle, Model};
use ziggy_player::app::{
    BooksUpdate, Core, CoreConfig, DisplayMode, Input, LibraryUpdate, PlayerUpdate, UiAction,
};
use ziggy_player::audiobooks::types::{BookSummary, BooksLibrary};
use ziggy_player::model::{
    Account, Collection, CollectionKind, LIKED_URI, PlayRecord, SearchResults, Section, Track,
};
use ziggy_player::view::{self, ScreenView};
use ziggy_player::{AppWindow, ui_bridge};

fn collection(kind: CollectionKind, uri: String) -> Collection {
    Collection {
        name: format!("Name of {uri}"),
        uri,
        kind,
        owner_id: Some("me".into()),
        ..Default::default()
    }
}

fn albums(n: usize) -> Vec<Collection> {
    (0..n)
        .map(|i| collection(CollectionKind::Album, format!("spotify:album:a{i}")))
        .collect()
}

fn tracks(n: usize) -> Vec<Track> {
    (0..n)
        .map(|i| Track {
            uri: format!("spotify:track:t{i}"),
            name: format!("Song {i}"),
            duration_ms: 180_000,
            ..Default::default()
        })
        .collect()
}

fn books(n: usize) -> BooksLibrary {
    BooksLibrary {
        books: (0..n)
            .map(|i| BookSummary {
                id: format!("b{i}"),
                title: format!("Book {i}"),
                author: String::new(),
                narrator: String::new(),
                series: String::new(),
                duration_secs: 60.0,
                added_at: 0,
                has_cover: false,
            })
            .collect(),
        ..Default::default()
    }
}

async fn show(core: &Core) {
    ui_bridge::publish(core.state().clone());
    let (tx, rx) = tokio::sync::oneshot::channel();
    slint::invoke_from_event_loop(move || {
        let _ = tx.send(());
    })
    .unwrap();
    rx.await.unwrap();
}

/// What's on screen is what the state says.
fn check(window: &AppWindow, core: &Core, step: &str) {
    let v = view::build(core.state());
    let titles = |rows: slint::ModelRc<ziggy_player::TileData>| -> Vec<String> {
        rows.iter().map(|r| r.title.to_string()).collect()
    };
    match v.screen {
        ScreenView::Grid if v.recent_songs && v.recent_chips => {
            let want: Vec<_> = v.recent_song_rows.iter().map(|r| r.title.clone()).collect();
            assert_eq!(titles(window.get_recent_song_rows()), want, "{step}");
        }
        ScreenView::Grid => {
            let want: Vec<_> = v.grid.iter().map(|r| r.title.clone()).collect();
            assert_eq!(titles(window.get_tiles()), want, "{step}");
        }
        ScreenView::Detail => {
            let detail = v.detail.unwrap();
            let rows: Vec<_> = window
                .get_detail_tracks()
                .iter()
                .map(|r| (r.title.to_string(), r.current))
                .collect();
            let want: Vec<_> = detail
                .tracks
                .iter()
                .map(|r| (r.title.clone(), r.current))
                .collect();
            assert_eq!(rows, want, "{step}");
            assert_eq!(window.get_detail().title, detail.header.title, "{step}");
            assert_eq!(window.get_detail_summary(), detail.summary, "{step}");
            assert_eq!(window.get_detail_editable(), detail.editable, "{step}");
        }
        ScreenView::Search => {
            let rows: Vec<_> = window
                .get_search_rows()
                .iter()
                .map(|r| r.title.to_string())
                .collect();
            let want: Vec<_> = v.search.rows.iter().map(|r| r.title.clone()).collect();
            assert_eq!(rows, want, "{step}");
            assert_eq!(window.get_search_query(), v.search.query, "{step}");
            assert_eq!(window.get_search_note(), v.search.note, "{step}");
        }
        ScreenView::Artist => {
            let artist = v.artist.unwrap();
            let want: Vec<_> = artist.albums.iter().map(|r| r.title.clone()).collect();
            assert_eq!(titles(window.get_artist_albums()), want, "{step}");
            assert_eq!(window.get_artist().title, artist.header.title, "{step}");
        }
        ScreenView::Books => {
            let rows: Vec<_> = window
                .get_books_rows()
                .iter()
                .map(|r| r.title.to_string())
                .collect();
            let want: Vec<_> = v.books.rows.iter().map(|r| r.title.clone()).collect();
            assert_eq!(rows, want, "{step}");
            assert_eq!(window.get_books_query(), v.books.query, "{step}");
            assert_eq!(window.get_books_message(), v.books.message, "{step}");
        }
        _ => {}
    }
    assert_eq!(window.get_position_text(), v.now.position, "{step}");
    assert_eq!(window.get_track_title(), v.now.title, "{step}");
}

#[test]
fn the_window_follows_the_state() {
    i_slint_backend_testing::init_integration_test_with_system_time();
    slint::spawn_local(async move {
        let window = AppWindow::new().unwrap();
        let (tx, _covers) = tokio::sync::mpsc::unbounded_channel();
        ui_bridge::install(&window, tx);
        window.show().unwrap();
        let (mut core, _) = Core::new(
            CoreConfig {
                dim_after_ms: 60_000,
                off_after_ms: 120_000,
                initial_volume: 50,
                device_name: "Test".into(),
                speaker: None,
                saved: Default::default(),
                bluetooth: true,
                books_user: Some("me".into()),
                books_config_url: Some("http://books.test".into()),
                voice: false,
                home: Vec::new(),
                airplay: false,
                wifi_picker: false,
                spotify: true,
                my_music: false,
                music_share_available: false,
                music_share_default: false,
            },
            0,
        );
        let library = |update| Input::Library(update);
        let section = |section, items| Input::Library(LibraryUpdate::Section { section, items });
        let list = |uri: &str, n| {
            Input::Library(LibraryUpdate::Tracks {
                collection_uri: uri.into(),
                tracks: tracks(n),
            })
        };
        let p1 = "spotify:playlist:p1";
        let artist = "spotify:artist:r1";
        let play = |i: usize| Input::Player(PlayerUpdate::TrackChanged(tracks(i + 1).remove(i)));
        let at = |position_ms| Input::Player(PlayerUpdate::Playing { position_ms });
        let steps: Vec<(&str, Input)> = vec![
            (
                "account",
                library(LibraryUpdate::Account(Account {
                    id: "me".into(),
                    name: "Me".into(),
                })),
            ),
            ("albums arrive", section(Section::Albums, albums(40))),
            ("a tick on Albums", Input::Tick),
            ("fewer albums", section(Section::Albums, albums(30))),
            (
                "playlists arrive behind Albums",
                section(
                    Section::Playlists,
                    vec![collection(CollectionKind::Playlist, p1.into())],
                ),
            ),
            (
                "Playlists",
                Input::Ui(UiAction::ShowSection(Section::Playlists)),
            ),
            (
                "open a playlist",
                Input::Ui(UiAction::OpenCollection(p1.into())),
            ),
            (
                "its first songs",
                library(LibraryUpdate::FirstTracks {
                    collection_uri: p1.into(),
                    tracks: tracks(100),
                }),
            ),
            ("all its songs", list(p1, 250)),
            ("a song plays", play(3)),
            ("playing", at(5_000)),
            ("the next song", play(4)),
            ("Now Playing", Input::Ui(UiAction::OpenNowPlaying)),
            ("the list changes behind it", list(p1, 200)),
            ("another song behind it", play(7)),
            ("back to the list", Input::Ui(UiAction::Back)),
            ("edit", Input::Ui(UiAction::EditPlaylist(p1.into()))),
            ("remove a song", Input::Ui(UiAction::RemoveTrack(0))),
            (
                "move a song",
                Input::Ui(UiAction::MoveTrack { from: 0, to: 2 }),
            ),
            ("Liked arrives", list(LIKED_URI, 60)),
            (
                "Liked Songs",
                Input::Ui(UiAction::ShowSection(Section::Liked)),
            ),
            ("Search", Input::Ui(UiAction::ShowSection(Section::Search))),
            ("type", Input::Ui(UiAction::KeyPressed("s".into()))),
            ("type more", Input::Ui(UiAction::KeyPressed("o".into()))),
            (
                "more albums while searching",
                section(Section::Albums, albums(50)),
            ),
            (
                "songs only",
                Input::Ui(UiAction::SetSearchFilter(
                    ziggy_player::app::SearchFilter::Songs,
                )),
            ),
            ("search is sent", Input::Tick),
            (
                "results",
                library(LibraryUpdate::SearchResults {
                    query: "so".into(),
                    results: SearchResults {
                        tracks: tracks(90).split_off(80),
                        ..Default::default()
                    },
                }),
            ),
            ("an artist", Input::Ui(UiAction::OpenArtist(artist.into()))),
            (
                "their albums",
                library(LibraryUpdate::ArtistAlbums {
                    artist_uri: artist.into(),
                    albums: albums(5),
                }),
            ),
            ("back to Search", Input::Ui(UiAction::Back)),
            ("Recent", Input::Ui(UiAction::ShowSection(Section::Recent))),
            ("recent songs", Input::Ui(UiAction::SetRecentSongs(true))),
            (
                "history",
                Input::HistoryRecent(
                    tracks(6)
                        .into_iter()
                        .map(|track| PlayRecord {
                            track,
                            context_uri: None,
                            context_name: String::new(),
                            context_image: None,
                            played_at: 1,
                            listened_ms: 60_000,
                        })
                        .collect(),
                ),
            ),
            ("Books", Input::Ui(UiAction::ShowSection(Section::Books))),
            ("books arrive", Input::Books(BooksUpdate::Library(books(4)))),
            ("filter", Input::Ui(UiAction::KeyPressed("2".into()))),
            ("fewer books", Input::Books(BooksUpdate::Library(books(2)))),
            ("no filter", Input::Ui(UiAction::Backspace)),
            (
                "back on Albums",
                Input::Ui(UiAction::ShowSection(Section::Albums)),
            ),
        ];
        let mut now = 1_000;
        for (step, input) in steps {
            now += 1_000;
            core.handle(input, now);
            show(&core).await;
            check(&window, &core, step);
            // And again with nothing changed.
            show(&core).await;
            check(&window, &core, step);
        }

        // Dark: the window is left alone, whatever happens. Music would keep it awake.
        core.handle(
            Input::Player(PlayerUpdate::Paused {
                position_ms: 20_000,
            }),
            now,
        );
        show(&core).await;
        now += 70_000;
        core.handle(Input::Tick, now);
        assert_eq!(core.state().display, DisplayMode::Dim);
        show(&core).await;
        let before = window.get_position_text();
        core.handle(
            Input::Player(PlayerUpdate::Position {
                position_ms: 90_000,
            }),
            now,
        );
        core.handle(section(Section::Albums, albums(7)), now);
        show(&core).await;
        assert_eq!(window.get_position_text(), before);
        assert_eq!(window.get_tiles().row_count(), 50);
        now += 60_000;
        core.handle(Input::Tick, now);
        assert_eq!(core.state().display, DisplayMode::Off);
        show(&core).await;
        assert_eq!(window.get_display_mode(), 2);
        core.handle(section(Section::Albums, albums(9)), now);
        show(&core).await;
        core.handle(Input::Ui(UiAction::Touch), now);
        show(&core).await;
        assert_eq!(window.get_display_mode(), 0);
        assert_eq!(window.get_tiles().row_count(), 9);
        check(&window, &core, "awake");
        slint::quit_event_loop().unwrap();
    })
    .unwrap();
    slint::run_event_loop().unwrap();
}
