//! Covers in a long list, through the real UI: only what's on screen is loaded.

use std::time::Duration;

use i_slint_backend_testing::ElementHandle;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalPosition};
use tokio::sync::mpsc::UnboundedReceiver;
use ziggy_player::app::{Core, CoreConfig, Input, LibraryUpdate, UiAction};
use ziggy_player::images::Loaded;
use ziggy_player::model::{Collection, CollectionKind, Section};
use ziggy_player::{AppWindow, ui_bridge};

async fn settle() {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(5));
        let _ = tx.send(());
    });
    let _ = rx.await;
}

/// The headless window never draws. Looking through its elements makes the rows on screen, as
/// drawing would.
async fn draw(window: &AppWindow) {
    settle().await;
    ElementHandle::find_by_accessible_label(window, "").count();
    settle().await;
}

fn asked(rx: &mut UnboundedReceiver<String>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn scroll(window: &AppWindow, by: f32) {
    window
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(400.0, 300.0),
            delta_x: 0.0,
            delta_y: by,
        });
}

/// Peak-ish memory of this process, for the printed figures only.
fn memory_mb() -> u64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output();
    out.ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        })
        .map_or(0, |kb| kb / 1024)
}

#[test]
fn a_long_list_loads_only_the_covers_on_screen() {
    const ALBUMS: usize = 500;
    i_slint_backend_testing::init_integration_test_with_system_time();
    slint::spawn_local(async move {
        let window = AppWindow::new().unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        ui_bridge::install(&window, tx);
        window.show().unwrap();
        let config = CoreConfig {
            dim_after_ms: 60_000,
            off_after_ms: 120_000,
            initial_volume: 50,
            device_name: "Test".into(),
            speaker: None,
            saved: Default::default(),
            bluetooth: true,
            books_user: None,
            books_config_url: None,
            voice: false,
            home: Vec::new(),
            airplay: false,
            wifi_picker: false,
            spotify: true,
            my_music: false,
            music_share_available: false,
            music_share_default: false,
        };
        let (mut core, _) = Core::new(config, 0);
        core.handle(Input::Ui(UiAction::ShowSection(Section::Albums)), 1);
        let items = (0..ALBUMS)
            .map(|i| Collection {
                uri: format!("spotify:album:a{i}"),
                kind: CollectionKind::Album,
                name: format!("Album {i}"),
                image_url: Some(format!("https://example.test/{i}")),
                ..Default::default()
            })
            .collect();
        let section = Section::Albums;
        core.handle(Input::Library(LibraryUpdate::Section { section, items }), 1);
        ui_bridge::publish(core.state().clone());
        draw(&window).await;
        let before = memory_mb();

        let first = asked(&mut rx);
        assert!(!first.is_empty(), "the covers on screen are asked for");
        assert!(first.len() <= 16, "only those: {}", first.len());
        assert!(first.contains(&"https://example.test/0".to_string()));

        // A cover that arrives shows without asking for anything else.
        let cover = || Loaded::Image(image::RgbaImage::from_pixel(160, 160, image::Rgba([1; 4])));
        for url in first {
            ui_bridge::deliver_image(url, cover());
        }
        draw(&window).await;
        assert_eq!(asked(&mut rx), Vec::<String>::new());

        // One passed over while still on screen is asked for again.
        scroll(&window, -400.0);
        draw(&window).await;
        let next = asked(&mut rx);
        assert!(!next.is_empty(), "scrolling asks for the next ones");
        ui_bridge::deliver_image(next[0].clone(), Loaded::Skipped);
        draw(&window).await;
        assert_eq!(asked(&mut rx), vec![next[0].clone()]);
        for url in next {
            ui_bridge::deliver_image(url, cover());
        }

        // Down to the end, a page at a time.
        let mut total = 0;
        for _ in 0..90 {
            scroll(&window, -400.0);
            draw(&window).await;
            for url in asked(&mut rx) {
                total += 1;
                ui_bridge::deliver_image(url, cover());
            }
        }
        draw(&window).await;
        assert!(total > ALBUMS / 2, "scrolled through the list: {total}");
        println!(
            "{ALBUMS} albums scrolled: {before} MB before, {} MB after",
            memory_mb()
        );

        // Back at the top, the first covers were let go and load again.
        scroll(&window, 100_000.0);
        draw(&window).await;
        assert!(asked(&mut rx).contains(&"https://example.test/0".to_string()));

        // Away from the list, a new state asks for none of its covers.
        core.handle(Input::Ui(UiAction::ShowSection(Section::Settings)), 2);
        ui_bridge::publish(core.state().clone());
        draw(&window).await;
        assert_eq!(asked(&mut rx), Vec::<String>::new());
        slint::quit_event_loop().unwrap();
    })
    .unwrap();
    slint::run_event_loop().unwrap();
}
