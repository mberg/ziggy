//! Clicks through the real Slint UI with Slint's headless testing backend.

use std::cell::Cell;
use std::rc::Rc;

use i_slint_backend_testing::ElementHandle;
use slint::ComponentHandle;
use slint::LogicalPosition;
use slint::platform::{PointerEventButton, WindowEvent};
use ziggy_player::app::{Input, UiAction};
use ziggy_player::model::Section;
use ziggy_player::{AppWindow, HomeTileData, ScreenKind, TileData};

fn visible_by_label(window: &AppWindow, label: &str) -> ElementHandle {
    let found: Vec<ElementHandle> =
        ElementHandle::find_by_accessible_label(window, label).collect();
    assert!(!found.is_empty(), "no element labelled {label:?}");
    found.into_iter().next().unwrap()
}

#[test]
fn ui_clicks() {
    i_slint_backend_testing::init_integration_test_with_system_time();
    slint::spawn_local(async move {
        let window = AppWindow::new().unwrap();
        window.show().unwrap();

        // Album page: the artist's name under the title opens the artist.
        window.set_screen(ScreenKind::Detail);
        window.set_detail(TileData {
            uri: "spotify:album:a1".into(),
            title: "Graceland".into(),
            subtitle: "Paul Simon".into(),
            ..Default::default()
        });
        window.set_detail_artist_link(true);
        let opened = Rc::new(Cell::new(0));
        let o = opened.clone();
        window.on_open_album_artist(move |uri| {
            assert_eq!(uri, "spotify:album:a1");
            o.set(o.get() + 1);
        });
        visible_by_label(&window, "Paul Simon")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(opened.get(), 1, "tapping the artist name opens the artist");

        // Play sits at the bottom of the album column.
        let play = visible_by_label(&window, "Play");
        let bottom = play.absolute_position().y + play.size().height;
        assert!(
            bottom > 480.0 - 40.0,
            "Play should be at the bottom, ends at y={bottom}"
        );
        let plays = Rc::new(Cell::new(0));
        let p = plays.clone();
        window.on_play_collection(move |_, shuffle| {
            assert!(!shuffle);
            p.set(p.get() + 1);
        });
        play.single_click(PointerEventButton::Left).await;
        assert_eq!(plays.get(), 1, "Play plays the album");

        // Now Playing: the moon starts the sleep timer.
        window.set_screen(ScreenKind::NowPlaying);
        let opened = Rc::new(Cell::new(false));
        let o = opened.clone();
        window.on_open_sleep_timer(move || o.set(true));
        visible_by_label(&window, "Sleep timer")
            .single_click(PointerEventButton::Left)
            .await;
        assert!(opened.get(), "the moon starts the sleep timer");

        // Settings: a colour swatch picks the scheme.
        window.set_screen(ScreenKind::Settings);
        window.set_sleep_minutes(30);
        let theme = Rc::new(Cell::new(-1));
        let th = theme.clone();
        window.on_set_theme(move |i| th.set(i));
        visible_by_label(&window, "Ocean")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(theme.get(), 1);

        // The sleep timer length, also near the top.
        let length = Rc::new(Cell::new(0));
        let l = length.clone();
        window.on_set_sleep_length(move |m| l.set(m));
        visible_by_label(&window, "60 minutes")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(length.get(), 60);

        // Connection: a Wi-Fi network can be picked, except while another is being joined.
        window.set_wifi_picker(true);
        window.set_wifi_networks(slint::ModelRc::new(slint::VecModel::from(vec![
            ziggy_player::SpeakerRowData {
                address: "Cabin".into(),
                name: "Cabin".into(),
                status: "60%".into(),
            },
        ])));
        let scroll = |delta_y| {
            window
                .window()
                .dispatch_event(WindowEvent::PointerScrolled {
                    position: LogicalPosition::new(400.0, 300.0),
                    delta_x: 0.0,
                    delta_y,
                });
            slint::platform::update_timers_and_animations();
        };
        scroll(-400.0);
        let finds = Rc::new(Cell::new(0));
        let f = finds.clone();
        window.on_find_wifi(move || f.set(f.get() + 1));
        let picks = Rc::new(Cell::new(0));
        let p = picks.clone();
        window.on_pick_wifi(move |name| {
            assert_eq!(name, "Cabin");
            p.set(p.get() + 1);
        });
        for joining in [false, true] {
            window.set_wifi_joining(joining);
            for label in ["Wi-Fi networks", "Cabin"] {
                visible_by_label(&window, label)
                    .single_click(PointerEventButton::Left)
                    .await;
            }
        }
        assert_eq!((finds.get(), picks.get()), (1, 1));
        window.set_wifi_joining(false);
        window.set_wifi_networks(Default::default());
        scroll(2000.0);

        // The keyboard's symbols, for passwords.
        window.set_keyboard_open(true);
        let typed = Rc::new(std::cell::RefCell::new(String::new()));
        let t = typed.clone();
        window.on_key_pressed(move |k| t.borrow_mut().push_str(&k));
        for label in ["#+=", "\\", "\"", "abc", "q"] {
            visible_by_label(&window, label)
                .single_click(PointerEventButton::Left)
                .await;
        }
        assert_eq!(*typed.borrow(), "\\\"q");
        window.set_keyboard_open(false);

        // Settings, at the bottom: Audiobooks turns on, then Sign in.
        window.set_books_url("http://nas.local:13378".into());
        let books_on = Rc::new(Cell::new(false));
        let bo = books_on.clone();
        window.on_set_books_enabled(move |b| bo.set(b));
        let sign_in = Rc::new(Cell::new(false));
        let si = sign_in.clone();
        window.on_books_sign_in(move || si.set(true));
        window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(400.0, 300.0),
                delta_x: 0.0,
                delta_y: -2000.0,
            });
        // The switch is a little above the very bottom.
        window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(400.0, 300.0),
                delta_x: 0.0,
                delta_y: 80.0,
            });
        slint::platform::update_timers_and_animations();
        visible_by_label(&window, "On")
            .single_click(PointerEventButton::Left)
            .await;
        assert!(books_on.get(), "On turns Books on");
        window.set_books_enabled(true);
        slint::platform::update_timers_and_animations();
        window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(400.0, 300.0),
                delta_x: 0.0,
                delta_y: -2000.0,
            });
        slint::platform::update_timers_and_animations();
        // The app's version shows at the very bottom, taken from the build.
        let (image_tx, _image_rx) = tokio::sync::mpsc::unbounded_channel();
        ziggy_player::ui_bridge::install(&window, image_tx);
        visible_by_label(&window, concat!("Ziggy ", env!("CARGO_PKG_VERSION")));
        window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(400.0, 300.0),
                delta_x: 0.0,
                delta_y: 80.0,
            });
        slint::platform::update_timers_and_animations();
        visible_by_label(&window, "Sign in")
            .single_click(PointerEventButton::Left)
            .await;
        assert!(sign_in.get(), "Sign in starts signing in");

        // The update question, over any screen; and the same update in Settings.
        let updates = Rc::new(Cell::new(0));
        let u = updates.clone();
        window.on_install_update(move || u.set(u.get() + 1));
        let later = Rc::new(Cell::new(0));
        let l = later.clone();
        window.on_update_later(move || l.set(l.get() + 1));
        window.set_screen(ScreenKind::Grid);
        window.set_update_question("0.4.0".into());
        for label in ["Later", "Update now"] {
            visible_by_label(&window, label)
                .single_click(PointerEventButton::Left)
                .await;
        }
        assert_eq!((later.get(), updates.get()), (1, 1));
        window.set_update_question("".into());
        window.set_screen(ScreenKind::Settings);
        window.set_update_version("0.4.0".into());
        scroll(3000.0);
        visible_by_label(&window, "Update now")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(updates.get(), 2);
        window.set_update_version("".into());

        // Books: the search field opens the keyboard and a book opens its page.
        window.set_screen(ScreenKind::Books);
        let section = Rc::new(Cell::new(-1));
        let sc = section.clone();
        window.on_show_section(move |i| sc.set(i));
        visible_by_label(&window, "Books")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(section.get(), 7, "the rail shows Books when it's on");
        window.set_update_waiting(true);
        visible_by_label(&window, "Settings, update available")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(section.get(), 6, "Settings has a dot and stays in view");
        window.set_update_waiting(false);
        let keyboard = Rc::new(Cell::new(false));
        let k = keyboard.clone();
        window.on_open_keyboard(move || k.set(true));
        visible_by_label(&window, "Search books")
            .single_click(PointerEventButton::Left)
            .await;
        assert!(keyboard.get(), "the search field opens the keyboard");
        window.set_books_state(ziggy_player::LoadState::Ready);
        window.set_books_rows(slint::ModelRc::new(slint::VecModel::from(vec![
            ziggy_player::SearchRowData {
                kind: 5,
                title: "The Hobbit".into(),
                subtitle: "J.R.R. Tolkien · 10 h 50 min".into(),
                uri: "book-1".into(),
                ..Default::default()
            },
        ])));
        let book = Rc::new(std::cell::RefCell::new(String::new()));
        let b = book.clone();
        window.on_open_book(move |id| *b.borrow_mut() = id.to_string());
        visible_by_label(&window, "The Hobbit")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(*book.borrow(), "book-1");
        window.set_books_enabled(false);
        // Voice: the pill shows while listening, in place of the message bar.
        window.set_banner("Added to Road Trip".into());
        slint::platform::update_timers_and_animations();
        visible_by_label(&window, "Added to Road Trip");
        window.set_voice_status("Listening…".into());
        window.set_voice_listening(true);
        slint::platform::update_timers_and_animations();
        visible_by_label(&window, "Listening…");
        assert!(
            ElementHandle::find_by_accessible_label(&window, "Added to Road Trip")
                .next()
                .is_none(),
            "the message bar waits while listening"
        );
        window.set_voice_status("".into());
        window.set_banner("".into());

        // Search: the microphone listens without the wake word.
        window.set_screen(ScreenKind::Search);
        window.set_voice_enabled(true);
        let listened = Rc::new(Cell::new(false));
        let li = listened.clone();
        window.on_listen(move || li.set(true));
        visible_by_label(&window, "Ask by voice")
            .single_click(PointerEventButton::Left)
            .await;
        assert!(listened.get(), "the microphone starts listening");
        window.set_voice_enabled(false);

        // Recent: the Songs chip, then a song plays.
        window.set_keyboard_open(false);
        window.set_screen(ScreenKind::Grid);
        window.set_recent_chips(true);
        let songs_on = Rc::new(Cell::new(false));
        let so = songs_on.clone();
        window.on_set_recent_songs(move |b| so.set(b));
        visible_by_label(&window, "Songs")
            .single_click(PointerEventButton::Left)
            .await;
        assert!(songs_on.get(), "the Songs chip switches Recent to songs");
        window.set_recent_songs(true);
        window.set_recent_song_rows(slint::ModelRc::new(slint::VecModel::from(vec![TileData {
            uri: "0".into(),
            title: "Graceland".into(),
            subtitle: "Paul Simon · 12 min ago".into(),
            ..Default::default()
        }])));
        let played = Rc::new(Cell::new(-1));
        let pl = played.clone();
        window.on_play_recent(move |i| pl.set(i));
        visible_by_label(&window, "Graceland")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(played.get(), 0);
        window.set_recent_chips(false);
        window.set_recent_songs(false);

        // Playlists: the plus makes a new, empty playlist.
        window.set_screen(ScreenKind::Grid);
        window.set_can_create_playlist(true);
        let created = Rc::new(Cell::new(false));
        let cr = created.clone();
        window.on_create_playlist(move || cr.set(true));
        visible_by_label(&window, "New playlist")
            .single_click(PointerEventButton::Left)
            .await;
        assert!(created.get(), "the plus on Playlists starts a new playlist");
        window.set_can_create_playlist(false);

        // Home: tiles send their taps through the bridge, and the brightness bar replaces
        // the music bar.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        ziggy_player::ui_bridge::wire_callbacks(&window, tx);
        let mut next_action = move || match rx.try_recv() {
            Ok(Input::Ui(action)) => Some(action),
            _ => None,
        };
        window.set_home_enabled(true);
        window.set_screen(ScreenKind::Home);
        window.set_home_pages(slint::ModelRc::new(slint::VecModel::from(vec![
            slint::SharedString::from("Bedroom"),
            slint::SharedString::from("Downstairs"),
        ])));
        window.set_home_tiles(slint::ModelRc::new(slint::VecModel::from(vec![
            HomeTileData {
                id: "light.desk".into(),
                name: "Desk lamp".into(),
                split: true,
                strip: "Off".into(),
                enabled: true,
                ..Default::default()
            },
            HomeTileData {
                id: "light.bay".into(),
                name: "Bay window".into(),
                on: true,
                split: true,
                strip: "70%".into(),
                level: 70,
                enabled: true,
                ..Default::default()
            },
            HomeTileData {
                id: "light.porch".into(),
                name: "Porch".into(),
                line: "Unavailable".into(),
                split: true,
                strip: "Off".into(),
                enabled: false,
                ..Default::default()
            },
        ])));
        slint::platform::update_timers_and_animations();
        visible_by_label(&window, "Home")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(
            next_action(),
            Some(UiAction::ShowSection(Section::Home)),
            "the rail shows Home when it's set up"
        );
        visible_by_label(&window, "Downstairs")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(next_action(), Some(UiAction::HomePage(1)));
        visible_by_label(&window, "Desk lamp")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(next_action(), Some(UiAction::HomeTile("light.desk".into())));
        visible_by_label(&window, "Porch")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(next_action(), None, "a greyed tile does nothing");
        visible_by_label(&window, "70%")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(next_action(), Some(UiAction::HomeStrip("light.bay".into())));
        window.set_mini_visible(true);
        window.set_track_title("Mini song".into());
        slint::platform::update_timers_and_animations();
        visible_by_label(&window, "Mini song");
        window.set_home_bar_visible(true);
        window.set_home_bar_name("Bay window".into());
        window.set_home_bar_level_text("70%".into());
        window.set_home_bar_level(70);
        window.set_home_bar_on(true);
        slint::platform::update_timers_and_animations();
        assert!(
            ElementHandle::find_by_accessible_label(&window, "Mini song")
                .next()
                .is_none(),
            "the brightness bar takes the music bar's place"
        );
        visible_by_label(&window, "Turn off");
        // A tap on the slider is a drag that ends at once: the release always follows.
        visible_by_label(&window, "Brightness")
            .single_click(PointerEventButton::Left)
            .await;
        let sent: Vec<UiAction> = std::iter::from_fn(&mut next_action).collect();
        assert!(
            matches!(
                sent.as_slice(),
                [UiAction::HomeBrightness(a), UiAction::HomeBrightnessDone(b)]
                    if (45..=55).contains(a) && a == b
            ),
            "{sent:?}"
        );
        // A drag sends each level once, however often the finger moves within it.
        let track = visible_by_label(&window, "Brightness");
        let (at, size) = (track.absolute_position(), track.size());
        let point = |fraction: f32| {
            LogicalPosition::new(at.x + size.width * fraction, at.y + size.height / 2.0)
        };
        let button = PointerEventButton::Left;
        let w = window.window();
        w.dispatch_event(WindowEvent::PointerPressed {
            position: point(0.2),
            button,
        });
        for fraction in [0.2, 0.2, 0.2, 0.6, 0.6] {
            w.dispatch_event(WindowEvent::PointerMoved {
                position: point(fraction),
            });
        }
        w.dispatch_event(WindowEvent::PointerReleased {
            position: point(0.6),
            button,
        });
        let sent: Vec<UiAction> = std::iter::from_fn(&mut next_action).collect();
        assert!(
            matches!(
                sent.as_slice(),
                [
                    UiAction::HomeBrightness(a),
                    UiAction::HomeBrightness(b),
                    UiAction::HomeBrightnessDone(c),
                ] if (15..=25).contains(a) && (55..=65).contains(b) && b == c
            ),
            "{sent:?}"
        );
        visible_by_label(&window, "Back to the music")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(next_action(), Some(UiAction::HomeBarClose));
        window.set_home_bar_visible(false);
        slint::platform::update_timers_and_animations();
        visible_by_label(&window, "Mini song");
        window.set_mini_visible(false);
        window.set_track_title("".into());
        window.set_home_enabled(false);

        // Now Playing: a long title stops at two lines, so the volume row stays on screen.
        window.set_screen(ScreenKind::NowPlaying);
        window.set_track_title(
            "Free Fallin' - Live at the Nokia Theatre, Los Angeles, CA - December 2007"
                .repeat(4)
                .into(),
        );
        window.set_track_artists("John Mayer".into());
        slint::platform::update_timers_and_animations();
        let sleep = visible_by_label(&window, "Sleep timer");
        let bottom = sleep.absolute_position().y + sleep.size().height;
        assert!(
            bottom <= 480.0,
            "the volume row should be on screen, ends at y={bottom}"
        );
        // AirPlay adds its label above the title; the volume row still fits.
        window.set_now_airplay(true);
        slint::platform::update_timers_and_animations();
        let sleep = visible_by_label(&window, "Sleep timer");
        let bottom = sleep.absolute_position().y + sleep.size().height;
        assert!(
            bottom <= 480.0,
            "with AirPlay the volume row should be on screen, ends at y={bottom}"
        );
        window.set_now_airplay(false);
        window.set_track_title("".into());
        window.set_track_artists("".into());
        window.set_screen(ScreenKind::Grid);

        // Keyboard: Shift makes the next letter uppercase, then turns itself off.
        window.set_keyboard_open(true);
        let typed = Rc::new(std::cell::RefCell::new(String::new()));
        let t = typed.clone();
        window.on_key_pressed(move |k| t.borrow_mut().push_str(&k));
        visible_by_label(&window, "Shift")
            .single_click(PointerEventButton::Left)
            .await;
        visible_by_label(&window, "K")
            .single_click(PointerEventButton::Left)
            .await;
        visible_by_label(&window, "i")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(typed.borrow().as_str(), "Ki");

        // Search: scrolling the results hides the keyboard; new results while typing don't.
        window.set_screen(ScreenKind::Search);
        window.set_keyboard_open(true);
        window.set_search_query("be".into());
        window.set_search_state(ziggy_player::LoadState::Ready);
        let rows = |n: usize| {
            slint::ModelRc::new(slint::VecModel::from(
                (0..n)
                    .map(|i| ziggy_player::SearchRowData {
                        kind: 1,
                        title: format!("Song {i}").into(),
                        uri: format!("spotify:track:{i}").into(),
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
            ))
        };
        let closed = Rc::new(Cell::new(0));
        let c = closed.clone();
        window.on_close_keyboard(move || c.set(c.get() + 1));
        window.set_search_rows(rows(30));
        slint::platform::update_timers_and_animations();
        window.set_search_rows(rows(3));
        slint::platform::update_timers_and_animations();
        assert_eq!(closed.get(), 0, "new results leave the keyboard open");
        window.set_search_rows(rows(30));
        slint::platform::update_timers_and_animations();
        window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(400.0, 170.0),
                delta_x: 0.0,
                delta_y: -200.0,
            });
        slint::platform::update_timers_and_animations();
        assert_eq!(closed.get(), 1, "scrolling the results hides the keyboard");
        // Clear sits left of the microphone, so it isn't beside the close button.
        window.set_voice_enabled(true);
        slint::platform::update_timers_and_animations();
        let clear_x = visible_by_label(&window, "Clear search")
            .absolute_position()
            .x;
        let mic_x = visible_by_label(&window, "Ask by voice")
            .absolute_position()
            .x;
        assert!(
            clear_x < mic_x,
            "clear at x={clear_x}, microphone at x={mic_x}"
        );
        window.set_voice_enabled(false);
        window.set_keyboard_open(false);
        window.set_screen(ScreenKind::Grid);

        // The add sheet: the song's album can be saved from it.
        window.set_picker_album("Graceland".into());
        window.set_picker_open(true);
        let saved = Rc::new(Cell::new(0));
        let sv = saved.clone();
        window.on_pick_album(move || sv.set(sv.get() + 1));
        visible_by_label(&window, "Save album: Graceland")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(saved.get(), 1, "the album row saves the album");
        window.set_picker_open(false);
        window.set_picker_album("".into());

        // Albums and Artists: the plus opens search.
        window.set_can_find(true);
        let found = Rc::new(Cell::new(0));
        let f = found.clone();
        window.on_find_for_section(move || f.set(f.get() + 1));
        visible_by_label(&window, "Find more")
            .single_click(PointerEventButton::Left)
            .await;
        assert_eq!(found.get(), 1, "the plus opens search");
        window.set_can_find(false);

        slint::quit_event_loop().unwrap();
    })
    .unwrap();
    slint::run_event_loop().unwrap();
}
