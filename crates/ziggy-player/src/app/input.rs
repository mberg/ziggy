use std::collections::HashMap;

use crate::app::state::DisplayMode;
use crate::model::{
    Account, Collection, EditOutcome, PlaylistEdit, Repeat, SearchResults, Section, Track,
};

/// Everything the core reacts to.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Ui(UiAction),
    Player(PlayerUpdate),
    Library(LibraryUpdate),
    Speaker {
        connected: bool,
    },
    AuthInvalid,
    /// Sent once a second by the runtime.
    Tick,
    /// Sent every 150ms while the search screen is open, to send a search soon after typing stops.
    SearchTick,
    Bluetooth(BtUpdate),
    /// Plays on this device for Recent, newest first.
    HistoryRecent(Vec<crate::model::PlayRecord>),
    /// Sonos rooms found on the network.
    SonosRooms(Vec<crate::settings::SonosRoom>),
    Books(BooksUpdate),
    Home(HomeUpdate),
    Voice(VoiceUpdate),
    /// The CPU temperature in whole °C; None when this computer doesn't report one.
    Temperature(Option<i32>),
    /// The Wi-Fi connection; None when this computer doesn't report one.
    Wifi(Option<WifiStatus>),
    WifiPicker(WifiUpdate),
    Update(UpdateNews),
    /// The player isn't signed in to Spotify: it waits to be picked in a Spotify app.
    PairingNeeded(bool),
    AirPlay(AirPlayUpdate),
    Music(MusicUpdate),
}

/// What the My music service reports, beyond the albums and songs it sends as library updates.
#[derive(Debug, Clone, PartialEq)]
pub enum MusicUpdate {
    /// Matches on the card for a search.
    Search {
        query: String,
        results: SearchResults,
    },
}

/// The Wi-Fi connection, as Settings shows it.
#[derive(Debug, Clone, PartialEq)]
pub enum WifiStatus {
    Connected {
        network: String,
        /// "2.4 GHz" or "5 GHz".
        band: String,
        /// 0-100, from the live signal level.
        signal: u8,
    },
    Disconnected,
}

/// How a network is protected, as far as joining it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurity {
    Open,
    /// WPA or WPA2 with a password, including WPA2/WPA3 mixed networks.
    Wpa,
    /// WPA3 only.
    Wpa3,
    /// Needs a username or certificate, or is too old to join.
    Unsupported,
}

/// A network in Settings' Wi-Fi list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    pub name: String,
    /// 0-100.
    pub signal: u8,
    pub security: WifiSecurity,
    pub in_use: bool,
    /// Its login is saved on this device.
    pub saved: bool,
}

impl WifiNetwork {
    /// Tells apart an open network and one with a password that have the same name. The one
    /// with a password goes by its name.
    pub fn key(&self) -> String {
        match self.security {
            WifiSecurity::Open => format!("open\n{}", self.name),
            _ => self.name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiCommand {
    Search,
    Join {
        network: String,
        security: WifiSecurity,
        /// None uses the saved login, or none for an open network.
        password: Option<String>,
    },
}

/// What the update check, or an update, came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateNews {
    /// This version is newer than the one running.
    Available(String),
    /// This version was tried here, didn't keep running, and was taken off again.
    DidntStart(String),
    /// The update stopped before anything changed.
    Failed,
}

/// What the Wi-Fi picker's work came to; joins carry the network's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiUpdate {
    Found(Vec<WifiNetwork>),
    SearchFailed,
    /// Joined, and the login is saved.
    Joined(String),
    WrongPassword(String),
    JoinFailed(String),
}

/// Work for the audiobooks service.
#[derive(Debug, Clone, PartialEq)]
pub enum BooksRequest {
    /// The library list (cached first, then fresh).
    Load,
    /// One book's page.
    Detail(String),
    SignIn {
        url: String,
        username: String,
        password: String,
    },
    SignOut,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BooksUpdate {
    Library(crate::audiobooks::types::BooksLibrary),
    LibraryFailed(String),
    Detail {
        id: String,
        detail: crate::audiobooks::types::BookDetail,
        progress: Option<crate::audiobooks::types::BookProgress>,
    },
    DetailFailed {
        id: String,
        message: String,
    },
    SignedIn {
        username: String,
    },
    SignInFailed(String),
    SignedOut,
}

/// What the Home Assistant service reports.
#[derive(Debug, Clone, PartialEq)]
pub enum HomeUpdate {
    Connected,
    Disconnected,
    /// Home Assistant refused the token.
    Refused,
    /// No token was copied to this device.
    NoToken,
    States(Vec<(String, crate::home::types::EntityState)>),
    Removed(Vec<String>),
    /// Area names by entity ID.
    Areas(HashMap<String, String>),
    CallFailed {
        entity_id: String,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum HomeRequest {
    /// `<domain>.<service>` on one entity, e.g. `turn_on` with a brightness.
    Call {
        entity_id: String,
        service: &'static str,
        brightness_pct: Option<u8>,
    },
    /// Try now instead of waiting out the retry delay (the Wi-Fi came back).
    Reconnect,
}

/// What the voice service tells the core.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceUpdate {
    /// The wake word was heard and recording started.
    Woke,
    /// Recording finished; Gemini is working out what was asked.
    Thinking,
    Command(VoiceCommand),
    /// Nothing the player can do was asked, or nothing was heard.
    NotUnderstood,
    /// Asking failed: no internet, no key, or a server problem.
    Failed(String),
}

/// One thing a voice request asks for. Each runs through the same code as a tap.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceCommand {
    /// A playlist, album or artist from the library list Gemini was given, by URI.
    Play(String),
    /// Search Spotify and play the first result of this kind.
    Search {
        query: String,
        kind: SearchKind,
    },
    Pause,
    Resume,
    Next,
    Previous,
    Louder,
    Quieter,
    SetVolume(u8),
    /// Minutes; 0 turns the sleep timer off.
    SleepTimer(u32),
    /// Heart the playing song: add it to Liked Songs.
    LikeSong,
    /// Save the playing song's album to the library.
    SaveAlbum,
    /// Add the playing song to one of the listener's own playlists, by URI, with the name the
    /// listener said, which must match it.
    AddToPlaylist {
        uri: String,
        heard: String,
    },
    /// Home controls from the list Gemini was given, by entity ID.
    Home {
        ids: Vec<String>,
        action: HomeAction,
    },
}

/// What a voice request does to Home controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeAction {
    On,
    Off,
    /// A light's brightness, 0-100; 0 turns it off.
    Brightness(u8),
    Brighter,
    Dimmer,
    /// Run a scene or script.
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    Song,
    Album,
    Artist,
    Playlist,
}

/// What Gemini is told about the player with each request.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VoiceContext {
    /// "Graceland by Paul Simon", if something is loaded.
    pub now_playing: Option<String>,
    pub playing: bool,
    pub volume: u8,
    /// Playlists, albums and artists in the library.
    pub items: Vec<VoiceItem>,
    /// This player's Home controls; empty without Home Assistant.
    pub home: Vec<VoiceHomeControl>,
    /// False on a card-only player: searches find music on the card.
    pub spotify: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceHomeControl {
    pub entity_id: String,
    /// "light", "light group of 2", "switch", "fan", "scene" or "script".
    pub kind: String,
    pub name: String,
    /// Its Home Assistant area, else the page it's on.
    pub room: String,
    /// "on at 70%", "off", "unavailable"; empty for scenes and scripts.
    pub now: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceItem {
    pub uri: String,
    /// "playlist", "album", "artist", "liked", "album on this player" or "artist on this player".
    pub kind: &'static str,
    pub name: String,
    /// Owner of a playlist, artists of an album.
    pub by: String,
}

/// Work for the play-history store.
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryCommand {
    /// A song started.
    Start(Box<crate::model::PlayRecord>),
    /// How long the current song has actually played.
    Listened(u64),
    LoadRecent,
}

/// A Bluetooth audio device seen in a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundSpeaker {
    pub address: String,
    pub name: String,
    pub paired: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BtUpdate {
    Found(FoundSpeaker),
    ScanFinished,
    /// Paired, trusted and connected; the address.
    Connected(String),
    ConnectFailed(String),
    Forgotten(String),
    /// No Bluetooth adapter or service on this device.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BtCommand {
    Scan,
    Connect(String),
    Forget(String),
    /// Keep this speaker connected from now on; None for no speaker.
    Watch(Option<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    /// Shut the Pi down, after the person confirmed it.
    PowerOff,
    /// Rejoin the Wi-Fi and Spotify, for when music or the library stops loading.
    Reconnect,
    ShowSection(Section),
    OpenCollection(String),
    Back,
    OpenNowPlaying,
    PlayCollection {
        uri: String,
        shuffle: bool,
    },
    PlayTrack {
        collection_uri: String,
        index: usize,
    },
    TogglePlay,
    Next,
    Previous,
    Seek {
        position_ms: u32,
    },
    SetVolume {
        percent: u8,
    },
    ToggleShuffle,
    CycleRepeat,
    /// A tap on the dim/off overlay; only wakes the screen.
    Touch,
    /// Text typed on the on-screen or physical keyboard.
    KeyPressed(String),
    Backspace,
    ClearSearch,
    OpenKeyboard,
    CloseKeyboard,
    /// Leave search and go back to the section that was open before.
    CloseSearch,
    /// The plus on Albums or Artists: search, showing only that kind.
    FindForSection,
    SetSearchFilter(crate::app::state::SearchFilter),
    OpenArtist(String),
    /// From Now Playing: open the playing song's artist.
    OpenPlayingArtist,
    /// From an album page: open the album's artist (or go back to them in a drill-down).
    OpenAlbumArtist(String),
    PlayArtist(String),
    /// Play one song picked from search results, by track URI.
    PlaySong(String),
    /// Open the add-to-playlist picker for this track URI.
    OpenPicker(String),
    ClosePicker,
    PickPlaylist(String),
    /// From the picker: name a new playlist for the song.
    NewPlaylist,
    /// From Playlists: name a new, empty playlist.
    NewEmptyPlaylist,
    /// Books: open a book's page.
    OpenBook(String),
    /// Settings: turn Books on or off.
    SetBooksEnabled(bool),
    /// Settings: this player shows up as an AirPlay speaker, or not.
    SetAirPlay(bool),
    /// Settings: turn My music on or off.
    SetMyMusic(bool),
    /// Settings: share the music folder on the network, or not.
    SetMusicShare(bool),
    /// Settings: type the Audiobookshelf server address.
    EditBooksServer,
    /// Settings: sign in to Audiobookshelf (asks for username, then password).
    BooksSignIn,
    BooksSignOut,
    /// The keyboard's Done key: saves a name, or hides the search keyboard.
    KeyboardDone,
    CancelText,
    /// Show or hide the Wi-Fi password being typed.
    ToggleTextShown,
    /// Install the newer version, from the question or from Settings.
    InstallUpdate,
    /// The update question: not now.
    UpdateLater,
    /// Settings: look for Wi-Fi networks.
    FindWifi,
    /// Settings: join the network with this key, asking for its password if it isn't saved.
    PickWifi(String),
    EditPlaylist(String),
    FinishEditing,
    RemoveTrack(usize),
    MoveTrack {
        from: usize,
        to: usize,
    },
    RenamePlaylist,
    AskDelete,
    ConfirmDelete,
    CancelDelete,
    /// Like or unlike the playing song.
    ToggleLike,
    /// Switch collection screens between tiles and a list.
    ToggleListView,
    /// From the add sheet: put the song in Liked Songs.
    PickLiked,
    /// From the add sheet: save the song's album to Albums.
    PickAlbum,
    /// Save the album to the library, or remove it.
    ToggleSaveAlbum(String),
    /// Follow the artist, or stop following.
    ToggleFollow(String),
    /// The moon: turns a running sleep timer off, otherwise starts it.
    TapSleepTimer,
    /// Settings: how long the sleep timer runs, in minutes.
    SetSleepLength(u32),
    /// Settings: colour scheme by index.
    SetTheme(u32),
    /// Recent: show songs (true) or albums and playlists (false).
    SetRecentSongs(bool),
    /// Recent: play the song at this index of the history.
    PlayRecentSong(usize),
    /// Set the sleep timer to these minutes; None turns it off.
    SetSleepTimer(Option<u32>),
    /// Settings: name this device with the keyboard.
    RenameDevice,
    /// The microphone button: listen for a request without the wake word.
    Listen,
    FindSpeakers,
    ConnectSpeaker(String),
    /// Play through this Sonos room (by uuid) instead of this device.
    ChooseSonos(String),
    UseJack,
    ForgetSpeaker,
    /// Home: show the page at this index.
    HomePage(usize),
    /// Home: the main part of a tile, by entity ID.
    HomeTile(String),
    /// Home: a light's brightness strip.
    HomeStrip(String),
    HomeScene(String),
    /// Home: the brightness bar is being dragged, 1-100.
    HomeBrightness(u8),
    /// Home: the finger left the brightness bar at this level.
    HomeBrightnessDone(u8),
    HomeBarToggle,
    HomeBarClose,
}

/// What the AirPlay receiver reports about a phone or computer playing to this player.
#[derive(Debug, Clone, PartialEq)]
pub enum AirPlayUpdate {
    /// Something started playing here.
    Started,
    /// The song's details; any of them may be empty.
    Song {
        title: String,
        artist: String,
        album: String,
    },
    /// The cover to request from the image loader, or none.
    Cover(Option<String>),
    Playing,
    Paused,
    Progress {
        position_ms: u32,
        duration_ms: u32,
    },
    /// The phone's volume slider, 0-100.
    Volume {
        percent: u8,
    },
    /// The phone or computer has gone.
    Ended,
}

/// What Ziggy asks of the phone or computer playing here, through the AirPlay receiver.
#[derive(Debug, Clone, PartialEq)]
pub enum AirPlayCommand {
    /// Turns the receiver on or off.
    Enable(bool),
    Play,
    Pause,
    Next,
    Previous,
    SetVolume {
        percent: u8,
    },
    /// Ends the session, so the speaker is free for Spotify.
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerUpdate {
    Connected,
    Disconnected,
    TrackChanged(Track),
    Loading,
    Playing {
        position_ms: u32,
    },
    Paused {
        position_ms: u32,
    },
    Stopped,
    Position {
        position_ms: u32,
    },
    Volume {
        percent: u8,
    },
    Shuffle(bool),
    Repeat(Repeat),
    /// A song couldn't play and was skipped; this only drives a notice.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LibraryUpdate {
    Section {
        section: Section,
        items: Vec<Collection>,
    },
    Tracks {
        collection_uri: String,
        tracks: Vec<Track>,
    },
    /// The start of a long song list, to show while the rest loads.
    FirstTracks {
        collection_uri: String,
        tracks: Vec<Track>,
    },
    SectionFailed {
        section: Section,
        reason: FailReason,
    },
    TracksFailed {
        collection_uri: String,
        reason: FailReason,
    },
    Account(Account),
    SearchResults {
        query: String,
        results: SearchResults,
    },
    SearchFailed {
        query: String,
        reason: FailReason,
    },
    ArtistAlbums {
        artist_uri: String,
        albums: Vec<Collection>,
    },
    ArtistAlbumsFailed {
        artist_uri: String,
        reason: FailReason,
    },
    EditDone {
        id: u64,
        outcome: EditOutcome,
    },
    EditFailed {
        id: u64,
        reason: FailReason,
    },
    Liked {
        track_uri: String,
        liked: bool,
    },
    /// A song as Spotify describes it, for one that came without its album or artist.
    TrackDetails(Track),
    ArtistFound {
        album_uri: String,
        artist: Collection,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailReason {
    Offline,
    Auth,
    /// Spotify refuses this to the app; playing it may still work.
    Forbidden,
    /// Spotify asked the app to stop for a while.
    RateLimited,
    Other,
}

/// Work the runtime must carry out after a state change.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Player(PlayerCommand),
    Library(LibraryRequest),
    Display(DisplayMode),
    Bluetooth(BtCommand),
    /// Save the settings and restart the player so they take effect.
    ApplySettings(crate::settings::Settings),
    /// Save the settings and move the sound to the output they name, at this volume, while
    /// the screen stays up.
    SwitchOutput {
        settings: crate::settings::Settings,
        volume: u8,
    },
    /// Save the settings; nothing needs a restart.
    SaveSettings(crate::settings::Settings),
    History(HistoryCommand),
    /// Look for Sonos rooms on the network.
    ScanSonos,
    Books(BooksRequest),
    Home(HomeRequest),
    /// What the voice service passes to Gemini with the next request.
    VoiceContext(VoiceContext),
    /// Start listening without the wake word.
    VoiceListen,
    /// Blank the screen and shut the Pi down.
    PowerOff,
    /// Rejoin the Wi-Fi, then restart the player so Spotify connects afresh.
    Reconnect,
    /// List Wi-Fi networks, or join one.
    Wifi(WifiCommand),
    /// Install the newest release, which restarts the player.
    InstallUpdate,
    AirPlay(AirPlayCommand),
    /// Turn the shared music folder on or off.
    MusicShare(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerCommand {
    Load {
        context_uri: String,
        start_index: Option<u32>,
        /// When set, playback starts at this track instead of `start_index`.
        start_uri: Option<String>,
        shuffle: bool,
    },
    Play,
    Pause,
    Next,
    Previous,
    Seek {
        position_ms: u32,
    },
    SetVolume {
        percent: u8,
    },
    SetShuffle(bool),
    SetRepeat(Repeat),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LibraryRequest {
    Section(Section),
    Tracks {
        collection_uri: String,
    },
    Account,
    Search(String),
    /// A section fetched even if the cache is fresh, after an edit changed it.
    Reload(Section),
    /// A track list fetched even if the cache is fresh, after an edit changed it.
    ReloadTracks {
        collection_uri: String,
    },
    ArtistAlbums {
        artist_uri: String,
    },
    /// A playlist change; `id` matches the reply to the core's undo record.
    Edit {
        id: u64,
        edit: PlaylistEdit,
    },
    IsLiked {
        track_uri: String,
    },
    /// Look up a song's album and artist: Sonos names a song without them.
    TrackDetails {
        track_uri: String,
    },
    /// Look up the artist of an album that was cached without one.
    FindArtist {
        album_uri: String,
        name: String,
    },
}
