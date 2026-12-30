//! Glue between the runtime (any thread) and the Slint window (UI thread).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Instant;

use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use tokio::sync::mpsc::UnboundedSender;

use crate::app::{AppState, DisplayMode, Input, UiAction};
use crate::covers::{CoverModel, CoverRow, Covers};
use crate::images::Loaded;
use crate::model::Section;
use crate::view::{
    self, HomeIcon, LoadStatus, RowKind, ScreenView, SearchRowView, TileView, TrackRowView,
};
use crate::{
    AppWindow, ChapterData, HomeSceneData, HomeTileData, LoadState, ScreenKind, SearchRowData,
    SpeakerRowData, Theme, TileData, TrackData,
};

struct Bridge {
    window: slint::Weak<AppWindow>,
    covers: Rc<RefCell<Covers>>,
    tiles: Rc<CoverModel<TileView>>,
    tracks: Rc<VecModel<TrackData>>,
    search_rows: Rc<CoverModel<SearchRowView>>,
    artist_albums: Rc<CoverModel<TileView>>,
    picker_playlists: Rc<CoverModel<TileView>>,
    recent_songs: Rc<CoverModel<TileView>>,
    books_rows: Rc<CoverModel<SearchRowView>>,
    home_pages: Rc<VecModel<slint::SharedString>>,
    home_tiles: Rc<VecModel<HomeTileData>>,
    home_scenes: Rc<VecModel<HomeSceneData>>,
    book_chapters: Rc<VecModel<ChapterData>>,
    speakers: Rc<VecModel<SpeakerRowData>>,
    sonos_rooms: Rc<VecModel<SpeakerRowData>>,
    wifi_networks: Rc<VecModel<SpeakerRowData>>,
    last: Option<AppState>,
    /// The state the window was last updated to in full; `last` may be newer.
    shown: Option<AppState>,
}

thread_local! {
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
}

fn with_bridge<R>(f: impl FnOnce(&mut Bridge) -> R) -> Option<R> {
    BRIDGE.with(|cell| cell.borrow_mut().as_mut().map(f))
}

/// Call once on the UI thread before `window.run()`.
pub fn install(window: &AppWindow, image_requests: UnboundedSender<String>) {
    window.set_app_version(env!("CARGO_PKG_VERSION").into());
    let covers = Rc::new(RefCell::new(Covers::new(image_requests)));
    let tiles = CoverModel::new(covers.clone());
    let tracks = Rc::new(VecModel::<TrackData>::default());
    window.set_tiles(ModelRc::from(tiles.clone()));
    window.set_detail_tracks(ModelRc::from(tracks.clone()));
    let search_rows = CoverModel::new(covers.clone());
    let artist_albums = CoverModel::new(covers.clone());
    window.set_search_rows(ModelRc::from(search_rows.clone()));
    window.set_artist_albums(ModelRc::from(artist_albums.clone()));
    let books_rows = CoverModel::new(covers.clone());
    window.set_books_rows(ModelRc::from(books_rows.clone()));
    let home_pages = Rc::new(VecModel::<slint::SharedString>::default());
    window.set_home_pages(ModelRc::from(home_pages.clone()));
    let home_tiles = Rc::new(VecModel::<HomeTileData>::default());
    window.set_home_tiles(ModelRc::from(home_tiles.clone()));
    let home_scenes = Rc::new(VecModel::<HomeSceneData>::default());
    window.set_home_scenes(ModelRc::from(home_scenes.clone()));
    let recent_songs = CoverModel::new(covers.clone());
    window.set_recent_song_rows(ModelRc::from(recent_songs.clone()));
    let picker_playlists = CoverModel::new(covers.clone());
    window.set_picker_playlists(ModelRc::from(picker_playlists.clone()));
    let book_chapters = Rc::new(VecModel::<ChapterData>::default());
    window.set_book_chapters(ModelRc::from(book_chapters.clone()));
    let speakers = Rc::new(VecModel::<SpeakerRowData>::default());
    window.set_speakers(ModelRc::from(speakers.clone()));
    let sonos_rooms = Rc::new(VecModel::<SpeakerRowData>::default());
    window.set_sonos_rooms(ModelRc::from(sonos_rooms.clone()));
    let wifi_networks = Rc::new(VecModel::<SpeakerRowData>::default());
    window.set_wifi_networks(ModelRc::from(wifi_networks.clone()));
    let bridge = Bridge {
        window: window.as_weak(),
        covers,
        tiles,
        tracks,
        search_rows,
        artist_albums,
        picker_playlists,
        recent_songs,
        books_rows,
        home_pages,
        home_tiles,
        home_scenes,
        book_chapters,
        speakers,
        sonos_rooms,
        wifi_networks,
        last: None,
        shown: None,
    };
    BRIDGE.with(|cell| *cell.borrow_mut() = Some(bridge));
}

/// The newest state not yet on screen. When the screen falls behind, states in between are
/// passed over instead of queueing up.
static NEWEST: Mutex<Option<AppState>> = Mutex::new(None);

/// Called from the runtime thread with each new state.
pub fn publish(state: AppState) {
    let waiting = NEWEST.lock().unwrap().replace(state).is_some();
    if waiting {
        return;
    }
    let sent = slint::invoke_from_event_loop(|| {
        let Some(state) = NEWEST.lock().unwrap().take() else {
            return;
        };
        with_bridge(|b| {
            b.last = Some(state);
            b.render();
        });
    });
    if sent.is_err() {
        // The app is closing, and nothing will take it.
        NEWEST.lock().unwrap().take();
    }
}

/// The big copy of a cover, for Now Playing and a book's page.
fn large(url: &Option<String>) -> Option<String> {
    url.as_ref().map(|u| format!("{}{u}", crate::images::LARGE))
}

/// Called from the image loader with each cover it was asked for.
pub fn deliver_image(url: String, loaded: Loaded) {
    let buffer = match loaded {
        Loaded::Image(image) => {
            let (width, height) = image.dimensions();
            Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                image.as_raw(),
                width,
                height,
            ))
        }
        Loaded::Failed => None,
        Loaded::Skipped => {
            let _ = slint::invoke_from_event_loop(move || {
                with_bridge(|b| b.cover_skipped(&url));
            });
            return;
        }
    };
    let _ = slint::invoke_from_event_loop(move || {
        with_bridge(|b| match buffer {
            Some(buffer) => b.cover_arrived(url, Image::from_rgba8(buffer)),
            None => b.covers.borrow_mut().fail(url, Instant::now()),
        });
    });
}

pub fn wire_callbacks(window: &AppWindow, inputs: UnboundedSender<Input>) {
    let send = move |action: UiAction| {
        let _ = inputs.send(Input::Ui(action));
    };
    let s = send.clone();
    window.on_show_section(move |i| s(UiAction::ShowSection(Section::from_index(i))));
    let s = send.clone();
    window.on_open_collection(move |uri| s(UiAction::OpenCollection(uri.to_string())));
    let s = send.clone();
    window.on_back(move || s(UiAction::Back));
    let s = send.clone();
    window.on_open_now_playing(move || s(UiAction::OpenNowPlaying));
    let s = send.clone();
    window.on_play_collection(move |uri, shuffle| {
        s(UiAction::PlayCollection {
            uri: uri.to_string(),
            shuffle,
        })
    });
    let s = send.clone();
    window.on_play_track(move |uri, index| {
        s(UiAction::PlayTrack {
            collection_uri: uri.to_string(),
            index: index.max(0) as usize,
        })
    });
    let s = send.clone();
    window.on_toggle_play(move || s(UiAction::TogglePlay));
    let s = send.clone();
    window.on_next(move || s(UiAction::Next));
    let s = send.clone();
    window.on_previous(move || s(UiAction::Previous));
    let s = send.clone();
    window.on_seek(move |fraction| {
        let duration = with_bridge(|b| {
            b.last
                .as_ref()
                .and_then(|st| st.playback.track.as_ref())
                .map(|t| t.duration_ms)
        })
        .flatten()
        .unwrap_or(0);
        s(UiAction::Seek {
            position_ms: (fraction.clamp(0.0, 1.0) * duration as f32) as u32,
        });
    });
    let s = send.clone();
    window.on_set_volume(move |percent| {
        s(UiAction::SetVolume {
            percent: percent.clamp(0, 100) as u8,
        })
    });
    let s = send.clone();
    window.on_toggle_shuffle(move || s(UiAction::ToggleShuffle));
    let s = send.clone();
    window.on_cycle_repeat(move || s(UiAction::CycleRepeat));
    let s = send.clone();
    window.on_touched(move || s(UiAction::Touch));
    let s = send.clone();
    window.on_key_pressed(move |text| s(UiAction::KeyPressed(text.to_string())));
    let s = send.clone();
    window.on_backspace(move || s(UiAction::Backspace));
    let s = send.clone();
    window.on_clear_search(move || s(UiAction::ClearSearch));
    let s = send.clone();
    window.on_open_keyboard(move || s(UiAction::OpenKeyboard));
    let s = send.clone();
    window.on_close_keyboard(move || s(UiAction::CloseKeyboard));
    let s = send.clone();
    window.on_set_search_filter(move |i| {
        s(UiAction::SetSearchFilter(
            crate::app::SearchFilter::from_index(i),
        ))
    });
    let s = send.clone();
    window.on_close_search(move || s(UiAction::CloseSearch));
    let s = send.clone();
    window.on_open_artist(move |uri| s(UiAction::OpenArtist(uri.to_string())));
    let s = send.clone();
    window.on_play_artist(move |uri| s(UiAction::PlayArtist(uri.to_string())));
    let s = send.clone();
    window.on_play_song(move |uri| s(UiAction::PlaySong(uri.to_string())));
    let s = send.clone();
    window.on_toggle_save_album(move |uri| s(UiAction::ToggleSaveAlbum(uri.to_string())));
    let s = send.clone();
    window.on_toggle_follow(move |uri| s(UiAction::ToggleFollow(uri.to_string())));
    let s = send.clone();
    window.on_pick_liked(move || s(UiAction::PickLiked));
    let s = send.clone();
    window.on_pick_album(move || s(UiAction::PickAlbum));
    let s = send.clone();
    window.on_rename_device(move || s(UiAction::RenameDevice));
    let s = send.clone();
    window.on_find_speakers(move || s(UiAction::FindSpeakers));
    let s = send.clone();
    window.on_power_off(move || s(UiAction::PowerOff));
    let s = send.clone();
    window.on_reconnect(move || s(UiAction::Reconnect));
    let s = send.clone();
    window.on_find_wifi(move || s(UiAction::FindWifi));
    let s = send.clone();
    window.on_install_update(move || s(UiAction::InstallUpdate));
    let s = send.clone();
    window.on_update_later(move || s(UiAction::UpdateLater));
    let s = send.clone();
    window.on_pick_wifi(move |name| s(UiAction::PickWifi(name.to_string())));
    let s = send.clone();
    window.on_toggle_name_shown(move || s(UiAction::ToggleTextShown));
    let s = send.clone();
    window.on_connect_speaker(move |address| s(UiAction::ConnectSpeaker(address.to_string())));
    let s = send.clone();
    window.on_choose_sonos(move |uuid| s(UiAction::ChooseSonos(uuid.to_string())));
    let s = send.clone();
    window.on_use_jack(move || s(UiAction::UseJack));
    let s = send.clone();
    window.on_forget_speaker(move || s(UiAction::ForgetSpeaker));
    let s = send.clone();
    window.on_toggle_list_view(move || s(UiAction::ToggleListView));
    let s = send.clone();
    window.on_open_book(move |id| s(UiAction::OpenBook(id.to_string())));
    let s = send.clone();
    window.on_home_pick_page(move |i| s(UiAction::HomePage(i.max(0) as usize)));
    let s = send.clone();
    window.on_home_tap_tile(move |id| s(UiAction::HomeTile(id.to_string())));
    let s = send.clone();
    window.on_home_tap_strip(move |id| s(UiAction::HomeStrip(id.to_string())));
    let s = send.clone();
    window.on_home_run_scene(move |id| s(UiAction::HomeScene(id.to_string())));
    let s = send.clone();
    window.on_home_bar_drag(move |l| s(UiAction::HomeBrightness(l.clamp(1, 100) as u8)));
    let s = send.clone();
    window.on_home_bar_release(move |l| s(UiAction::HomeBrightnessDone(l.clamp(1, 100) as u8)));
    let s = send.clone();
    window.on_home_bar_toggle(move || s(UiAction::HomeBarToggle));
    let s = send.clone();
    window.on_home_bar_close(move || s(UiAction::HomeBarClose));
    let s = send.clone();
    window.on_set_books_enabled(move |b| s(UiAction::SetBooksEnabled(b)));
    let s = send.clone();
    window.on_set_airplay(move |b| s(UiAction::SetAirPlay(b)));
    let s = send.clone();
    window.on_set_my_music(move |b| s(UiAction::SetMyMusic(b)));
    let s = send.clone();
    window.on_set_music_share(move |b| s(UiAction::SetMusicShare(b)));
    let s = send.clone();
    window.on_edit_books_server(move || s(UiAction::EditBooksServer));
    let s = send.clone();
    window.on_books_sign_in(move || s(UiAction::BooksSignIn));
    let s = send.clone();
    window.on_books_sign_out(move || s(UiAction::BooksSignOut));
    let s = send.clone();
    window.on_listen(move || s(UiAction::Listen));
    let s = send.clone();
    window.on_create_playlist(move || s(UiAction::NewEmptyPlaylist));
    let s = send.clone();
    window.on_find_for_section(move || s(UiAction::FindForSection));
    let s = send.clone();
    window.on_set_recent_songs(move |songs| s(UiAction::SetRecentSongs(songs)));
    let s = send.clone();
    window.on_play_recent(move |i| s(UiAction::PlayRecentSong(i.max(0) as usize)));
    let s = send.clone();
    window.on_set_theme(move |i| s(UiAction::SetTheme(i.max(0) as u32)));
    let s = send.clone();
    window.on_open_sleep_timer(move || s(UiAction::TapSleepTimer));
    let s = send.clone();
    window.on_set_sleep_length(move |minutes| s(UiAction::SetSleepLength(minutes.max(1) as u32)));
    let s = send.clone();
    window.on_open_album_artist(move |uri| s(UiAction::OpenAlbumArtist(uri.to_string())));
    let s = send.clone();
    window.on_open_playing_artist(move || s(UiAction::OpenPlayingArtist));
    let s = send.clone();
    window.on_toggle_like(move || s(UiAction::ToggleLike));
    let s = send.clone();
    window.on_keyboard_done(move || s(UiAction::KeyboardDone));
    let s = send.clone();
    window.on_open_picker(move |uri| s(UiAction::OpenPicker(uri.to_string())));
    let s = send.clone();
    window.on_close_picker(move || s(UiAction::ClosePicker));
    let s = send.clone();
    window.on_pick_playlist(move |uri| s(UiAction::PickPlaylist(uri.to_string())));
    let s = send.clone();
    window.on_new_playlist(move || s(UiAction::NewPlaylist));
    let s = send.clone();
    window.on_cancel_name(move || s(UiAction::CancelText));
    let s = send.clone();
    window.on_edit_playlist(move |uri| s(UiAction::EditPlaylist(uri.to_string())));
    let s = send.clone();
    window.on_finish_editing(move || s(UiAction::FinishEditing));
    let s = send.clone();
    window.on_rename_playlist(move || s(UiAction::RenamePlaylist));
    let s = send.clone();
    window.on_ask_delete(move || s(UiAction::AskDelete));
    let s = send.clone();
    window.on_confirm_delete_playlist(move || s(UiAction::ConfirmDelete));
    let s = send.clone();
    window.on_cancel_delete(move || s(UiAction::CancelDelete));
    let s = send.clone();
    window.on_remove_track(move |i| s(UiAction::RemoveTrack(i.max(0) as usize)));
    let s = send;
    window.on_move_track(move |from, to| {
        s(UiAction::MoveTrack {
            from: from.max(0) as usize,
            to: to.max(0) as usize,
        })
    });
}

impl Bridge {
    fn cover_arrived(&mut self, url: String, image: Image) {
        let single = self.covers.borrow_mut().insert(url.clone(), image);
        self.redraw_cover(&url);
        if single {
            self.render();
        }
    }

    /// If its row is on screen after all, redrawing it asks for the cover again.
    fn cover_skipped(&mut self, url: &str) {
        self.covers.borrow_mut().skipped(url);
        self.redraw_cover(url);
    }

    fn redraw_cover(&self, url: &str) {
        for tiles in [
            &self.tiles,
            &self.artist_albums,
            &self.picker_playlists,
            &self.recent_songs,
        ] {
            tiles.redraw_cover(url);
        }
        for rows in [&self.search_rows, &self.books_rows] {
            rows.redraw_cover(url);
        }
    }

    fn render(&mut self) {
        // Cheap: the lists in it are shared.
        let Some(state) = self.last.clone() else {
            return;
        };
        let Some(w) = self.window.upgrade() else {
            return;
        };
        w.set_clock(chrono::Local::now().format("%-I:%M").to_string().into());
        // While the screen is dim or off, only the clock shows. Any other change would redraw the
        // whole window for nothing; waking brings everything up to date.
        if state.display != DisplayMode::Active
            && self.shown.as_ref().map(|s| s.display) == Some(state.display)
        {
            w.set_show_clock(view::show_clock(&state));
            return;
        }
        let v = view::build_since(self.shown.as_ref(), &state);
        let shown = |url: &str| {
            [
                &self.tiles,
                &self.artist_albums,
                &self.picker_playlists,
                &self.recent_songs,
            ]
            .iter()
            .any(|m| m.has_cover(url))
                || [&self.search_rows, &self.books_rows]
                    .iter()
                    .any(|m| m.has_cover(url))
        };
        self.covers.borrow_mut().retry(Instant::now(), shown);
        self.covers.borrow_mut().begin_render();
        let single = |url: &Option<String>| self.covers.borrow_mut().single(url);

        w.set_screen(match v.screen {
            ScreenView::Grid => ScreenKind::Grid,
            ScreenView::Detail => ScreenKind::Detail,
            ScreenView::NowPlaying => ScreenKind::NowPlaying,
            ScreenView::Search => ScreenKind::Search,
            ScreenView::Artist => ScreenKind::Artist,
            ScreenView::Settings => ScreenKind::Settings,
            ScreenView::Books => ScreenKind::Books,
            ScreenView::Book => ScreenKind::Book,
            ScreenView::Home => ScreenKind::Home,
        });
        w.set_section(v.section.index());
        w.set_grid_title(v.grid_title.as_str().into());
        if !v.keep.grid {
            self.tiles.sync(v.grid);
        }
        w.set_grid_state(load_state(v.grid_status));
        w.set_grid_empty_text(v.grid_empty_text.as_str().into());

        if let Some(detail) = &v.detail {
            w.set_detail(detail.header.data(single(&detail.header.image_url)));
            if !v.keep.tracks {
                sync_tracks(&self.tracks, detail.tracks.iter().map(track_data).collect());
            }
            w.set_detail_state(load_state(detail.status));
            w.set_detail_editable(detail.editable);
            w.set_detail_editing(detail.editing);
            w.set_detail_can_add(detail.can_add);
            w.set_detail_summary(detail.summary.as_str().into());
            w.set_detail_saveable(detail.saveable);
            w.set_detail_saved(detail.saved);
            w.set_detail_artist_link(detail.artist_link);
        }

        let art = single(&large(&v.now.image_url));
        w.set_mini_visible(v.mini_visible);
        w.set_track_title(v.now.title.as_str().into());
        w.set_track_artists(v.now.artists.as_str().into());
        w.set_track_has_art(art.is_some());
        w.set_track_art(art.unwrap_or_default());
        w.set_playing(v.now.playing);
        w.set_loading(v.now.loading);
        w.set_progress(v.now.progress);
        w.set_position_text(v.now.position.as_str().into());
        w.set_duration_text(v.now.duration.as_str().into());
        w.set_volume(v.now.volume as i32);
        w.set_shuffle(v.now.shuffle);
        w.set_repeat(v.now.repeat.index());
        w.set_now_airplay(v.now.airplay);
        w.set_now_local(v.now.local);
        w.set_banner_at_bottom(v.banner_at_bottom);
        w.set_banner(v.banner.unwrap_or_default().into());
        w.set_voice_status(v.voice_status.as_str().into());
        w.set_voice_listening(v.voice_listening);
        w.set_voice_enabled(v.voice_enabled);
        w.set_display_mode(match v.display {
            DisplayMode::Active => 0,
            DisplayMode::Dim => 1,
            DisplayMode::Off => 2,
        });
        w.set_show_clock(v.show_clock);
        w.set_auth_needed(v.auth_needed);
        w.set_pairing_needed(v.pairing_needed);

        // Search rows and artist albums are built only while shown, so their covers are
        // requested only then.
        w.set_keyboard_open(v.keyboard);
        w.set_now_track_uri(v.now.track_uri.as_str().into());
        w.set_now_liked(v.now.liked);
        w.set_now_has_artist(v.now.has_artist);
        w.set_sleep_left(v.now.sleep_left.as_str().into());
        w.set_list_view(v.list_view);
        w.set_recent_chips(v.recent_chips);
        w.set_can_create_playlist(v.can_create_playlist);
        w.set_can_find(v.can_find);
        w.set_books_enabled(v.books_enabled);
        w.set_books_query(v.books.query.as_str().into());
        w.set_books_message(v.books.message.as_str().into());
        w.set_home_enabled(v.home_enabled);
        w.set_my_music_enabled(v.my_music_enabled);
        w.set_spotify(v.spotify);
        w.set_home_page(v.home.page as i32);
        w.set_home_banner(v.home.banner.as_str().into());
        sync(
            &self.home_pages,
            v.home.pages.iter().map(|p| p.as_str().into()).collect(),
        );
        sync(
            &self.home_tiles,
            v.home.tiles.iter().map(home_tile_data).collect(),
        );
        sync(
            &self.home_scenes,
            v.home
                .scenes
                .iter()
                .map(|sc| HomeSceneData {
                    id: sc.id.as_str().into(),
                    name: sc.name.as_str().into(),
                    ran: sc.ran,
                    enabled: sc.enabled,
                })
                .collect(),
        );
        w.set_home_bar_visible(v.home.bar.is_some());
        if let Some(bar) = &v.home.bar {
            w.set_home_bar_name(bar.name.as_str().into());
            w.set_home_bar_level_text(bar.level_text.as_str().into());
            w.set_home_bar_level(i32::from(bar.level));
            w.set_home_bar_on(bar.on);
        }
        if v.screen == ScreenView::Books && !v.keep.books {
            w.set_books_state(load_state(v.books.status));
            self.books_rows.sync(v.books.rows);
        }
        if let Some(book) = &v.book {
            let cover = single(&large(&book.cover_url));
            w.set_book_title(book.title.as_str().into());
            w.set_book_author(book.author.as_str().into());
            w.set_book_narrator(book.narrator.as_str().into());
            w.set_book_has_cover(cover.is_some());
            w.set_book_cover(cover.unwrap_or_default());
            w.set_book_info(book.info.as_str().into());
            w.set_book_state(load_state(book.status));
            let chapters: Vec<ChapterData> = book
                .chapters
                .iter()
                .map(|(title, start)| ChapterData {
                    title: title.as_str().into(),
                    start: start.as_str().into(),
                })
                .collect();
            sync(&self.book_chapters, chapters);
        }
        let s = &v.settings;
        w.set_books_url(s.books_url.as_str().into());
        w.set_books_user(s.books_user.as_str().into());
        w.set_books_settings_message(s.books_message.as_str().into());
        w.set_airplay_available(s.airplay_available);
        w.set_airplay_enabled(s.airplay_enabled);
        w.set_music_share_available(s.music_share_available);
        w.set_music_share_on(s.music_share_on);
        w.set_recent_songs(v.recent_songs);
        if v.recent_songs && v.recent_chips && !v.keep.recent_songs {
            let now = chrono::Local::now();
            let rows = v
                .recent_song_rows
                .iter()
                .enumerate()
                .map(|(i, r)| TileView {
                    // The index into history, for PlayRecentSong.
                    uri: i.to_string(),
                    title: r.title.clone(),
                    subtitle: format!("{} · {}", r.artists, played_ago(r.played_at, now)),
                    image_url: r.image_url.clone(),
                })
                .collect();
            self.recent_songs.sync(rows);
        }
        w.global::<Theme>().set_scheme(v.theme as i32);
        w.set_picker_open(v.picker.is_some());
        if let Some(picker) = &v.picker {
            self.picker_playlists.sync(picker.playlists.clone());
            w.set_picker_album(picker.album.as_deref().unwrap_or_default().into());
        }
        w.set_name_open(v.text_entry.is_some());
        if let Some(entry) = &v.text_entry {
            w.set_name_title(entry.title.as_str().into());
            w.set_name_text(entry.text.as_str().into());
            w.set_name_placeholder(entry.placeholder.as_str().into());
            w.set_name_note(entry.note.as_str().into());
            w.set_name_show_label(entry.show_label.as_str().into());
            w.set_name_save_label(entry.save_label.as_str().into());
        }
        w.set_confirm_delete(
            v.confirm_delete
                .as_deref()
                .map(|name| {
                    if name.is_empty() {
                        "this playlist"
                    } else {
                        name
                    }
                })
                .unwrap_or_default()
                .into(),
        );
        w.set_search_query(v.search.query.as_str().into());
        w.set_search_filter(v.search.filter.index());
        if v.screen == ScreenView::Search && !v.keep.search {
            w.set_search_state(load_state(v.search.status));
            w.set_search_note(v.search.note.as_str().into());
            self.search_rows.sync(v.search.rows);
        }
        if let Some(artist) = v.artist.as_ref().filter(|_| v.screen == ScreenView::Artist) {
            w.set_artist(artist.header.data(single(&artist.header.image_url)));
            self.artist_albums.sync(artist.albums.clone());
            w.set_artist_state(load_state(artist.status));
            w.set_artist_followed(artist.followed);
            w.set_artist_back_label(artist.back_label.as_str().into());
        }
        let s = &v.settings;
        w.set_account_name(s.account_name.as_str().into());
        w.set_account_id(s.account_id.as_str().into());
        w.set_device_name(s.device_name.as_str().into());
        w.set_output_name(s.output.as_str().into());
        w.set_on_speaker(s.on_speaker);
        w.set_speaker_connected(s.speaker_connected);
        w.set_bluetooth(s.bluetooth);
        w.set_scanning(s.scanning);
        w.set_settings_message(s.message.as_str().into());
        w.set_sleep_minutes(s.sleep_minutes as i32);
        w.set_bluetooth_note(s.bluetooth_note.as_str().into());
        w.set_restarting(s.restarting);
        w.set_temperature(s.temperature.as_str().into());
        w.set_temperature_hot(s.temperature_hot);
        w.set_wifi(s.wifi.as_str().into());
        w.set_wifi_weak(s.wifi_weak);
        w.set_wifi_picker(s.wifi_picker);
        w.set_wifi_searching(s.wifi_searching);
        w.set_wifi_joining(s.wifi_joining);
        w.set_wifi_message(s.wifi_message.as_str().into());
        let networks: Vec<SpeakerRowData> = s
            .wifi_networks
            .iter()
            .map(|r| SpeakerRowData {
                address: r.address.as_str().into(),
                name: r.name.as_str().into(),
                status: r.status.as_str().into(),
            })
            .collect();
        sync(&self.wifi_networks, networks);
        w.set_powering_off(s.powering_off);
        w.set_update_version(s.update_version.as_str().into());
        w.set_update_message(s.update_message.as_str().into());
        w.set_updating(s.updating);
        w.set_update_waiting(s.update_waiting);
        w.set_update_question(v.update_question.as_deref().unwrap_or_default().into());
        let speakers: Vec<SpeakerRowData> = s
            .speakers
            .iter()
            .map(|r| SpeakerRowData {
                address: r.address.as_str().into(),
                name: r.name.as_str().into(),
                status: r.status.as_str().into(),
            })
            .collect();
        sync(&self.speakers, speakers);
        w.set_on_sonos(s.on_sonos);
        let rooms: Vec<SpeakerRowData> = s
            .sonos_rooms
            .iter()
            .map(|r| SpeakerRowData {
                address: r.address.as_str().into(),
                name: r.name.as_str().into(),
                status: r.status.as_str().into(),
            })
            .collect();
        sync(&self.sonos_rooms, rooms);
        self.shown = Some(state);
    }
}

/// "just now", "12 min ago", "3 h ago", "Yesterday", or a date like "Oct 2".
fn played_ago(played_at: i64, now: chrono::DateTime<chrono::Local>) -> String {
    use chrono::TimeZone;
    let Some(then) = chrono::Local.timestamp_opt(played_at, 0).single() else {
        return String::new();
    };
    let minutes = (now - then).num_minutes();
    if minutes < 1 {
        "just now".into()
    } else if minutes < 60 {
        format!("{minutes} min ago")
    } else if minutes < 24 * 60 && then.date_naive() == now.date_naive() {
        format!("{} h ago", minutes / 60)
    } else if now.date_naive().pred_opt() == Some(then.date_naive()) {
        "Yesterday".into()
    } else {
        then.format("%b %-d").to_string()
    }
}

impl CoverRow for SearchRowView {
    type Data = SearchRowData;

    fn cover(&self) -> &Option<String> {
        &self.image_url
    }

    fn data(&self, image: Option<Image>) -> SearchRowData {
        SearchRowData {
            kind: match self.kind {
                RowKind::Header => 0,
                RowKind::Song => 1,
                RowKind::Album => 2,
                RowKind::Artist => 3,
                RowKind::Playlist => 4,
                RowKind::Book => 5,
            },
            title: self.title.as_str().into(),
            subtitle: self.subtitle.as_str().into(),
            has_image: image.is_some(),
            image: image.unwrap_or_default(),
            uri: self.uri.as_str().into(),
        }
    }
}

impl CoverRow for TileView {
    type Data = TileData;

    fn cover(&self) -> &Option<String> {
        &self.image_url
    }

    fn data(&self, image: Option<Image>) -> TileData {
        TileData {
            uri: self.uri.as_str().into(),
            title: self.title.as_str().into(),
            subtitle: self.subtitle.as_str().into(),
            has_image: image.is_some(),
            image: image.unwrap_or_default(),
        }
    }
}

fn track_data(t: &TrackRowView) -> TrackData {
    TrackData {
        uri: t.uri.as_str().into(),
        title: t.title.as_str().into(),
        artists: t.artists.as_str().into(),
        duration: t.duration.as_str().into(),
        current: t.current,
    }
}

fn load_state(status: LoadStatus) -> LoadState {
    match status {
        LoadStatus::Loading => LoadState::Loading,
        LoadStatus::Empty => LoadState::Empty,
        LoadStatus::Failed => LoadState::Failed,
        LoadStatus::Forbidden => LoadState::Forbidden,
        LoadStatus::Limited => LoadState::Limited,
        LoadStatus::Ready => LoadState::Ready,
    }
}

fn home_tile_data(t: &view::HomeTileView) -> HomeTileData {
    HomeTileData {
        id: t.id.as_str().into(),
        name: t.name.as_str().into(),
        line: t.line.as_str().into(),
        icon: match t.icon {
            HomeIcon::Light => 0,
            HomeIcon::Plug => 1,
            HomeIcon::Fan => 2,
            HomeIcon::Group => 3,
        },
        on: t.on,
        split: t.split,
        strip: t.strip.as_str().into(),
        level: i32::from(t.level),
        selected: t.selected,
        enabled: t.enabled,
    }
}

/// Like `sync`, but when the rest of the same list arrives, it's added below the songs already
/// there, so the list doesn't move under a finger.
fn sync_tracks(model: &VecModel<TrackData>, mut rows: Vec<TrackData>) {
    let before = model.row_count();
    let continues = before > 0
        && before < rows.len()
        && [0, before - 1]
            .iter()
            .all(|&i| model.row_data(i).is_some_and(|old| old.uri == rows[i].uri));
    if continues {
        let rest = rows.split_off(before);
        sync(model, rows);
        model.extend(rest);
    } else {
        sync(model, rows);
    }
}

/// Updates only changed rows so scroll positions and images don't reset.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() != rows.len() {
        model.set_vec(rows);
        return;
    }
    for (i, row) in rows.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&row) {
            model.set_row_data(i, row);
        }
    }
}
