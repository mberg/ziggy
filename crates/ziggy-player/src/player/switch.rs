//! Moves the sound to another speaker while the player runs. Spotify's player is stopped and
//! started again on the new output, or a Sonos room takes its place. The card's player and
//! AirPlay follow the shared output by themselves.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

use super::router::Control;
use crate::app::{Input, PlayerCommand};

/// The PipeWire node this player's own sound goes to; None for the headphone jack.
pub type SharedOutput = Arc<RwLock<Option<String>>>;

/// How long a player may take to stop when its commands end, before it's stopped regardless.
const STOP_TIMEOUT: Duration = Duration::from_secs(4);
/// How long a Bluetooth speaker may take to show up in PipeWire once it's connected.
const SINK_TIMEOUT: Duration = Duration::from_secs(8);

/// A running player. It stops when its commands end.
pub struct Engine {
    pub commands: UnboundedSender<PlayerCommand>,
    pub task: JoinHandle<()>,
}

/// Where the sound should go.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// A Bluetooth speaker's node; None for the headphone jack.
    pub node: Option<String>,
    /// The room that plays instead of this player.
    pub sonos: Option<crate::settings::SonosRoom>,
    pub volume: u8,
}

/// Starts Spotify's player for a target, reporting to the channel.
pub type StartEngine = Box<dyn Fn(&Target, UnboundedSender<Input>) -> Engine + Send>;

/// Spotify's player as it is now, and how to start another. None on a card-only player.
pub type Replaceable = (JoinHandle<()>, StartEngine);

pub fn spawn(
    spotify: Option<Replaceable>,
    output: SharedOutput,
    router: UnboundedSender<Control>,
) -> UnboundedSender<Target> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(run(spotify, output, router, rx));
    tx
}

async fn run(
    mut spotify: Option<Replaceable>,
    output: SharedOutput,
    router: UnboundedSender<Control>,
    mut targets: UnboundedReceiver<Target>,
) {
    while let Some(mut target) = targets.recv().await {
        if let Some((task, _)) = &mut spotify {
            // Without the router its commands end, and it stops. The old one has to be gone
            // first: two can't share Soloist's data or its port.
            let _ = router.send(Control::Detach);
            if tokio::time::timeout(STOP_TIMEOUT, &mut *task)
                .await
                .is_err()
            {
                tracing::warn!("the old player didn't stop in time; stopping it regardless");
                task.abort();
                let _ = task.await;
            }
        }
        // Several taps in a row: only the last one counts.
        while let Ok(newer) = targets.try_recv() {
            target = newer;
        }
        if let Some(node) = &target.node
            && cfg!(target_os = "linux")
            && !super::soloist::wait_for_node(node, SINK_TIMEOUT).await
        {
            tracing::warn!("{node} isn't there yet; trying it anyway");
        }
        *output.write().unwrap() = target.node.clone();
        let engine = spotify.as_mut().map(|(task, start)| {
            let (updates, reports) = mpsc::unbounded_channel();
            let engine = start(&target, updates);
            *task = engine.task;
            (engine.commands, reports)
        });
        let _ = router.send(Control::Attach {
            spotify: engine,
            // A Sonos room keeps its own volume.
            volume: target.sonos.is_none().then_some(target.volume),
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::app::PlayerUpdate;

    fn target(node: &str) -> Target {
        Target {
            node: Some(node.into()),
            sonos: None,
            volume: 40,
        }
    }

    /// A player that notes when it starts and stops, and never two at once.
    fn engine(
        name: String,
        log: Arc<Mutex<Vec<String>>>,
        updates: UnboundedSender<Input>,
    ) -> Engine {
        let (commands, mut rx) = mpsc::unbounded_channel();
        log.lock().unwrap().push(format!("start {name}"));
        let task = tokio::spawn(async move {
            let _ = updates.send(Input::Player(PlayerUpdate::Connected));
            while let Some(command) = rx.recv().await {
                log.lock().unwrap().push(format!("{name} {command:?}"));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            log.lock().unwrap().push(format!("stop {name}"));
        });
        Engine { commands, task }
    }

    #[cfg(not(target_os = "linux"))]
    #[tokio::test]
    async fn the_old_player_finishes_before_the_new_one_starts() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let (inputs, mut heard) = mpsc::unbounded_channel();
        let (local, mut local_commands) = mpsc::unbounded_channel();
        let (_local_updates, local_rx) = mpsc::unbounded_channel();
        let (updates, reports) = mpsc::unbounded_channel();
        let first = engine("jack".into(), log.clone(), updates);
        let (player, control) =
            super::super::router::spawn(Some((first.commands, reports)), (local, local_rx), inputs);
        let output = SharedOutput::default();
        let start_log = log.clone();
        let targets = spawn(
            Some((
                first.task,
                Box::new(move |t, updates| {
                    engine(t.node.clone().unwrap(), start_log.clone(), updates)
                }),
            )),
            output.clone(),
            control,
        );
        let connected = Some(Input::Player(PlayerUpdate::Connected));
        assert_eq!(heard.recv().await, connected);
        // The pause sent just before the move still reaches the old player.
        player.send(PlayerCommand::Pause).unwrap();
        targets.send(target("boombox")).unwrap();
        assert_eq!(heard.recv().await, connected);
        assert_eq!(output.read().unwrap().as_deref(), Some("boombox"));
        assert_eq!(
            local_commands.recv().await,
            Some(PlayerCommand::SetVolume { percent: 40 })
        );
        player.send(PlayerCommand::Play).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            *log.lock().unwrap(),
            [
                "start jack",
                "jack Pause",
                "stop jack",
                "start boombox",
                "boombox Play"
            ]
        );
    }
}
