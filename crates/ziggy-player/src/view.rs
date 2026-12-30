//! Turns `AppState` into plain display data. No Slint types here, so it is unit-testable.

use std::sync::Arc;

use crate::app::{
    AppState, DisplayMode, Notice, PlayStatus, Screen, SearchFilter, Slot, TextPurpose,
};
use crate::library::matching::matches;
use crate::model::{Collection, LIKED_URI, Repeat, Section, Track, liked_collection};
use crate::music::index::{ALBUM_PREFIX, is_local};

/// Library matches shown per kind before the catalog results.
const LIBRARY_MATCHES: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenView {
    Grid,
    Detail,
    NowPlaying,
    Search,
    Artist,
    Settings,
    Books,
    Book,
    Home,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadStatus {
    Loading,
    Empty,
    Failed,
    /// Spotify won't list it for this app, though playing it works.
    Forbidden,
    /// Spotify is rate-limiting it for now.
    Limited,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Header,
    Song,
    Album,
    Artist,
    Playlist,
    Book,
}

/// One line of search results: a group header or a result.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchRowView {
    pub kind: RowKind,
    pub title: String,
    pub subtitle: String,
    pub image_url: Option<String>,
    pub uri: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchView {
    pub query: String,
    pub keyboard: bool,
    pub rows: Vec<SearchRowView>,
    pub status: LoadStatus,
    /// Shown under library matches when the Spotify search could not run.
    pub note: String,
    pub filter: SearchFilter,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistView {
    pub header: TileView,
    pub albums: Vec<TileView>,
    pub status: LoadStatus,
    pub followed: bool,
    /// "Artists" when drilled down from the Artists list; empty otherwise.
    pub back_label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileView {
    pub uri: String,
    pub title: String,
    pub subtitle: String,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackRowView {
    pub uri: String,
    pub title: String,
    pub artists: String,
    pub duration: String,
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetailView {
    pub header: TileView,
    pub status: LoadStatus,
    pub tracks: Vec<TrackRowView>,
    /// The signed-in account owns this playlist.
    pub editable: bool,
    pub editing: bool,
    /// Rows offer "add to playlist": on albums and Liked Songs, not on playlists.
    pub can_add: bool,
    /// For example "23 songs · 1 hr 12 min"; empty until the songs load.
    pub summary: String,
    /// An album, which can be saved to or removed from the library.
    pub saveable: bool,
    pub saved: bool,
    /// The artist name under an album's title opens the artist (Back inside a drill-down).
    pub artist_link: bool,
}

/// The Home screen: one page of Home Assistant controls.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HomeView {
    pub pages: Vec<String>,
    pub page: usize,
    pub tiles: Vec<HomeTileView>,
    pub scenes: Vec<HomeSceneView>,
    /// Why the controls don't work right now; empty when they do.
    pub banner: String,
    /// The brightness bar, while a light is selected.
    pub bar: Option<HomeBarView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HomeTileView {
    pub id: String,
    pub name: String,
    /// Under the name: the room on a mixed page, the state of a switch, a group's size, or why
    /// it can't be used.
    pub line: String,
    pub icon: HomeIcon,
    pub on: bool,
    /// Lights have a brightness strip on the right.
    pub split: bool,
    /// "Off", or the brightness: "70%".
    pub strip: String,
    /// How bright the strip is drawn, 0-100; 0 while off.
    pub level: u8,
    pub selected: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeIcon {
    Light,
    Plug,
    Fan,
    /// A light group.
    Group,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HomeSceneView {
    pub id: String,
    pub name: String,
    pub ran: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HomeBarView {
    pub name: String,
    /// 0-100; 0 while off.
    pub level: u8,
    pub level_text: String,
    pub on: bool,
}

/// A scene's name without the room it's in: "Mud room Dimmed" on the "Mud room" page → "Dimmed".
/// The first room that starts the name, followed by a space, is taken off; a name that is only
/// the room stays whole.
fn without_room(name: &str, rooms: &[&str]) -> String {
    for room in rooms.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
        let end = name
            .char_indices()
            .nth(room.chars().count())
            .map_or(name.len(), |(i, _)| i);
        let (head, rest) = name.split_at(end);
        if head.to_lowercase() != room.to_lowercase() || !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim();
        let mut chars = rest.chars();
        match chars.next() {
            Some(c) if c.is_lowercase() => return c.to_uppercase().chain(chars).collect(),
            Some(_) => return rest.to_string(),
            None => {}
        }
    }
    name.to_string()
}

fn home(state: &AppState) -> HomeView {
    use crate::app::HomeLink;
    use crate::home::types::Domain;
    let h = &state.home;
    let Some(page) = h.pages.get(h.page) else {
        return HomeView::default();
    };
    let connected = h.link == HomeLink::Connected;
    let ha_name = |c: &crate::home::types::Control| h.ha_name(&c.entity_id);
    let name_of = |c: &crate::home::types::Control| h.name_of(c);
    // The page already says which room it is, so scene buttons leave it out.
    let scene_name = |c: &crate::home::types::Control| {
        c.name.clone().unwrap_or_else(|| {
            let area = h.areas.get(&c.entity_id).map_or("", String::as_str);
            without_room(&ha_name(c), &[&page.name, area])
        })
    };
    let rooms: std::collections::HashSet<&String> = page
        .tiles
        .iter()
        .filter_map(|c| h.areas.get(&c.entity_id))
        .collect();
    let mixed = rooms.len() > 1;
    let mut tiles: Vec<HomeTileView> = page
        .tiles
        .iter()
        .map(|c| {
            let state = h.entities.get(&c.entity_id);
            let light = c.domain == Domain::Light;
            let members = if light {
                state.map_or(0, |s| s.members)
            } else {
                0
            };
            let room = if mixed {
                h.areas.get(&c.entity_id).cloned()
            } else {
                None
            };
            let (line, enabled) = match state {
                _ if h.missing.contains(&c.entity_id) => ("Not in Home Assistant".into(), false),
                None => (String::new(), false),
                Some(s) if !s.available() => ("Unavailable".into(), false),
                Some(_) => (String::new(), connected),
            };
            // Only what Home Assistant can confirm right now shows as on.
            let shown = enabled && state.is_some_and(|s| s.is_on());
            let words = if shown { "On" } else { "Off" };
            let count = match members {
                1 => "1 light".to_string(),
                n => format!("{n} lights"),
            };
            let line = match room {
                _ if !line.is_empty() => line,
                Some(r) if members > 0 => format!("{r} · {count}"),
                None if members > 0 => count,
                room if light || !enabled => room.unwrap_or_default(),
                Some(r) => format!("{r} · {words}"),
                None => words.into(),
            };
            let percent = state.and_then(|s| s.percent());
            HomeTileView {
                id: c.entity_id.clone(),
                name: name_of(c),
                line,
                icon: match c.domain {
                    _ if members > 0 => HomeIcon::Group,
                    Domain::Fan => HomeIcon::Fan,
                    Domain::Switch => HomeIcon::Plug,
                    _ => HomeIcon::Light,
                },
                on: shown,
                split: light,
                strip: match percent {
                    _ if !shown => "Off".into(),
                    Some(pct) => format!("{pct}%"),
                    None => "On".into(),
                },
                level: if shown { percent.unwrap_or(100) } else { 0 },
                selected: h.selected.as_deref() == Some(c.entity_id.as_str()),
                enabled,
            }
        })
        .collect();
    // Groups first; otherwise the config's order.
    tiles.sort_by_key(|t| t.icon != HomeIcon::Group);
    let scenes = page
        .scenes
        .iter()
        .map(|c| HomeSceneView {
            id: c.entity_id.clone(),
            name: scene_name(c),
            ran: h.ran.as_ref().is_some_and(|(id, _)| id == &c.entity_id),
            enabled: connected
                && !h.missing.contains(&c.entity_id)
                && h.entities.get(&c.entity_id).is_none_or(|s| s.available()),
        })
        .collect();
    let bar = h.selected.as_ref().and_then(|id| {
        let s = h.entities.get(id)?;
        let control = page.tiles.iter().find(|c| &c.entity_id == id)?;
        let on = s.is_on();
        Some(HomeBarView {
            name: name_of(control),
            level: if on { s.percent().unwrap_or(100) } else { 0 },
            level_text: match s.percent() {
                _ if !on => "Off".into(),
                Some(pct) => format!("{pct}%"),
                None => "On".into(),
            },
            on,
        })
    });
    HomeView {
        pages: h.pages.iter().map(|p| p.name.clone()).collect(),
        page: h.page,
        tiles,
        scenes,
        banner: match h.link {
            HomeLink::Connected | HomeLink::Connecting => String::new(),
            HomeLink::Unreachable => "Can't reach Home Assistant. Trying again…".into(),
            HomeLink::Refused => {
                "Home Assistant refused Ziggy's sign-in. Run `ziggy config`.".into()
            }
            HomeLink::NoToken => {
                "Ziggy has no Home Assistant token yet. Run `ziggy config`.".into()
            }
        },
        bar,
    }
}

/// The Books screen: Continue listening, then every book, filtered as you type.
#[derive(Debug, Clone, PartialEq)]
pub struct BooksView {
    pub query: String,
    pub keyboard: bool,
    pub rows: Vec<SearchRowView>,
    pub status: LoadStatus,
    /// Why there are no books: not signed in, or a server problem.
    pub message: String,
}

/// A book's page.
#[derive(Debug, Clone, PartialEq)]
pub struct BookView {
    pub id: String,
    pub title: String,
    pub author: String,
    pub narrator: String,
    pub cover_url: Option<String>,
    /// "5 h 12 min · 2 h 3 min left" or "5 h 12 min · Finished".
    pub info: String,
    pub description: String,
    /// (title, start as "1:02:03").
    pub chapters: Vec<(String, String)>,
    pub status: LoadStatus,
}

/// "5 h 12 min", "48 min".
pub fn fmt_duration(secs: f64) -> String {
    let minutes = (secs / 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// "1:02:03" or "2:03".
fn fmt_clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn book_progress_text(
    duration_secs: f64,
    progress: Option<&crate::audiobooks::types::BookProgress>,
) -> String {
    match progress {
        Some(p) if p.finished => "Finished".into(),
        Some(p) if p.current_secs > 0.0 => {
            format!("{} left", fmt_duration(duration_secs - p.current_secs))
        }
        _ => fmt_duration(duration_secs),
    }
}

fn book_row(
    book: &crate::audiobooks::types::BookSummary,
    progress: Option<&crate::audiobooks::types::BookProgress>,
) -> SearchRowView {
    SearchRowView {
        kind: RowKind::Book,
        title: book.title.clone(),
        subtitle: format!(
            "{} · {}",
            book.author,
            book_progress_text(book.duration_secs, progress)
        ),
        image_url: book
            .has_cover
            .then(|| crate::images::book_cover_url(&book.id)),
        uri: book.id.clone(),
    }
}

/// With `keep`, the rows are left out, and the status that depends on them is meaningless.
fn books_view(state: &AppState, keep: bool) -> BooksView {
    let b = &state.books;
    let query = b.query.trim();
    let mut rows = Vec::new();
    if let Some(library) = b.library.data.as_ref().filter(|_| !keep) {
        let row = |book| book_row(book, library.progress.get(&book.id));
        if query.is_empty() {
            let continuing: Vec<SearchRowView> = library
                .continue_ids
                .iter()
                .filter_map(|id| library.books.iter().find(|b| &b.id == id))
                .map(row)
                .collect();
            if !continuing.is_empty() {
                rows.push(header_row("Continue listening"));
                rows.extend(continuing);
            }
            rows.push(header_row("All books"));
            rows.extend(library.books.iter().map(row));
        } else {
            rows.extend(
                library
                    .books
                    .iter()
                    .filter(|book| {
                        matches(
                            &format!(
                                "{} {} {} {}",
                                book.title, book.author, book.narrator, book.series
                            ),
                            query,
                        )
                    })
                    .map(row),
            );
        }
    }
    let message = if b.username.is_none() {
        "Sign in to Audiobookshelf in Settings to see your books.".to_string()
    } else {
        b.message.clone().unwrap_or_default()
    };
    BooksView {
        query: b.query.clone(),
        keyboard: state.keyboard_open && state.screen == Screen::Books,
        status: if b.username.is_none() || (rows.is_empty() && !query.is_empty()) {
            LoadStatus::Empty
        } else {
            slot_status(&b.library, |l| l.books.is_empty())
        },
        rows,
        message,
    }
}

fn book_view(state: &AppState) -> Option<BookView> {
    let Screen::Book(id) = &state.screen else {
        return None;
    };
    let b = &state.books;
    let slot = b.details.get(id);
    let summary = b
        .library
        .data
        .as_ref()
        .and_then(|l| l.books.iter().find(|x| &x.id == id).cloned());
    let (detail, progress) = match slot.and_then(|s| s.data.as_deref()) {
        Some((detail, progress)) => (Some(detail.clone()), *progress),
        None => (None, None),
    };
    let summary = detail.as_ref().map(|d| d.summary.clone()).or(summary)?;
    let progress = progress.or_else(|| {
        b.library
            .data
            .as_ref()
            .and_then(|l| l.progress.get(id).copied())
    });
    let length = fmt_duration(summary.duration_secs);
    let left = book_progress_text(summary.duration_secs, progress.as_ref());
    Some(BookView {
        id: id.clone(),
        title: summary.title.clone(),
        author: summary.author.clone(),
        narrator: summary.narrator.clone(),
        cover_url: summary
            .has_cover
            .then(|| crate::images::book_cover_url(&summary.id)),
        info: if left == length {
            length
        } else {
            format!("{length} · {left}")
        },
        description: detail
            .as_ref()
            .map(|d| d.description.clone())
            .unwrap_or_default(),
        chapters: detail
            .map(|d| {
                d.chapters
                    .iter()
                    .map(|c| (c.title.clone(), fmt_clock(c.start_secs)))
                    .collect()
            })
            .unwrap_or_default(),
        status: match slot {
            Some(Slot { data: Some(_), .. }) => LoadStatus::Ready,
            Some(Slot { failed: true, .. }) => LoadStatus::Failed,
            _ => LoadStatus::Loading,
        },
    })
}

/// One song in Recent's Songs view.
#[derive(Debug, Clone, PartialEq)]
pub struct RecentSongView {
    pub title: String,
    pub artists: String,
    pub image_url: Option<String>,
    /// Unix seconds; the UI turns it into "12 min ago".
    pub played_at: i64,
}

/// A Bluetooth speaker found by a scan.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeakerRowView {
    pub address: String,
    pub name: String,
    /// "Connecting…", "In use", "Paired" or empty.
    pub status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsView {
    pub account_name: String,
    pub account_id: String,
    pub device_name: String,
    /// "Headphone jack" or the speaker's name.
    pub output: String,
    pub on_speaker: bool,
    /// A Sonos room plays instead of this device.
    pub on_sonos: bool,
    /// Sonos rooms found by the last scan.
    pub sonos_rooms: Vec<SpeakerRowView>,
    pub speaker_connected: bool,
    pub bluetooth: bool,
    pub scanning: bool,
    pub speakers: Vec<SpeakerRowView>,
    /// A line under the speaker list: a failure or "Restarting…".
    pub message: String,
    /// The sleep timer's length in minutes.
    pub sleep_minutes: u32,
    /// Why there's no Bluetooth, shown instead of the speaker buttons.
    pub bluetooth_note: String,
    pub books_enabled: bool,
    pub books_url: String,
    /// Signed in to Audiobookshelf as; empty when signed out.
    pub books_user: String,
    /// "Signing in…" or a problem.
    pub books_message: String,
    pub restarting: bool,
    /// "47°C", or empty when this computer doesn't report a temperature.
    pub temperature: String,
    /// Warm enough to mention (70°C or more).
    pub temperature_hot: bool,
    /// "Wi-Fi 46Brewer · 5 GHz · 66%", "No Wi-Fi", or empty when this computer doesn't report it.
    pub wifi: String,
    /// No Wi-Fi, or a signal weak enough to drop out.
    pub wifi_weak: bool,
    /// Wi-Fi networks can be listed and joined here.
    pub wifi_picker: bool,
    pub wifi_searching: bool,
    /// A network is being joined, so another can't be picked.
    pub wifi_joining: bool,
    /// Networks found by the last search; `address` is the key.
    pub wifi_networks: Vec<SpeakerRowView>,
    /// A line under the networks: how the last search or join went.
    pub wifi_message: String,
    /// A newer version that can be installed; empty when there's none.
    pub update_version: String,
    /// How the last try at updating went, or what updating does.
    pub update_message: String,
    pub updating: bool,
    /// Shows a dot on Settings in the left-hand menu.
    pub update_waiting: bool,
    /// Turn off was confirmed.
    pub powering_off: bool,
    /// AirPlay can run here, so Settings offers it.
    pub airplay_available: bool,
    pub airplay_enabled: bool,
    /// My music is on.
    pub my_music: bool,
    /// The shared music folder can be switched here, and whether it's on.
    pub music_share_available: bool,
    pub music_share_on: bool,
    /// False on a card-only player: no Spotify account card.
    pub spotify: bool,
}

/// Below this, music can stall and the connection can drop.
const WEAK_WIFI: u8 = 40;

/// The add-to-playlist picker: the user's own playlists.
#[derive(Debug, Clone, PartialEq)]
pub struct PickerView {
    pub playlists: Vec<TileView>,
    /// The song's Spotify album, offered as "Save album to Albums".
    pub album: Option<String>,
}

/// The name dialog for a new or renamed playlist.
#[derive(Debug, Clone, PartialEq)]
pub struct TextEntryView {
    pub title: String,
    pub text: String,
    /// What an empty field says.
    pub placeholder: String,
    /// A line under the field: why it's being asked again.
    pub note: String,
    /// "Show" or "Hide" for a password that can be shown; empty for no button.
    pub show_label: String,
    /// The button that finishes: "Save", or "Join" for a Wi-Fi password.
    pub save_label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NowView {
    /// The playing song, for adding it to a playlist; empty when unknown.
    pub track_uri: String,
    /// The artist name can open the artist's page.
    pub has_artist: bool,
    /// Minutes left on the sleep timer, as "28 min"; empty when it's off.
    pub sleep_left: String,
    /// The playing song is in Liked Songs.
    pub liked: bool,
    pub title: String,
    pub artists: String,
    pub image_url: Option<String>,
    pub playing: bool,
    pub loading: bool,
    pub progress: f32,
    pub position: String,
    pub duration: String,
    pub volume: u8,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// A phone or computer plays here over AirPlay: no seeking, shuffle or repeat.
    pub airplay: bool,
    /// The song is from the card: no liking or adding it to a playlist.
    pub local: bool,
}

/// Lists that are already on screen as they should be, or aren't on screen. Their rows are left
/// out of the `View`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Keep {
    pub grid: bool,
    pub tracks: bool,
    pub search: bool,
    pub books: bool,
    pub recent_songs: bool,
}

impl Keep {
    /// `shown` is what the screen was last updated to. Library data is shared and copied before
    /// it changes, so the same data means the same rows.
    fn since(shown: &AppState, state: &AppState) -> Keep {
        let same_screen = shown.screen == state.screen;
        let section = |s| {
            let data = |state: &AppState| state.sections.get(&s).and_then(|x| x.data.clone());
            same_data(&data(shown), &data(state))
        };
        let tracks = |uri: &str| {
            let data = |state: &AppState| state.tracks.get(uri).and_then(|x| x.data.clone());
            same_data(&data(shown), &data(state))
        };
        let playing = |state: &AppState| state.playback.track.as_ref().map(|t| t.uri.clone());
        Keep {
            grid: match &state.screen {
                Screen::Grid(s) => same_screen && section(*s),
                _ => true,
            },
            tracks: match &state.screen {
                Screen::Detail(uri) => {
                    same_screen && tracks(uri) && playing(shown) == playing(state)
                }
                _ => true,
            },
            search: state.screen != Screen::Search
                || (same_screen
                    && shown.search == state.search
                    && shown.online == state.online
                    && section(Section::Albums)
                    && section(Section::Playlists)
                    && tracks(LIKED_URI)),
            books: state.screen != Screen::Books
                || (same_screen
                    && shown.books.query == state.books.query
                    && shown.books.username == state.books.username
                    && shown.books.message == state.books.message
                    && shown.books.library.loading == state.books.library.loading
                    && shown.books.library.failed == state.books.library.failed
                    && same_data(&shown.books.library.data, &state.books.library.data)),
            recent_songs: state.screen != Screen::Grid(Section::Recent)
                || !state.recent_songs
                || (same_screen
                    && shown.recent_songs
                    && same_data(&shown.history, &state.history)
                    // The rows say how many minutes ago.
                    && shown.now_ms / 60_000 == state.now_ms / 60_000),
        }
    }
}

fn same_data<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub keep: Keep,
    pub screen: ScreenView,
    pub section: Section,
    pub grid_title: String,
    pub grid: Vec<TileView>,
    pub grid_status: LoadStatus,
    /// What an empty grid says.
    pub grid_empty_text: String,
    pub detail: Option<DetailView>,
    pub now: NowView,
    pub mini_visible: bool,
    pub banner: Option<String>,
    /// Voice replies show at the bottom, where "Listening…" was.
    pub banner_at_bottom: bool,
    /// "Listening…" or "Working on it…" during a voice request; empty otherwise.
    pub voice_status: String,
    pub voice_listening: bool,
    /// Voice control is set up, so the microphone button shows.
    pub voice_enabled: bool,
    pub display: DisplayMode,
    /// The dim screen shows a clock, except while falling asleep to a sleep timer.
    pub show_clock: bool,
    pub auth_needed: bool,
    /// The player waits to be picked in a Spotify app; the screen says how, by its name.
    pub pairing_needed: bool,
    pub search: SearchView,
    pub artist: Option<ArtistView>,
    pub picker: Option<PickerView>,
    pub text_entry: Option<TextEntryView>,
    /// Name of the playlist the delete confirmation asks about.
    pub confirm_delete: Option<String>,
    /// The on-screen keyboard is up, for search or a name.
    pub keyboard: bool,
    /// Collection screens show a list instead of tiles.
    pub list_view: bool,
    /// Colour scheme index.
    pub theme: u32,
    /// The rail shows Books.
    pub books_enabled: bool,
    pub books: BooksView,
    pub book: Option<BookView>,
    /// The rail shows Home.
    pub home_enabled: bool,
    /// The rail shows My music: it's turned on, or there's no Spotify.
    pub my_music_enabled: bool,
    /// The rail shows Spotify's sections.
    pub spotify: bool,
    pub home: HomeView,
    /// Playlists shows a button to make a new, empty playlist.
    pub can_create_playlist: bool,
    /// Albums and Artists: a plus that opens search for that kind.
    pub can_find: bool,
    /// Recent's chips (albums and playlists, or songs) show on its screen.
    pub recent_chips: bool,
    pub recent_songs: bool,
    /// Recent songs from this device's history, newest first, while Songs is picked.
    pub recent_song_rows: Vec<RecentSongView>,
    pub settings: SettingsView,
    /// The version the update question offers; None while there's nothing to ask.
    pub update_question: Option<String>,
}

pub fn fmt_ms(ms: u32) -> String {
    let secs = ms / 1000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// No clock while falling asleep to a sleep timer.
pub fn show_clock(state: &AppState) -> bool {
    state.sleep_ends_ms.is_none()
}

/// Everything, for a screen that shows nothing yet.
pub fn build(state: &AppState) -> View {
    build_since(None, state)
}

/// What to change on a screen that shows `shown`: see `Keep`. A page that isn't on screen is
/// left out too, and built in full when it's opened.
pub fn build_since(shown: Option<&AppState>, state: &AppState) -> View {
    let keep = shown.map_or(Keep::default(), |shown| Keep::since(shown, state));
    let hidden = |on_screen: bool| shown.is_some() && !on_screen;
    let screen = match state.screen {
        Screen::Grid(_) => ScreenView::Grid,
        Screen::Detail(_) => ScreenView::Detail,
        Screen::NowPlaying => ScreenView::NowPlaying,
        Screen::Search => ScreenView::Search,
        Screen::Artist(_) => ScreenView::Artist,
        Screen::Settings => ScreenView::Settings,
        Screen::Books => ScreenView::Books,
        Screen::Book(_) => ScreenView::Book,
        Screen::Home => ScreenView::Home,
    };
    let grid_section = match state.screen {
        Screen::Grid(section) => section,
        _ if matches!(
            state.section,
            Section::Liked | Section::Search | Section::Settings
        ) =>
        {
            Section::Playlists
        }
        _ => state.section,
    };
    let grid_slot = state.sections.get(&grid_section);
    let grid = grid_slot
        .filter(|_| !keep.grid)
        .and_then(|slot| slot.data.as_ref())
        .map(|items| items.iter().map(tile).collect())
        .unwrap_or_default();
    let pb = &state.playback;
    let has_playback =
        pb.track.is_some() || pb.context_uri.is_some() || state.airplay.session.is_some();
    let keyboard = state.keyboard_open || state.text_entry.is_some();

    View {
        keep,
        screen,
        section: state.section,
        grid_title: grid_section.title().to_string(),
        grid,
        grid_status: match grid_slot.and_then(|slot| slot.data.as_ref()) {
            // An empty My music says how to add music; other sections are never empty.
            Some(items) if items.is_empty() && grid_section == Section::MyMusic => {
                LoadStatus::Empty
            }
            _ => status(grid_slot),
        },
        grid_empty_text: match grid_section {
            Section::MyMusic if state.music_share.on => {
                "No music on this player yet. Copy some into its shared Music folder, or use ziggy music add from your computer."
            }
            Section::MyMusic => {
                "No music on this player yet. Add some with ziggy music add from your computer, or turn on the shared folder in Settings."
            }
            Section::Albums => "No saved albums yet. Tap + to find some.",
            Section::Artists => "No artists followed yet. Tap + to find some.",
            Section::Playlists => "No playlists yet. Tap + to make one.",
            _ => "Nothing here yet",
        }
        .into(),
        my_music_enabled: state.my_music,
        spotify: state.spotify,
        detail: if hidden(matches!(state.screen, Screen::Detail(_))) {
            None
        } else {
            detail(state, keep.tracks)
        },
        now: now(state),
        mini_visible: has_playback && screen != ScreenView::NowPlaying && !keyboard,
        banner: banner(state),
        banner_at_bottom: matches!(state.notice, Some(crate::app::Notice::Voice(_))),
        voice_status: match state.voice.phase {
            crate::app::VoicePhase::Idle => String::new(),
            crate::app::VoicePhase::Listening => "Listening…".into(),
            crate::app::VoicePhase::Thinking => "Working on it…".into(),
        },
        voice_listening: state.voice.phase == crate::app::VoicePhase::Listening,
        voice_enabled: state.voice.enabled,
        display: state.display,
        show_clock: show_clock(state),
        auth_needed: state.auth_needed,
        pairing_needed: state.pairing_needed,
        search: search(state, keep.search),
        artist: if hidden(matches!(state.screen, Screen::Artist(_))) {
            None
        } else {
            artist(state)
        },
        picker: state.picker.as_ref().map(|_| PickerView {
            playlists: own_playlists(state).iter().map(tile).collect(),
            album: state.picker_album.as_ref().map(|(_, name)| name.clone()),
        }),
        text_entry: state.text_entry.as_ref().map(|entry| TextEntryView {
            title: match &entry.purpose {
                TextPurpose::NewPlaylist { .. } => "New playlist".into(),
                TextPurpose::Rename { .. } => "Rename playlist".into(),
                TextPurpose::DeviceName => "Device name".into(),
                TextPurpose::BooksServer => "Audiobookshelf server".into(),
                TextPurpose::BooksUsername => "Audiobookshelf username".into(),
                TextPurpose::BooksPassword { username } => format!("Password for {username}"),
                TextPurpose::WifiPassword { network, .. } => format!("Wi-Fi password for {network}"),
            },
            // Passwords show as dots.
            text: match entry.purpose {
                TextPurpose::BooksPassword { .. }
                | TextPurpose::WifiPassword { shown: false, .. } => {
                    "•".repeat(entry.text.chars().count())
                }
                _ => entry.text.clone(),
            },
            placeholder: match entry.purpose {
                TextPurpose::NewPlaylist { .. } | TextPurpose::Rename { .. } => "Playlist name",
                TextPurpose::DeviceName => "Device name",
                TextPurpose::BooksServer => "Server address",
                TextPurpose::BooksUsername => "Username",
                TextPurpose::BooksPassword { .. } | TextPurpose::WifiPassword { .. } => "Password",
            }
            .into(),
            note: match &entry.purpose {
                TextPurpose::WifiPassword { problem, .. } => problem.clone(),
                _ => String::new(),
            },
            show_label: match entry.purpose {
                TextPurpose::WifiPassword { shown: true, .. } => "Hide",
                TextPurpose::WifiPassword { shown: false, .. } => "Show",
                _ => "",
            }
            .into(),
            save_label: match entry.purpose {
                TextPurpose::WifiPassword { .. } => "Join",
                _ => "Save",
            }
            .into(),
        }),
        confirm_delete: state.confirm_delete.as_ref().map(|uri| {
            find_collection(state, uri)
                .map(|c| c.name)
                .unwrap_or_default()
        }),
        keyboard,
        list_view: state.list_view,
        theme: state.device.saved.theme.unwrap_or(0),
        can_create_playlist: state.screen == Screen::Grid(Section::Playlists),
        can_find: matches!(
            state.screen,
            Screen::Grid(Section::Albums | Section::Artists)
        ),
        books_enabled: state.books.enabled,
        books: books_view(state, keep.books),
        book: book_view(state),
        home_enabled: state.home.enabled(),
        // Only the Home screen shows it; the rail needs just `home_enabled`.
        home: if state.screen == Screen::Home {
            home(state)
        } else {
            HomeView::default()
        },
        recent_chips: state.screen == Screen::Grid(Section::Recent),
        recent_songs: state.recent_songs,
        recent_song_rows: if state.recent_songs
            && state.screen == Screen::Grid(Section::Recent)
            && !keep.recent_songs
        {
            state
                .history
                .iter()
                .flat_map(|h| h.iter())
                .map(|p| RecentSongView {
                    title: p.track.name.clone(),
                    artists: p.track.artists.clone(),
                    image_url: p.track.image_url.clone(),
                    played_at: p.played_at,
                })
                .collect()
        } else {
            Vec::new()
        },
        settings: settings(state),
        update_question: update_question(state),
    }
}

/// The update question waits while something else needs the screen: typing, another question, a
/// voice request, a restart, or falling asleep to music.
fn update_question(state: &AppState) -> Option<String> {
    let d = &state.device;
    let busy = state.keyboard_open
        || state.text_entry.is_some()
        || state.picker.is_some()
        || state.confirm_delete.is_some()
        || state.editing.is_some()
        || state.voice.phase != crate::app::VoicePhase::Idle
        || state.sleep_ends_ms.is_some()
        || state.pairing_needed
        || state.auth_needed
        || d.powering_off
        || d.restarting
        || d.reconnecting
        || d.wifi_picker.joining.is_some();
    d.update
        .available
        .clone()
        .filter(|_| d.update.asking && !busy)
}

fn settings(state: &AppState) -> SettingsView {
    let d = &state.device;
    let current = d.speaker.as_ref().map(|s| s.address.as_str());
    let speakers = d
        .found
        .iter()
        .map(|s| SpeakerRowView {
            address: s.address.clone(),
            name: s.name.clone(),
            status: if d.connecting.as_deref() == Some(s.address.as_str()) {
                "Connecting…".into()
            } else if current == Some(s.address.as_str()) {
                "In use".into()
            } else if s.paired {
                "Paired".into()
            } else {
                String::new()
            },
        })
        .collect();
    let sonos = match &d.saved.output {
        Some(crate::settings::Output::Sonos(room)) => Some(room.clone()),
        _ => None,
    };
    let message = if d.reconnecting {
        "Reconnecting to the Wi-Fi and Spotify…".to_string()
    } else if d.restarting {
        "Saved. Restarting the player…".to_string()
    } else if d.wifi_picker.restart_after {
        "Saved. The player restarts once it's done with the Wi-Fi.".to_string()
    } else if let Some(name) = &d.failed {
        format!("Couldn't connect to {name}. Check it's on and ready to pair.")
    } else if d.scanning || d.sonos_scanning {
        "Looking for speakers…".to_string()
    } else {
        String::new()
    };
    SettingsView {
        account_name: state
            .account
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_default(),
        account_id: state
            .account
            .as_ref()
            .map(|a| a.id.clone())
            .unwrap_or_default(),
        device_name: d.device_name.clone(),
        output: match (&sonos, &d.speaker) {
            (Some(room), _) => format!("Sonos: {}", room.name),
            (None, Some(speaker)) => speaker.name.clone(),
            (None, None) => "Headphone jack".to_string(),
        },
        on_speaker: d.speaker.is_some() && sonos.is_none(),
        on_sonos: sonos.is_some(),
        sonos_rooms: d
            .sonos_rooms
            .iter()
            .map(|r| SpeakerRowView {
                address: r.uuid.clone(),
                name: r.name.clone(),
                status: if sonos.as_ref().is_some_and(|s| s.uuid == r.uuid) {
                    "In use".into()
                } else {
                    String::new()
                },
            })
            .collect(),
        speaker_connected: state.speaker_connected,
        bluetooth: d.bluetooth,
        books_enabled: state.books.enabled,
        books_url: state.books.url.clone(),
        books_user: state.books.username.clone().unwrap_or_default(),
        books_message: if state.books.signing_in {
            "Signing in…".into()
        } else {
            state.books.message.clone().unwrap_or_default()
        },
        sleep_minutes: d
            .saved
            .sleep_minutes
            .unwrap_or(crate::app::DEFAULT_SLEEP_MINUTES),
        bluetooth_note: if d.bluetooth {
            String::new()
        } else if cfg!(target_os = "linux") {
            "Bluetooth isn't working on this player. Restarting the device usually fixes it.".into()
        } else {
            "Bluetooth speakers are paired on the Raspberry Pi, from this screen. This computer \
             can't pair them; run with --fake to try the screen here."
                .into()
        },
        scanning: d.scanning || d.sonos_scanning,
        speakers,
        message,
        restarting: d.restarting,
        temperature: d
            .temperature_c
            .map_or_else(String::new, |c| format!("{c}°C")),
        temperature_hot: d.temperature_c.is_some_and(|c| c >= 70),
        wifi: match &d.wifi {
            None => String::new(),
            Some(crate::app::WifiStatus::Disconnected) => "No Wi-Fi".into(),
            Some(crate::app::WifiStatus::Connected {
                network,
                band,
                signal,
            }) => format!("Wi-Fi {network} · {band} · {signal}%"),
        },
        wifi_picker: d.wifi_picker.available,
        wifi_searching: d.wifi_picker.searching,
        wifi_joining: d.wifi_picker.joining.is_some(),
        wifi_networks: d
            .wifi_picker
            .networks
            .iter()
            .map(|n| SpeakerRowView {
                address: n.key(),
                name: n.name.clone(),
                status: wifi_status(n, d.wifi_picker.joining.as_deref()),
            })
            .collect(),
        wifi_message: d.wifi_picker.message.clone().unwrap_or_default(),
        update_version: d.update.available.clone().unwrap_or_default(),
        update_message: if d.update.failed {
            "The update didn't install, so nothing has changed. Check the Wi-Fi and try again."
                .into()
        } else if d.update.available.is_some() && d.update.available == d.update.didnt_start {
            "This version didn't start on this player, so the one from before was put back. You can try again."
                .into()
        } else {
            "Updating takes a few minutes. Music stops while Ziggy restarts.".into()
        },
        updating: d.update.installing,
        // No dot for a version that didn't start here: it would stay on until the next release.
        update_waiting: d.update.available.is_some() && d.update.available != d.update.didnt_start,
        powering_off: d.powering_off,
        airplay_available: state.airplay.available,
        airplay_enabled: state.airplay.enabled,
        my_music: state.my_music,
        music_share_available: state.music_share.available,
        music_share_on: state.music_share.on,
        spotify: state.spotify,
        wifi_weak: match &d.wifi {
            None => false,
            Some(crate::app::WifiStatus::Disconnected) => true,
            Some(crate::app::WifiStatus::Connected { signal, .. }) => *signal < WEAK_WIFI,
        },
    }
}

/// The right-hand side of a network's row: "In use", or what joining takes and its signal.
fn wifi_status(network: &crate::app::WifiNetwork, joining: Option<&str>) -> String {
    use crate::app::WifiSecurity;
    if joining == Some(network.key().as_str()) {
        return "Joining…".into();
    }
    if network.in_use {
        return "In use".into();
    }
    let kind = match network.security {
        WifiSecurity::Unsupported => "Can't join · ",
        _ if network.saved => "Saved · ",
        WifiSecurity::Open => "No password · ",
        WifiSecurity::Wpa | WifiSecurity::Wpa3 => "",
    };
    format!("{kind}{}%", network.signal)
}

/// Playlists the signed-in account owns, which are the only ones it can change.
fn own_playlists(state: &AppState) -> Vec<Collection> {
    let Some(me) = state.account.as_ref() else {
        return Vec::new();
    };
    section_items(state, Section::Playlists)
        .iter()
        .filter(|p| p.owner_id.as_deref() == Some(me.id.as_str()))
        .cloned()
        .collect()
}

fn row(kind: RowKind, c: &Collection) -> SearchRowView {
    SearchRowView {
        kind,
        title: c.name.clone(),
        subtitle: c.subtitle.clone(),
        image_url: c.image_url.clone(),
        uri: c.uri.clone(),
    }
}

fn song_row(t: &Track) -> SearchRowView {
    SearchRowView {
        kind: RowKind::Song,
        title: t.name.clone(),
        subtitle: t.artists.clone(),
        image_url: t.image_url.clone(),
        uri: t.uri.clone(),
    }
}

fn header_row(title: &str) -> SearchRowView {
    SearchRowView {
        kind: RowKind::Header,
        title: title.into(),
        subtitle: String::new(),
        image_url: None,
        uri: String::new(),
    }
}

fn section_items(state: &AppState, section: Section) -> &[Collection] {
    state
        .sections
        .get(&section)
        .and_then(|slot| slot.data.as_deref())
        .map_or(&[], Vec::as_slice)
}

/// Matches from the user's own playlists, saved albums and Liked Songs.
fn library_rows(state: &AppState, query: &str) -> Vec<SearchRowView> {
    let mut rows = Vec::new();
    let liked = state
        .tracks
        .get(LIKED_URI)
        .and_then(|slot| slot.data.as_deref())
        .map_or(&[][..], Vec::as_slice);
    rows.extend(
        liked
            .iter()
            .filter(|t| matches(&format!("{} {}", t.name, t.artists), query))
            .take(LIBRARY_MATCHES)
            .map(song_row),
    );
    rows.extend(
        section_items(state, Section::Albums)
            .iter()
            .filter(|c| matches(&format!("{} {}", c.name, c.subtitle), query))
            .take(LIBRARY_MATCHES)
            .map(|c| row(RowKind::Album, c)),
    );
    rows.extend(
        section_items(state, Section::Playlists)
            .iter()
            .filter(|c| matches(&c.name, query))
            .take(LIBRARY_MATCHES)
            .map(|c| row(RowKind::Playlist, c)),
    );
    rows
}

/// Whether a result row of `kind` passes the filter.
fn shows(filter: SearchFilter, kind: RowKind) -> bool {
    matches!(
        (filter, kind),
        (SearchFilter::All, _)
            | (SearchFilter::Songs, RowKind::Song)
            | (SearchFilter::Artists, RowKind::Artist)
            | (SearchFilter::Albums, RowKind::Album)
            | (SearchFilter::Playlists, RowKind::Playlist)
    )
}

/// With `keep`, only what's typed matters: rows, status and note stay as they are on screen.
fn search(state: &AppState, keep: bool) -> SearchView {
    let s = &state.search;
    if keep {
        return SearchView {
            query: s.query.clone(),
            keyboard: state.keyboard_open,
            rows: Vec::new(),
            status: LoadStatus::Ready,
            note: String::new(),
            filter: s.filter,
        };
    }
    let query = s.query.trim();
    let mut rows = Vec::new();
    let library: Vec<SearchRowView> = library_rows(state, query)
        .into_iter()
        .filter(|r| shows(s.filter, r.kind))
        .collect();
    let has_library = !library.is_empty();
    if has_library {
        rows.push(header_row("In your library"));
        rows.extend(library);
    }
    let on_card: Vec<SearchRowView> = s
        .local
        .as_ref()
        .filter(|(q, _)| !query.is_empty() && q.trim() == query)
        .map(|(_, found)| {
            found
                .tracks
                .iter()
                .map(song_row)
                .chain(found.artists.iter().map(|c| row(RowKind::Artist, c)))
                .chain(found.albums.iter().map(|c| row(RowKind::Album, c)))
                .filter(|r| shows(s.filter, r.kind))
                .collect()
        })
        .unwrap_or_default();
    let has_library = has_library || !on_card.is_empty();
    if !on_card.is_empty() {
        rows.push(header_row("On this player"));
        rows.extend(on_card);
    }
    // Catalog results count only when they belong to what is typed now.
    let current = !query.is_empty() && s.sent.trim() == query;
    let catalog = s.results.data.as_ref().filter(|_| current);
    if let Some(found) = catalog {
        let shown: std::collections::HashSet<String> = rows.iter().map(|r| r.uri.clone()).collect();
        let fresh = |r: &SearchRowView| !shown.contains(&r.uri);
        let catalog_rows: Vec<SearchRowView> = found
            .tracks
            .iter()
            .map(song_row)
            .chain(found.artists.iter().map(|c| row(RowKind::Artist, c)))
            .chain(found.albums.iter().map(|c| row(RowKind::Album, c)))
            .chain(found.playlists.iter().map(|c| row(RowKind::Playlist, c)))
            .filter(fresh)
            .filter(|r| shows(s.filter, r.kind))
            .collect();
        if !catalog_rows.is_empty() {
            rows.push(header_row("On Spotify"));
            rows.extend(catalog_rows);
        }
    }
    let catalog_failed = current && s.results.failed;
    let status = if query.is_empty() || !rows.is_empty() {
        LoadStatus::Ready
    } else if catalog_failed {
        LoadStatus::Failed
    } else if s.results.loading || !current {
        LoadStatus::Loading
    } else {
        LoadStatus::Empty
    };
    let note = match (catalog_failed && has_library, state.online) {
        (false, _) => String::new(),
        (true, true) => "Can't search Spotify right now".into(),
        (true, false) => "No internet right now".into(),
    };
    SearchView {
        query: s.query.clone(),
        keyboard: state.keyboard_open,
        rows,
        status,
        note,
        filter: s.filter,
    }
}

fn artist(state: &AppState) -> Option<ArtistView> {
    let uri = std::iter::once(&state.screen)
        .chain(state.back_stack.iter().rev())
        .find_map(|screen| match screen {
            Screen::Artist(uri) => Some(uri.clone()),
            _ => None,
        })?;
    let header = find_collection(state, &uri)
        .map(|c| tile(&c))
        .unwrap_or_else(|| blank_tile(&uri));
    let slot = state.artist_albums.get(&uri);
    let loaded: Vec<TileView> = slot
        .and_then(|s| s.data.as_ref())
        .map(|albums| albums.iter().map(tile).collect())
        .unwrap_or_default();
    // Until the artist's own list loads (or while Spotify is limiting it), show their
    // albums from the latest search.
    let from_search: Vec<TileView> = state
        .search
        .results
        .data
        .iter()
        .flat_map(|found| found.albums.iter())
        .filter(|a| a.artist_uri.as_deref() == Some(uri.as_str()))
        .map(tile)
        .collect();
    let has_list = slot.is_some_and(|s| s.data.is_some());
    let (albums, status) = if !has_list && !from_search.is_empty() {
        (from_search, LoadStatus::Ready)
    } else {
        (loaded, status(slot))
    };
    Some(ArtistView {
        header,
        albums,
        status,
        followed: state.liked.get(&uri).copied().unwrap_or_else(|| {
            section_items(state, Section::Artists)
                .iter()
                .any(|a| a.uri == uri)
        }),
        back_label: match state.back_stack.last() {
            Some(Screen::Grid(Section::Artists)) if state.screen == Screen::Artist(uri.clone()) => {
                Section::Artists.title().into()
            }
            _ => String::new(),
        },
    })
}

fn blank_tile(uri: &str) -> TileView {
    TileView {
        uri: uri.to_string(),
        title: String::new(),
        subtitle: String::new(),
        image_url: None,
    }
}

fn tile(c: &Collection) -> TileView {
    TileView {
        uri: c.uri.clone(),
        title: c.name.clone(),
        subtitle: c.subtitle.clone(),
        image_url: c.image_url.clone(),
    }
}

fn status<T>(slot: Option<&Slot<Vec<T>>>) -> LoadStatus {
    slot.map_or(LoadStatus::Loading, |slot| slot_status(slot, Vec::is_empty))
}

fn slot_status<T>(slot: &Slot<T>, is_empty: impl Fn(&T) -> bool) -> LoadStatus {
    match slot {
        Slot {
            data: Some(data), ..
        } if is_empty(data) => LoadStatus::Empty,
        Slot { data: Some(_), .. } => LoadStatus::Ready,
        Slot {
            forbidden: true, ..
        } => LoadStatus::Forbidden,
        Slot { limited: true, .. } => LoadStatus::Limited,
        Slot { failed: true, .. } => LoadStatus::Failed,
        _ => LoadStatus::Loading,
    }
}

fn find_collection(state: &AppState, uri: &str) -> Option<Collection> {
    if uri == LIKED_URI {
        return Some(liked_collection());
    }
    let from_sections = state
        .sections
        .values()
        .chain(state.artist_albums.values())
        .filter_map(|slot| slot.data.as_ref())
        .flat_map(|items: &Arc<Vec<Collection>>| items.iter());
    let from_search = state.search.results.data.iter().flat_map(|found| {
        found
            .albums
            .iter()
            .chain(&found.playlists)
            .chain(&found.artists)
    });
    from_sections
        .chain(from_search)
        .chain(state.artists_seen.values())
        .find(|c| c.uri == uri)
        .cloned()
}

fn detail(state: &AppState, keep_tracks: bool) -> Option<DetailView> {
    let uri = std::iter::once(&state.screen)
        .chain(state.back_stack.iter().rev())
        .find_map(|screen| match screen {
            Screen::Detail(uri) => Some(uri.clone()),
            _ => None,
        })?;
    let collection = find_collection(state, &uri);
    let header = collection
        .as_ref()
        .map(tile)
        .unwrap_or_else(|| blank_tile(&uri));
    let slot = state.tracks.get(&uri);
    let partial = slot.is_some_and(|s| s.partial);
    let current_uri = state.playback.track.as_ref().map(|t| t.uri.as_str());
    let tracks = slot
        .filter(|_| !keep_tracks)
        .and_then(|s| s.data.as_ref())
        .map(|tracks| {
            tracks
                .iter()
                .map(|t| TrackRowView {
                    uri: t.uri.clone(),
                    title: t.name.clone(),
                    artists: t.artists.clone(),
                    duration: fmt_ms(t.duration_ms),
                    current: Some(t.uri.as_str()) == current_uri,
                })
                .collect()
        })
        .unwrap_or_default();
    let me = state.account.as_ref().map(|a| a.id.as_str());
    // Editing waits for the whole list.
    let editable = !partial
        && me.is_some()
        && section_items(state, Section::Playlists)
            .iter()
            .any(|p| p.uri == uri && p.owner_id.as_deref() == me);
    let summary = match slot.and_then(|s| Some((s, s.data.as_ref()?))) {
        Some((s, _)) if s.partial && s.loading => "Loading the rest…".into(),
        Some((s, tracks)) if s.partial => {
            format!("Only the first {} songs loaded", tracks.len())
        }
        Some((_, tracks)) => track_summary(tracks),
        None => String::new(),
    };
    // Albums lead with the year they came out: "1986 · 11 songs · 43 min".
    let year = collection.as_ref().and_then(|c| c.year);
    let summary = match (year, summary.is_empty()) {
        (Some(year), true) => year.to_string(),
        (Some(year), false) => format!("{year} · {summary}"),
        (None, _) => summary,
    };
    Some(DetailView {
        editing: editable && state.editing.as_deref() == Some(uri.as_str()),
        editable,
        summary,
        artist_link: (uri.starts_with("spotify:album:") || uri.starts_with(ALBUM_PREFIX))
            && collection.is_some_and(|c| !c.subtitle.is_empty()),
        saveable: uri.starts_with("spotify:album:"),
        saved: state.liked.get(&uri).copied().unwrap_or_else(|| {
            section_items(state, Section::Albums)
                .iter()
                .any(|a| a.uri == uri)
        }),
        can_add: !uri.starts_with("spotify:playlist:")
            && !uri.starts_with("ziggy:new:")
            && !is_local(&uri),
        header,
        status: status(slot),
        tracks,
    })
}

/// "1 song · 3 min", "23 songs · 1 hr 12 min".
fn track_summary(tracks: &[Track]) -> String {
    let count = match tracks.len() {
        1 => "1 song".to_string(),
        n => format!("{n} songs"),
    };
    let minutes = tracks.iter().map(|t| t.duration_ms as u64).sum::<u64>() / 60_000;
    let length = match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr {m} min"),
    };
    format!("{count} · {length}")
}

fn now(state: &AppState) -> NowView {
    // The core's clock isn't in state, so the view counts from the last tick it saw.
    let sleep_left = match state.sleep_ends_ms {
        Some(ends) => format!("{} min", ends.saturating_sub(state.now_ms).div_ceil(60_000)),
        None => String::new(),
    };
    if let Some(s) = &state.airplay.session {
        return NowView {
            track_uri: String::new(),
            has_artist: false,
            sleep_left,
            liked: false,
            title: if s.title.is_empty() {
                "AirPlay".into()
            } else {
                s.title.clone()
            },
            artists: s.artist.clone(),
            image_url: s.cover_url.clone(),
            playing: s.playing,
            loading: false,
            progress: if s.duration_ms > 0 {
                (s.position_ms as f32 / s.duration_ms as f32).min(1.0)
            } else {
                0.0
            },
            position: fmt_ms(s.position_ms),
            // A stream with no end, like the radio, shows no length.
            duration: if s.duration_ms > 0 {
                fmt_ms(s.duration_ms)
            } else {
                String::new()
            },
            volume: state.airplay.volume,
            shuffle: false,
            repeat: Repeat::Off,
            airplay: true,
            local: false,
        };
    }
    let pb = &state.playback;
    let (title, artists, image_url) = match &pb.track {
        Some(t) => (t.name.clone(), t.artists.clone(), t.image_url.clone()),
        None => match pb
            .context_uri
            .as_deref()
            .and_then(|uri| find_collection(state, uri))
        {
            Some(c) => (c.name, String::new(), c.image_url),
            None => (String::new(), String::new(), None),
        },
    };
    let duration_ms = pb.track.as_ref().map_or(0, |t| t.duration_ms);
    let progress = if duration_ms > 0 {
        (pb.position_ms as f32 / duration_ms as f32).min(1.0)
    } else {
        0.0
    };
    let local = pb.track.as_ref().is_some_and(|t| is_local(&t.uri));
    NowView {
        // Liking and adding are Spotify's, so a song from the card has neither.
        track_uri: pb
            .track
            .as_ref()
            .filter(|_| !local)
            .map(|t| t.uri.clone())
            .unwrap_or_default(),
        has_artist: pb.track.as_ref().is_some_and(|t| t.artist_uri.is_some()),
        sleep_left,
        liked: pb
            .track
            .as_ref()
            .and_then(|t| state.liked.get(&t.uri))
            .copied()
            .unwrap_or(false),
        title,
        artists,
        image_url,
        playing: pb.status == PlayStatus::Playing,
        loading: pb.status == PlayStatus::Loading,
        progress,
        position: fmt_ms(pb.position_ms),
        duration: fmt_ms(duration_ms),
        volume: pb.volume,
        shuffle: pb.shuffle,
        repeat: pb.repeat,
        airplay: false,
        local,
    }
}

fn banner(state: &AppState) -> Option<String> {
    match &state.notice {
        Some(Notice::NoInternet) => Some("No internet right now".into()),
        Some(Notice::TrackUnavailable) => Some("That song can't play, skipping".into()),
        Some(Notice::SkippingStopped) => Some(
            "Spotify won't play these songs right now, so Ziggy stopped. Try again later.".into(),
        ),
        Some(Notice::CouldntSave) => Some("Couldn't save that".into()),
        Some(Notice::SpotifyBusy) => {
            Some("Spotify is limiting changes right now. Try again later.".into())
        }
        Some(Notice::AddedTo(name)) => Some(format!("Added to {name}")),
        Some(Notice::AlreadyIn(name)) => Some(format!("Already in {name}")),
        Some(Notice::RemovedFrom(name)) => Some(format!("Removed from {name}")),
        Some(Notice::Created(name)) => Some(format!("Created {name}")),
        Some(Notice::Voice(text)) => Some(text.clone()),
        Some(Notice::Home(message)) => Some(format!("Home Assistant: {message}")),
        None if !state.speaker_connected => Some("Speaker not connected".into()),
        None => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{core, playlist, track, ui, with_tracks};
    use crate::app::{FailReason, Input, LibraryUpdate, PlayerUpdate, UiAction};
    use crate::model::{LIKED_URI, Section};

    #[test]
    fn fmt_ms_formats_minutes_and_seconds() {
        assert_eq!(fmt_ms(0), "0:00");
        assert_eq!(fmt_ms(65_400), "1:05");
        assert_eq!(fmt_ms(3_600_000), "60:00");
    }

    #[test]
    fn an_empty_section_says_how_to_fill_it() {
        let mut c = core();
        for (section, text) in [
            (Section::Albums, "No saved albums yet. Tap + to find some."),
            (
                Section::Artists,
                "No artists followed yet. Tap + to find some.",
            ),
            (Section::Playlists, "No playlists yet. Tap + to make one."),
        ] {
            c.handle(ui(UiAction::ShowSection(section)), 0);
            c.handle(
                Input::Library(LibraryUpdate::Section {
                    section,
                    items: vec![],
                }),
                0,
            );
            let v = build(c.state());
            assert_eq!(v.grid_status, LoadStatus::Empty);
            assert_eq!(v.grid_empty_text, text);
        }
    }

    #[test]
    fn plus_on_albums_and_artists_searches_for_that_kind() {
        let mut c = core();
        for (section, filter) in [
            (Section::Albums, SearchFilter::Albums),
            (Section::Artists, SearchFilter::Artists),
        ] {
            c.handle(ui(UiAction::ShowSection(section)), 0);
            assert!(build(c.state()).can_find);
            c.handle(ui(UiAction::FindForSection), 0);
            let v = build(c.state());
            assert_eq!(v.screen, ScreenView::Search);
            assert_eq!(v.search.filter, filter);
            assert!(v.keyboard);
            c.handle(ui(UiAction::CloseSearch), 0);
            assert_eq!(c.state().screen, crate::app::Screen::Grid(section));
        }
        for section in [Section::Playlists, Section::Recent, Section::MyMusic] {
            c.handle(ui(UiAction::ShowSection(section)), 0);
            assert!(!build(c.state()).can_find, "{section:?} has no find button");
        }
    }

    // Review focus 2: an empty library.
    #[test]
    fn grid_status_covers_loading_empty_failed_ready() {
        let mut c = core();
        c.handle(ui(UiAction::ShowSection(Section::Playlists)), 0);
        assert_eq!(build(c.state()).grid_status, LoadStatus::Loading);
        c.handle(
            Input::Library(LibraryUpdate::Section {
                section: Section::Playlists,
                items: vec![],
            }),
            0,
        );
        assert_eq!(build(c.state()).grid_status, LoadStatus::Empty);
        c.handle(
            Input::Library(LibraryUpdate::Section {
                section: Section::Playlists,
                items: vec![playlist(1)],
            }),
            0,
        );
        let v = build(c.state());
        assert_eq!(v.grid_status, LoadStatus::Ready);
        assert_eq!(v.grid[0].title, "Playlist 1");
        assert_eq!(v.grid[0].subtitle, "Mum");
        assert_eq!(v.grid_title, "Playlists");
        c.handle(
            Input::Library(LibraryUpdate::SectionFailed {
                section: Section::Albums,
                reason: FailReason::Other,
            }),
            0,
        );
        c.handle(ui(UiAction::ShowSection(Section::Albums)), 0);
        c.handle(
            Input::Library(LibraryUpdate::SectionFailed {
                section: Section::Albums,
                reason: FailReason::Other,
            }),
            0,
        );
        assert_eq!(build(c.state()).grid_status, LoadStatus::Failed);
    }

    #[test]
    fn detail_shows_collection_and_marks_current_track() {
        let mut c = core();
        c.handle(
            Input::Library(LibraryUpdate::Section {
                section: Section::Playlists,
                items: vec![playlist(1)],
            }),
            0,
        );
        with_tracks(&mut c, "spotify:playlist:p1", 3);
        c.handle(
            ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
            0,
        );
        c.handle(Input::Player(PlayerUpdate::TrackChanged(track(1))), 0);
        let v = build(c.state());
        assert_eq!(v.screen, ScreenView::Detail);
        let d = v.detail.unwrap();
        assert_eq!(d.header.title, "Playlist 1");
        assert_eq!(d.status, LoadStatus::Ready);
        assert_eq!(d.tracks.len(), 3);
        assert_eq!(d.tracks[1].duration, "3:00");
        assert!(d.tracks[1].current && !d.tracks[0].current);
    }

    #[test]
    fn liked_detail_has_title_and_rail_highlights_liked() {
        let mut c = core();
        c.handle(ui(UiAction::ShowSection(Section::Liked)), 0);
        let v = build(c.state());
        assert_eq!(v.section, Section::Liked);
        let d = v.detail.unwrap();
        assert_eq!(d.header.uri, LIKED_URI);
        assert_eq!(d.header.title, "Liked Songs");
        assert_eq!(d.status, LoadStatus::Loading);
    }

    #[test]
    fn now_playing_progress_and_loading_fallback() {
        let mut c = core();
        c.handle(
            Input::Library(LibraryUpdate::Section {
                section: Section::Playlists,
                items: vec![playlist(1)],
            }),
            0,
        );
        c.handle(
            ui(UiAction::PlayCollection {
                uri: "spotify:playlist:p1".into(),
                shuffle: true,
            }),
            0,
        );
        let v = build(c.state());
        assert_eq!(v.screen, ScreenView::NowPlaying);
        assert_eq!(v.now.title, "Playlist 1");
        assert!(v.now.loading);
        assert!(!v.mini_visible, "mini player hides on Now Playing");
        c.handle(Input::Player(PlayerUpdate::TrackChanged(track(2))), 0);
        c.handle(
            Input::Player(PlayerUpdate::Playing {
                position_ms: 45_000,
            }),
            0,
        );
        let v = build(c.state());
        assert_eq!(v.now.title, "Song 2");
        assert!((v.now.progress - 0.25).abs() < 0.001);
        assert_eq!(v.now.position, "0:45");
        assert_eq!(v.now.duration, "3:00");
        assert!(v.now.playing);
        c.handle(ui(UiAction::Back), 0);
        assert!(build(c.state()).mini_visible);
    }

    #[test]
    fn detail_survives_while_now_playing_is_on_top() {
        let mut c = core();
        with_tracks(&mut c, "spotify:playlist:p1", 2);
        c.handle(
            ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
            0,
        );
        c.handle(
            ui(UiAction::PlayCollection {
                uri: "spotify:playlist:p1".into(),
                shuffle: false,
            }),
            0,
        );
        let v = build(c.state());
        assert_eq!(
            v.detail.map(|d| d.header.uri),
            Some("spotify:playlist:p1".to_string())
        );
    }

    #[test]
    fn banner_prefers_notice_over_speaker_warning() {
        let mut cfg = crate::app::tests::config();
        cfg.speaker = Some(crate::app::tests::boombox());
        let mut c = crate::app::Core::new(cfg, 0).0;
        c.handle(Input::Speaker { connected: false }, 0);
        assert_eq!(
            build(c.state()).banner.as_deref(),
            Some("Speaker not connected")
        );
        c.handle(Input::Player(PlayerUpdate::Unavailable), 0);
        assert_eq!(
            build(c.state()).banner.as_deref(),
            Some("That song can't play, skipping")
        );
        c.handle(Input::Player(PlayerUpdate::Disconnected), 0);
        c.handle(
            ui(UiAction::PlayCollection {
                uri: "spotify:playlist:p9".into(),
                shuffle: false,
            }),
            0,
        );
        assert_eq!(
            build(c.state()).banner.as_deref(),
            Some("No internet right now")
        );
    }

    // ---- Search ----

    fn search_for(c: &mut crate::app::Core, query: &str) {
        c.handle(ui(UiAction::ShowSection(Section::Search)), 0);
        c.handle(ui(UiAction::KeyPressed(query.into())), 0);
        c.handle(Input::SearchTick, 1_000);
    }

    fn catalog(c: &mut crate::app::Core, query: &str, results: crate::model::SearchResults) {
        c.handle(
            Input::Library(LibraryUpdate::SearchResults {
                query: query.into(),
                results,
            }),
            1_000,
        );
    }

    fn kinds(v: &View) -> Vec<(RowKind, String)> {
        v.search
            .rows
            .iter()
            .map(|r| (r.kind, r.title.clone()))
            .collect()
    }

    #[test]
    fn library_matches_come_first_and_are_not_repeated() {
        let mut c = core();
        c.handle(
            Input::Library(LibraryUpdate::Section {
                section: Section::Playlists,
                items: vec![playlist(1), playlist(2)],
            }),
            0,
        );
        search_for(&mut c, "playlist 1");
        catalog(
            &mut c,
            "playlist 1",
            crate::model::SearchResults {
                playlists: vec![playlist(1), playlist(3)],
                ..Default::default()
            },
        );
        let v = build(c.state());
        assert_eq!(
            kinds(&v),
            [
                (RowKind::Header, "In your library".to_string()),
                (RowKind::Playlist, "Playlist 1".to_string()),
                (RowKind::Header, "On Spotify".to_string()),
                (RowKind::Playlist, "Playlist 3".to_string()),
            ]
        );
        assert_eq!(v.search.status, LoadStatus::Ready);
    }

    #[test]
    fn filter_keeps_only_one_kind_and_its_headers() {
        let mut c = core();
        c.handle(
            Input::Library(LibraryUpdate::Section {
                section: Section::Playlists,
                items: vec![playlist(1)],
            }),
            0,
        );
        search_for(&mut c, "1");
        catalog(
            &mut c,
            "1",
            crate::model::SearchResults {
                tracks: vec![track(1)],
                playlists: vec![playlist(9)],
                ..Default::default()
            },
        );
        c.handle(ui(UiAction::SetSearchFilter(SearchFilter::Songs)), 1_000);
        assert_eq!(
            kinds(&build(c.state())),
            [
                (RowKind::Header, "On Spotify".to_string()),
                (RowKind::Song, "Song 1".to_string()),
            ]
        );
        c.handle(ui(UiAction::SetSearchFilter(SearchFilter::Artists)), 1_000);
        assert_eq!(build(c.state()).search.status, LoadStatus::Empty);
    }

    #[test]
    fn liked_songs_match_on_title_or_artist() {
        let mut c = core();
        with_tracks(&mut c, LIKED_URI, 3);
        search_for(&mut c, "band song 2");
        let v = build(c.state());
        assert_eq!(v.search.rows[1].kind, RowKind::Song);
        assert_eq!(v.search.rows[1].title, "Song 2");
    }

    #[test]
    fn search_status_is_loading_then_empty() {
        let mut c = core();
        search_for(&mut c, "zzz");
        assert_eq!(build(c.state()).search.status, LoadStatus::Loading);
        catalog(&mut c, "zzz", Default::default());
        assert_eq!(build(c.state()).search.status, LoadStatus::Empty);
    }

    #[test]
    fn empty_query_is_ready_with_no_rows() {
        let mut c = core();
        c.handle(ui(UiAction::ShowSection(Section::Search)), 0);
        let v = build(c.state());
        assert_eq!(v.screen, ScreenView::Search);
        assert!(v.search.rows.is_empty());
        assert_eq!(v.search.status, LoadStatus::Ready);
        assert!(v.search.keyboard);
    }

    #[test]
    fn failed_search_keeps_library_rows_with_a_note() {
        let mut c = core();
        c.handle(
            Input::Library(LibraryUpdate::Section {
                section: Section::Playlists,
                items: vec![playlist(1)],
            }),
            0,
        );
        search_for(&mut c, "playlist");
        c.handle(
            Input::Library(LibraryUpdate::SearchFailed {
                query: "playlist".into(),
                reason: FailReason::Offline,
            }),
            1_000,
        );
        let v = build(c.state());
        assert_eq!(v.search.status, LoadStatus::Ready);
        assert_eq!(v.search.note, "No internet right now");
    }

    #[test]
    fn detail_header_comes_from_search_results() {
        let mut c = core();
        search_for(&mut c, "p");
        catalog(
            &mut c,
            "p",
            crate::model::SearchResults {
                playlists: vec![playlist(5)],
                ..Default::default()
            },
        );
        c.handle(ui(UiAction::OpenCollection(playlist(5).uri)), 1_000);
        assert_eq!(build(c.state()).detail.unwrap().header.title, "Playlist 5");
    }

    #[test]
    fn add_buttons_show_on_albums_and_liked_but_not_playlists() {
        let mut c = core();
        let can_add = |c: &crate::app::Core| build(c.state()).detail.unwrap().can_add;
        c.handle(ui(UiAction::OpenCollection("spotify:album:a1".into())), 0);
        assert!(can_add(&c));
        c.handle(
            ui(UiAction::OpenCollection("spotify:playlist:p1".into())),
            0,
        );
        assert!(!can_add(&c));
        c.handle(ui(UiAction::ShowSection(Section::Liked)), 0);
        assert!(can_add(&c));
    }

    #[test]
    fn summary_counts_songs_and_length() {
        let mut tracks: Vec<Track> = (0..23).map(track).collect();
        tracks[0].duration_ms = 180_000 + 12 * 60_000 + 60 * 60_000 - 23 * 180_000;
        assert_eq!(track_summary(&tracks), "23 songs · 1 hr 12 min");
        assert_eq!(track_summary(&tracks[1..2]), "1 song · 3 min");
    }

    #[test]
    fn no_clock_while_falling_asleep() {
        let mut c = core();
        assert!(build(c.state()).show_clock);
        c.handle(ui(UiAction::SetSleepTimer(Some(30))), 0);
        assert!(!build(c.state()).show_clock);
    }

    #[test]
    fn album_summary_leads_with_the_year() {
        let mut c = core();
        let album = Collection {
            uri: "spotify:album:a1".into(),
            kind: crate::model::CollectionKind::Album,
            name: "Graceland".into(),
            year: Some(1986),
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
        assert_eq!(build(c.state()).detail.unwrap().summary, "1986");
        with_tracks(&mut c, &album.uri, 2);
        assert_eq!(
            build(c.state()).detail.unwrap().summary,
            "1986 · 2 songs · 6 min"
        );
    }

    #[test]
    fn a_limited_artist_page_falls_back_to_search_albums() {
        let mut c = core();
        let album = Collection {
            uri: "spotify:album:sw".into(),
            kind: crate::model::CollectionKind::Album,
            name: "Slippery When Wet".into(),
            artist_uri: Some("spotify:artist:bj".into()),
            ..Default::default()
        };
        search_for(&mut c, "bon jovi");
        catalog(
            &mut c,
            "bon jovi",
            crate::model::SearchResults {
                albums: vec![album],
                ..Default::default()
            },
        );
        c.handle(ui(UiAction::OpenArtist("spotify:artist:bj".into())), 1_000);
        c.handle(
            Input::Library(LibraryUpdate::ArtistAlbumsFailed {
                artist_uri: "spotify:artist:bj".into(),
                reason: FailReason::RateLimited,
            }),
            1_000,
        );
        let artist = build(c.state()).artist.unwrap();
        assert_eq!(artist.status, LoadStatus::Ready);
        assert_eq!(artist.albums[0].title, "Slippery When Wet");

        // With nothing from search either, it says Spotify is limiting.
        c.handle(
            ui(UiAction::OpenArtist("spotify:artist:other".into())),
            1_000,
        );
        c.handle(
            Input::Library(LibraryUpdate::ArtistAlbumsFailed {
                artist_uri: "spotify:artist:other".into(),
                reason: FailReason::RateLimited,
            }),
            1_000,
        );
        assert_eq!(build(c.state()).artist.unwrap().status, LoadStatus::Limited);
    }

    #[test]
    fn forbidden_detail_has_its_own_status() {
        let mut c = core();
        c.handle(
            ui(UiAction::OpenCollection("spotify:playlist:p9".into())),
            0,
        );
        c.handle(
            Input::Library(LibraryUpdate::TracksFailed {
                collection_uri: "spotify:playlist:p9".into(),
                reason: FailReason::Forbidden,
            }),
            0,
        );
        assert_eq!(
            build(c.state()).detail.unwrap().status,
            LoadStatus::Forbidden
        );
    }

    #[test]
    fn keyboard_hides_the_mini_player() {
        let mut c = core();
        c.handle(
            ui(UiAction::PlayCollection {
                uri: "spotify:album:a1".into(),
                shuffle: false,
            }),
            0,
        );
        c.handle(ui(UiAction::ShowSection(Section::Search)), 5_000);
        assert!(!build(c.state()).mini_visible);
        c.handle(ui(UiAction::CloseKeyboard), 5_000);
        assert!(build(c.state()).mini_visible);
    }

    mod home_view {
        use super::*;
        use crate::app::{HomeUpdate, Input, UiAction};
        use crate::home::types::{Control, Domain, EntityState, Page};

        fn c(id: &str) -> Control {
            Control {
                entity_id: id.into(),
                domain: Domain::of(id).unwrap(),
                name: None,
            }
        }

        fn core_with(pages: Vec<Page>) -> crate::app::Core {
            let mut core = connecting(pages);
            core.handle(Input::Home(HomeUpdate::Connected), 0);
            core
        }

        /// Before Home Assistant has answered.
        fn connecting(pages: Vec<Page>) -> crate::app::Core {
            let mut cfg = crate::app::tests::config();
            cfg.home = pages;
            let mut core = crate::app::Core::new(cfg, 0).0;
            core.handle(Input::Ui(UiAction::ShowSection(Section::Home)), 0);
            core
        }

        fn page(tiles: &[&str], scenes: &[&str]) -> Vec<Page> {
            vec![Page {
                name: "Room".into(),
                tiles: tiles.iter().map(|id| c(id)).collect(),
                scenes: scenes.iter().map(|id| c(id)).collect(),
            }]
        }

        fn states(core: &mut crate::app::Core, list: &[(&str, &str, &str, Option<u8>)]) {
            core.handle(
                Input::Home(HomeUpdate::States(
                    list.iter()
                        .map(|(id, name, s, b)| {
                            (
                                id.to_string(),
                                EntityState {
                                    state: s.to_string(),
                                    name: Some(name.to_string()),
                                    brightness: *b,
                                    members: 0,
                                },
                            )
                        })
                        .collect(),
                )),
                0,
            );
        }

        #[test]
        fn tiles_show_names_states_and_strips() {
            let mut core = core_with(vec![Page {
                name: "Room".into(),
                tiles: vec![c("light.desk"), c("switch.fan"), c("light.gone")],
                scenes: vec![c("scene.bedtime")],
            }]);
            states(
                &mut core,
                &[
                    ("light.desk", "Desk lamp", "on", Some(178)),
                    ("switch.fan", "Fan", "off", None),
                ],
            );
            core.handle(
                Input::Home(HomeUpdate::Removed(vec!["light.gone".into()])),
                0,
            );
            let v = build(core.state());
            assert!(v.home_enabled);
            assert_eq!(v.home.pages, vec!["Room".to_string()]);
            let desk = &v.home.tiles[0];
            assert_eq!(
                (desk.name.as_str(), desk.on, desk.split, desk.strip.as_str(),),
                ("Desk lamp", true, true, "70%")
            );
            assert_eq!(desk.level, 70, "the strip is drawn as bright as the light");
            assert_eq!(desk.line, "", "a one-room page doesn't repeat the room");
            let fan = &v.home.tiles[1];
            assert_eq!((fan.split, fan.line.as_str()), (false, "Off"));
            let gone = &v.home.tiles[2];
            assert_eq!(
                (gone.enabled, gone.line.as_str()),
                (false, "Not in Home Assistant")
            );
            assert_eq!(
                v.home.scenes[0].name, "Bedtime",
                "before Home Assistant answers, a tidied ID"
            );
            assert_eq!(
                crate::home::types::tidy_id("light.bay_window"),
                "Bay window"
            );
        }

        #[test]
        fn mixed_pages_show_rooms_and_the_bar_shows_the_selected_light() {
            let mut core = core_with(vec![Page {
                name: "Everyday".into(),
                tiles: vec![c("light.porch"), c("light.desk")],
                scenes: vec![],
            }]);
            states(
                &mut core,
                &[
                    ("light.porch", "Porch", "off", None),
                    ("light.desk", "Desk", "on", Some(255)),
                ],
            );
            core.handle(
                Input::Home(HomeUpdate::Areas(
                    [
                        ("light.porch".to_string(), "Outside".to_string()),
                        ("light.desk".to_string(), "Bedroom".to_string()),
                    ]
                    .into(),
                )),
                0,
            );
            let v = build(core.state());
            assert_eq!(v.home.tiles[0].line, "Outside");
            assert_eq!(v.home.tiles[0].strip, "Off");
            assert_eq!(v.home.tiles[0].level, 0);
            core.handle(Input::Ui(UiAction::HomeStrip("light.desk".into())), 0);
            let bar = build(core.state()).home.bar.unwrap();
            assert_eq!(
                (
                    bar.name.as_str(),
                    bar.level,
                    bar.level_text.as_str(),
                    bar.on
                ),
                ("Desk", 100, "100%", true)
            );
        }

        #[test]
        fn unreachable_and_refused_say_so() {
            let mut core = core_with(vec![Page {
                name: "Room".into(),
                tiles: vec![c("light.desk")],
                scenes: vec![],
            }]);
            core.handle(Input::Home(HomeUpdate::Disconnected), 0);
            let v = build(core.state());
            assert_eq!(v.home.banner, "Can't reach Home Assistant. Trying again…");
            assert!(!v.home.tiles[0].enabled);
            core.handle(Input::Home(HomeUpdate::Refused), 0);
            assert!(build(core.state()).home.banner.contains("ziggy config"));
        }

        #[test]
        fn before_home_assistant_answers_tiles_are_greyed_with_tidied_names() {
            let core = connecting(page(
                &["light.bay_window", "switch.fan"],
                &["scene.bedtime"],
            ));
            let v = build(core.state());
            assert_eq!(v.home.banner, "");
            for (tile, name) in v.home.tiles.iter().zip(["Bay window", "Fan"]) {
                assert_eq!(tile.name, name);
                assert_eq!(tile.line, "", "nothing known yet, so nothing claimed");
                assert!(!tile.enabled && !tile.on);
                assert_eq!((tile.strip.as_str(), tile.level), ("Off", 0));
            }
            assert!(!v.home.scenes[0].enabled);
        }

        #[test]
        fn a_tile_with_no_state_yet_is_greyed_but_not_missing() {
            let core = core_with(page(&["light.desk"], &[]));
            let tile = &build(core.state()).home.tiles[0];
            assert_eq!((tile.enabled, tile.line.as_str()), (false, ""));
        }

        #[test]
        fn the_config_name_wins_over_home_assistants() {
            let mut pages = page(&["light.desk"], &[]);
            pages[0].tiles[0].name = Some("Reading light".into());
            let mut core = core_with(pages);
            states(&mut core, &[("light.desk", "Desk lamp", "on", None)]);
            assert_eq!(build(core.state()).home.tiles[0].name, "Reading light");
        }

        #[test]
        fn while_unreachable_known_tiles_are_greyed_and_claim_nothing() {
            let mut core = core_with(page(&["light.desk", "switch.fan"], &["scene.bedtime"]));
            states(
                &mut core,
                &[
                    ("light.desk", "Desk", "on", Some(255)),
                    ("switch.fan", "Fan", "on", None),
                ],
            );
            core.handle(Input::Home(HomeUpdate::Disconnected), 0);
            let v = build(core.state());
            let desk = &v.home.tiles[0];
            assert!(!desk.enabled && !desk.on);
            assert_eq!((desk.strip.as_str(), desk.level), ("Off", 0));
            let fan = &v.home.tiles[1];
            assert_eq!((fan.enabled, fan.on, fan.line.as_str()), (false, false, ""));
            assert!(!v.home.scenes[0].enabled);
        }

        #[test]
        fn scenes_show_when_they_ran_and_when_they_cannot() {
            let mut core = core_with(page(&[], &["scene.bedtime", "script.story"]));
            core.handle(Input::Ui(UiAction::HomeScene("scene.bedtime".into())), 0);
            states(&mut core, &[("script.story", "Story", "unavailable", None)]);
            let v = build(core.state());
            assert!(v.home.scenes[0].ran && v.home.scenes[0].enabled);
            assert!(!v.home.scenes[1].ran);
            assert!(
                !v.home.scenes[1].enabled,
                "Home Assistant says it's unavailable"
            );
        }

        #[test]
        fn a_scene_not_in_home_assistant_is_greyed() {
            let mut core = core_with(page(&[], &["scene.bedtime", "scene.gone"]));
            core.handle(
                Input::Home(HomeUpdate::Removed(vec!["scene.gone".into()])),
                0,
            );
            let v = build(core.state());
            assert!(v.home.scenes[0].enabled);
            assert!(!v.home.scenes[1].enabled);
        }

        #[test]
        fn without_room_takes_off_the_room() {
            let bed = ["Master bedroom"];
            assert_eq!(
                without_room("Master Bedroom Nightlight", &bed),
                "Nightlight"
            );
            assert_eq!(
                without_room("Master Bedroom Matt Reading", &bed),
                "Matt Reading"
            );
            assert_eq!(
                without_room("Master Bedroom Leigh reading", &bed),
                "Leigh reading"
            );
            assert_eq!(without_room("Mud room Dimmed", &["Mud room"]), "Dimmed");
            assert_eq!(without_room("MUD ROOM dimmed", &["mud room"]), "Dimmed");
            assert_eq!(without_room("Élan salon Soir", &["élan SALON"]), "Soir");
        }

        #[test]
        fn without_room_keeps_names_it_cannot_shorten() {
            assert_eq!(without_room("Mud room", &["Mud room"]), "Mud room");
            assert_eq!(without_room("Mud room  ", &["Mud room"]), "Mud room  ");
            assert_eq!(without_room("Mudroom Bright", &["Mud"]), "Mudroom Bright");
            assert_eq!(
                without_room("Mudroom Bright", &["Mud room"]),
                "Mudroom Bright"
            );
            assert_eq!(without_room("Bedtime", &["Kitchen"]), "Bedtime");
            assert_eq!(without_room("Bedtime", &["", "  "]), "Bedtime");
        }

        #[test]
        fn without_room_falls_back_to_the_area() {
            let rooms = ["Upstairs", "Mud room"];
            assert_eq!(without_room("Mud room Dimmed", &rooms), "Dimmed");
            assert_eq!(without_room("Upstairs All off", &rooms), "All off");
        }

        #[test]
        fn scene_buttons_leave_out_the_room() {
            let mut pages = page(
                &["light.lamp"],
                &[
                    "scene.nightlight",
                    "scene.reading",
                    "scene.dimmed",
                    "scene.named",
                ],
            );
            pages[0].name = "Master bedroom".into();
            pages[0].scenes[3].name = Some("Master Bedroom Glow".into());
            let mut core = core_with(pages);
            states(
                &mut core,
                &[
                    ("light.lamp", "Master Bedroom Lamp", "on", None),
                    ("scene.nightlight", "Master Bedroom Nightlight", "", None),
                    ("scene.reading", "Master Bedroom Leigh reading", "", None),
                    ("scene.dimmed", "Mud room Dimmed", "", None),
                    ("scene.named", "Master Bedroom Ignored", "", None),
                ],
            );
            core.handle(
                Input::Home(HomeUpdate::Areas(
                    [("scene.dimmed".to_string(), "Mud room".to_string())].into(),
                )),
                0,
            );
            let v = build(core.state());
            let names: Vec<&str> = v.home.scenes.iter().map(|s| s.name.as_str()).collect();
            assert_eq!(
                names,
                [
                    "Nightlight",
                    "Leigh reading",
                    "Dimmed",
                    "Master Bedroom Glow"
                ],
                "a name from the config is kept as is"
            );
            assert_eq!(
                v.home.tiles[0].name, "Master Bedroom Lamp",
                "tiles keep the whole name"
            );
        }

        /// Makes an entity a light group of `members`.
        fn group(core: &mut crate::app::Core, id: &str, name: &str, members: u16) {
            core.handle(
                Input::Home(HomeUpdate::States(vec![(
                    id.to_string(),
                    EntityState {
                        state: "on".into(),
                        name: Some(name.into()),
                        brightness: Some(255),
                        members,
                    },
                )])),
                0,
            );
        }

        #[test]
        fn light_groups_show_as_groups_first_on_the_page() {
            let mut core = core_with(page(
                &["light.desk", "switch.fan", "light.mud_room", "light.hall"],
                &[],
            ));
            states(
                &mut core,
                &[
                    ("light.desk", "Desk", "off", None),
                    ("switch.fan", "Fan", "off", None),
                ],
            );
            group(&mut core, "light.mud_room", "Mud room", 4);
            group(&mut core, "light.hall", "Hall", 2);
            let v = build(core.state());
            let ids: Vec<&str> = v.home.tiles.iter().map(|t| t.id.as_str()).collect();
            assert_eq!(
                ids,
                ["light.mud_room", "light.hall", "light.desk", "switch.fan"],
                "groups first, otherwise the config's order"
            );
            let mud = &v.home.tiles[0];
            assert_eq!(mud.icon, HomeIcon::Group);
            assert_eq!(
                (mud.line.as_str(), mud.split, mud.strip.as_str(), mud.on),
                ("4 lights", true, "100%", true)
            );
            assert_eq!(v.home.tiles[1].line, "2 lights");
            assert_eq!(v.home.tiles[2].icon, HomeIcon::Light);
            assert_eq!(v.home.tiles[2].line, "");
        }

        #[test]
        fn a_group_on_a_mixed_page_shows_its_room() {
            let mut core = core_with(page(&["light.porch", "light.mud_room"], &[]));
            states(&mut core, &[("light.porch", "Porch", "off", None)]);
            group(&mut core, "light.mud_room", "Mud room", 4);
            core.handle(
                Input::Home(HomeUpdate::Areas(
                    [
                        ("light.porch".to_string(), "Outside".to_string()),
                        ("light.mud_room".to_string(), "Mud room".to_string()),
                    ]
                    .into(),
                )),
                0,
            );
            let v = build(core.state());
            assert_eq!(v.home.tiles[0].line, "Mud room · 4 lights");
            assert_eq!(v.home.tiles[1].line, "Outside");
        }

        #[test]
        fn before_home_assistant_answers_a_group_is_a_light() {
            let core = connecting(page(&["light.desk", "light.mud_room"], &[]));
            let v = build(core.state());
            assert_eq!(v.home.tiles[1].icon, HomeIcon::Light);
            assert_eq!(v.home.tiles[1].id, "light.mud_room");
        }

        #[test]
        fn home_is_built_only_on_its_screen() {
            let mut core = core_with(page(&["light.desk"], &["scene.bedtime"]));
            assert_eq!(build(core.state()).home.tiles.len(), 1);
            core.handle(Input::Ui(UiAction::ShowSection(Section::Playlists)), 0);
            let v = build(core.state());
            assert!(v.home_enabled, "the rail still shows Home");
            assert_eq!(v.home, HomeView::default());
        }

        #[test]
        fn icons_follow_the_domain() {
            let core = core_with(page(&["light.a", "switch.b", "fan.c"], &[]));
            let icons: Vec<HomeIcon> = build(core.state())
                .home
                .tiles
                .iter()
                .map(|t| t.icon)
                .collect();
            assert_eq!(icons, vec![HomeIcon::Light, HomeIcon::Plug, HomeIcon::Fan]);
        }

        #[test]
        fn a_light_without_brightness_says_on() {
            let mut core = core_with(page(&["light.desk"], &[]));
            states(&mut core, &[("light.desk", "Desk", "on", None)]);
            let tile = &build(core.state()).home.tiles[0];
            assert_eq!(
                (tile.strip.as_str(), tile.level, tile.on),
                ("On", 100, true)
            );
            assert!(!tile.selected);
            core.handle(Input::Ui(UiAction::HomeStrip("light.desk".into())), 0);
            let v = build(core.state());
            assert!(v.home.tiles[0].selected);
            let bar = v.home.bar.unwrap();
            assert_eq!((bar.level, bar.level_text.as_str()), (100, "On"));
        }

        #[test]
        fn one_known_room_is_not_a_mixed_page() {
            let mut core = core_with(page(&["light.desk", "switch.fan"], &[]));
            states(
                &mut core,
                &[
                    ("light.desk", "Desk", "on", Some(255)),
                    ("switch.fan", "Fan", "off", None),
                ],
            );
            core.handle(
                Input::Home(HomeUpdate::Areas(
                    [("light.desk".to_string(), "Study".to_string())].into(),
                )),
                0,
            );
            let v = build(core.state());
            assert_eq!(v.home.tiles[0].line, "");
            assert_eq!(v.home.tiles[1].line, "Off");
        }

        #[test]
        fn no_token_says_how_to_fix_it() {
            let mut core = connecting(page(&["light.desk"], &[]));
            core.handle(Input::Home(HomeUpdate::NoToken), 0);
            assert_eq!(
                build(core.state()).home.banner,
                "Ziggy has no Home Assistant token yet. Run `ziggy config`."
            );
        }
    }
}
