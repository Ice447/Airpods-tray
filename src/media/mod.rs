// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure in-ear auto-pause state machine and D-Bus MPRIS media controller.

use crate::protocol::aacp::EarDetection;
use tracing::{debug, info, warn};
use zbus::Connection;
use zbus::fdo::DBusProxy;

const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

/// Action emitted by [`AutoPauseState`] on ear-detection transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    None,
    PauseActive,
    ResumePaused,
}

/// Tracks ear-detection transitions to drive smart pause/resume behavior.
///
/// The first reading after a Bluetooth connection is treated as baseline only
/// so connecting does not unexpectedly interrupt playback.
#[derive(Debug, Default)]
pub struct AutoPauseState {
    previous_in_ear: Option<u8>,
    paused_by_us: Vec<String>,
}

impl AutoPauseState {
    pub fn reset(&mut self) {
        self.previous_in_ear = None;
        self.paused_by_us.clear();
    }

    /// Records newly paused players without overwriting players that were
    /// already paused on an earlier transition (e.g. `2 -> 1` followed by `1 -> 0`).
    pub fn merge_paused_players(&mut self, players: Vec<String>) {
        for player in players {
            if !self.paused_by_us.contains(&player) {
                self.paused_by_us.push(player);
            }
        }
    }

    pub fn take_paused_players(&mut self) -> Vec<String> {
        std::mem::take(&mut self.paused_by_us)
    }

    pub fn on_ear_detection(&mut self, detection: EarDetection, enabled: bool) -> MediaAction {
        let now_in_ear = detection.in_ear_count();
        let Some(prev_in_ear) = self.previous_in_ear.replace(now_in_ear) else {
            return MediaAction::None;
        };

        if !enabled || prev_in_ear == now_in_ear {
            return MediaAction::None;
        }

        if now_in_ear < prev_in_ear {
            // One or both earbuds were removed.
            MediaAction::PauseActive
        } else if now_in_ear > prev_in_ear && !self.paused_by_us.is_empty() {
            // Earbud reinserted after we paused playback.
            MediaAction::ResumePaused
        } else {
            MediaAction::None
        }
    }
}

/// Pauses all currently playing MPRIS media players and returns their bus names.
pub async fn pause_playing_players() -> Vec<String> {
    let connection = match Connection::session().await {
        Ok(conn) => conn,
        Err(err) => {
            warn!(%err, "failed to connect to session D-Bus for MPRIS pause");
            return Vec::new();
        }
    };

    let names = match list_mpris_players(&connection).await {
        Ok(names) => names,
        Err(err) => {
            warn!(%err, "failed to enumerate MPRIS players");
            return Vec::new();
        }
    };

    let mut paused = Vec::new();
    for bus_name in names {
        let Ok(proxy) = zbus::Proxy::new(
            &connection,
            bus_name.as_str(),
            MPRIS_PATH,
            MPRIS_PLAYER_IFACE,
        )
        .await
        else {
            continue;
        };

        let status = proxy
            .get_property::<String>("PlaybackStatus")
            .await
            .unwrap_or_default();
        if status != "Playing" {
            continue;
        }

        match proxy.call_noreply("Pause", &()).await {
            Ok(()) => {
                info!(player = %bus_name, "paused media player after AirPod removal");
                paused.push(bus_name);
            }
            Err(err) => {
                warn!(%err, player = %bus_name, "failed to pause MPRIS player");
            }
        }
    }

    paused
}

/// Resumes only the given MPRIS players if they are still present and paused.
pub async fn resume_players(bus_names: Vec<String>) {
    if bus_names.is_empty() {
        return;
    }

    let connection = match Connection::session().await {
        Ok(conn) => conn,
        Err(err) => {
            warn!(%err, "failed to connect to session D-Bus for MPRIS resume");
            return;
        }
    };

    for bus_name in bus_names {
        let Ok(proxy) = zbus::Proxy::new(
            &connection,
            bus_name.as_str(),
            MPRIS_PATH,
            MPRIS_PLAYER_IFACE,
        )
        .await
        else {
            continue;
        };

        let status = proxy
            .get_property::<String>("PlaybackStatus")
            .await
            .unwrap_or_default();
        if status != "Paused" {
            debug!(player = %bus_name, %status, "skipping resume for player not paused");
            continue;
        }

        match proxy.call_noreply("Play", &()).await {
            Ok(()) => {
                info!(player = %bus_name, "resumed media player after AirPod reinsertion");
            }
            Err(err) => {
                warn!(%err, player = %bus_name, "failed to resume MPRIS player");
            }
        }
    }
}

async fn list_mpris_players(connection: &Connection) -> zbus::Result<Vec<String>> {
    let dbus = DBusProxy::new(connection).await?;
    let names = dbus.list_names().await?;
    Ok(names
        .into_iter()
        .map(|name| name.to_string())
        .filter(|name| name.starts_with(MPRIS_PREFIX))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::aacp::EarPlacement;

    fn detection(primary: EarPlacement, secondary: EarPlacement) -> EarDetection {
        EarDetection { primary, secondary }
    }

    #[test]
    fn ignores_initial_snapshot_after_connect() {
        let mut state = AutoPauseState::default();
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), true),
            MediaAction::None
        );
    }

    #[test]
    fn pauses_on_bud_removal_and_resumes_only_when_players_tracked() {
        let mut state = AutoPauseState::default();
        state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), true);

        // Removing one bud pauses active players.
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::OutOfEar, EarPlacement::InEar), true),
            MediaAction::PauseActive
        );
        state.merge_paused_players(vec!["org.mpris.MediaPlayer2.spotify".to_owned()]);

        // Reinserting resumes the tracked player.
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), true),
            MediaAction::ResumePaused
        );
        assert_eq!(
            state.take_paused_players(),
            vec!["org.mpris.MediaPlayer2.spotify".to_owned()]
        );

        // Removing and reinserting when nothing was paused does not resume blindly.
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::InCase, EarPlacement::InCase), true),
            MediaAction::PauseActive
        );
        state.merge_paused_players(Vec::new());
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), true),
            MediaAction::None
        );
    }

    #[test]
    fn preserves_paused_players_across_sequential_removal_and_simultaneous_reinsert() {
        let mut state = AutoPauseState::default();
        state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), true);

        // First bud out (2 -> 1) pauses Spotify and tracks it.
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::OutOfEar, EarPlacement::InEar), true),
            MediaAction::PauseActive
        );
        state.merge_paused_players(vec!["org.mpris.MediaPlayer2.spotify".to_owned()]);

        // Second bud out (1 -> 0) finds nothing playing; must NOT wipe Spotify.
        assert_eq!(
            state.on_ear_detection(
                detection(EarPlacement::OutOfEar, EarPlacement::OutOfEar),
                true
            ),
            MediaAction::PauseActive
        );
        state.merge_paused_players(Vec::new());

        // Putting both back in simultaneously (0 -> 2) must resume Spotify.
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), true),
            MediaAction::ResumePaused
        );
        assert_eq!(
            state.take_paused_players(),
            vec!["org.mpris.MediaPlayer2.spotify".to_owned()]
        );
    }

    #[test]
    fn sequential_reinsert_resumes_once_and_deduplicates_players() {
        let mut state = AutoPauseState::default();
        state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), true);

        assert_eq!(
            state.on_ear_detection(
                detection(EarPlacement::OutOfEar, EarPlacement::OutOfEar),
                true
            ),
            MediaAction::PauseActive
        );
        state.merge_paused_players(vec![
            "org.mpris.MediaPlayer2.spotify".to_owned(),
            "org.mpris.MediaPlayer2.spotify".to_owned(),
        ]);

        // First bud reinserted (0 -> 1) resumes and clears tracked list.
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::OutOfEar), true),
            MediaAction::ResumePaused
        );
        assert_eq!(
            state.take_paused_players(),
            vec!["org.mpris.MediaPlayer2.spotify".to_owned()]
        );

        // Second bud reinserted (1 -> 2) does not double-resume.
        assert_eq!(
            state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), true),
            MediaAction::None
        );
    }

    #[test]
    fn disabled_toggle_emits_no_actions() {
        let mut state = AutoPauseState::default();
        state.on_ear_detection(detection(EarPlacement::InEar, EarPlacement::InEar), false);
        assert_eq!(
            state.on_ear_detection(
                detection(EarPlacement::OutOfEar, EarPlacement::OutOfEar),
                false
            ),
            MediaAction::None
        );
    }
}
