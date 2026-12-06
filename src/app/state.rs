use std::sync::mpsc::{Sender, SyncSender};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Color;

use crate::ui::theme::Theme;

use super::browser::{Browser, ListKind, Selected, View};
use super::keys::{
    self, Action, GLOBAL_PLAYER_KEYS, HELP_KEYS, LIST_KEYS, NAV_KEYS, QUEUE_KEYS, SEARCH_INPUT_KEYS,
};
use super::playback::Playback;
use super::queue::SavedQueue;
use super::reporting::Report;
use super::{AddMode, ApiRequest, TrackSource};
use crate::app::keys::MAXIMIZED_PLAYER_KEYS;
use crate::app::load_state::LoadState;
use crate::backend::PlayerCmd;
#[cfg(feature = "cast")]
use crate::cast::Device;

const MESSAGE_TTL: Duration = Duration::from_secs(5);
const QUIT_CONFIRM: Duration = Duration::from_secs(3);
/// visualizer animation rate while it's on and something audible is playing
const VISUALIZER_FRAME: Duration = Duration::from_millis(33);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    List,
}

/// overlay that takes all input until closed
#[derive(Debug)]
pub enum Modal {
    Search(String),
    Help,
    #[cfg(feature = "cast")]
    Cast(super::cast::Picker),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Browse(Focus),
    Player,
}

pub struct Message {
    pub text: String,
    pub at: Instant,
    pub error: bool,
}

impl Message {
    pub fn error(text: String) -> Self {
        Self {
            text,
            at: Instant::now(),
            error: true,
        }
    }

    pub fn info(text: String) -> Self {
        Self {
            text,
            at: Instant::now(),
            error: false,
        }
    }
}

pub struct AppState {
    pub screen: Screen,
    pub modal: Option<Modal>,
    pub browser: Browser,
    pub playback: Playback,
    quit_armed: Option<Instant>,
    /// a vim-style count typed before a motion, e.g. "20" before `j`; only accumulates
    /// while a list has focus, so it never competes with the sidebar's digit jump keys
    pub pending_count: Option<u32>,
    /// new server address found by rediscovery, saved to the state on exit
    pub server_url: Option<String>,
    /// colour for focus, selection and highlights, from `accent_color` in the config
    pub accent: Color,
    #[cfg(feature = "cast")]
    pub static_cast_devices: Vec<Device>,
    pub message: Option<Message>,
    pub quit: bool,
    pub backend: u64,
    #[cfg(feature = "cast")]
    pub(super) cast: super::cast::CastState,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        api: SyncSender<ApiRequest>,
        reports: Sender<Vec<Report>>,
        player: SyncSender<PlayerCmd>,
        volume: f32,
        saved: Option<SavedQueue>,
        art_picker: ratatui_image::picker::Picker,
        viz: crate::audio::output::VizHandle,
        viz_rate: u32,
        #[cfg(feature = "cast")] cast: super::cast::CastState,
        #[cfg(feature = "cast")] static_cast_devices: Vec<Device>,
    ) -> Self {
        Self {
            screen: Screen::Browse(Focus::List),
            modal: None,
            browser: Browser::new(api.clone()),
            #[cfg(feature = "cast")]
            cast,
            #[cfg(feature = "cast")]
            static_cast_devices,
            backend: 0,
            playback: Playback::new(
                api, reports, player, volume, saved, art_picker, viz, viz_rate,
            ),
            quit_armed: None,
            pending_count: None,
            server_url: None,
            accent: Theme::default_accent(),
            message: None,
            quit: false,
        }
    }

    /// applies `accent_color` from the config, keeping the default and saying so when it won't parse
    pub fn set_accent(&mut self, name: Option<&str>) {
        let Some(name) = name else { return };
        match name.parse() {
            Ok(c) => self.accent = c,
            Err(_) => self.error(format!("unknown accent_color {name:?}, using the default")),
        }
    }

    pub fn error(&mut self, text: String) {
        tracing::warn!("{text}");
        self.message = Some(Message::error(text));
    }

    pub fn info(&mut self, text: String) {
        self.message = Some(Message::info(text));
    }

    /// how long until the transient message should disappear
    pub fn next_deadline(&self) -> Option<Duration> {
        let message = self
            .message
            .as_ref()
            .map(|m| MESSAGE_TTL.saturating_sub(m.at.elapsed()));
        let visualizer = self
            .playback
            .visualizer_active()
            .then_some(VISUALIZER_FRAME);
        [message, visualizer].into_iter().flatten().min()
    }

    pub fn expire_message(&mut self) {
        if self.next_deadline().is_some_and(|d| d.is_zero()) {
            self.message = None;
        }
    }

    /// number of rows in the current list (the queue view renders the queue itself)
    fn list_len(&self) -> usize {
        match self.browser.view() {
            Some(v) if matches!(v.kind, ListKind::Queue) => self.playback.queue.len(),
            Some(v) => v.items.len(),
            None => 0,
        }
    }

    pub fn get_supported_actions(&self) -> Vec<Action> {
        let groups: &[&[Action]] = match (&self.modal, self.screen) {
            (Some(Modal::Search(_)), _) => &[SEARCH_INPUT_KEYS],
            (Some(Modal::Help), _) => &[HELP_KEYS],
            #[cfg(feature = "cast")]
            (Some(Modal::Cast(_)), _) => &[keys::CAST_KEYS],
            (None, Screen::Player) => &[MAXIMIZED_PLAYER_KEYS, GLOBAL_PLAYER_KEYS],
            (None, Screen::Browse(Focus::Sidebar)) => &[NAV_KEYS, GLOBAL_PLAYER_KEYS],
            (None, Screen::Browse(Focus::List)) => match self.browser.view().map(|v| &v.kind) {
                Some(ListKind::Queue) => &[QUEUE_KEYS, NAV_KEYS, GLOBAL_PLAYER_KEYS],
                Some(_) => &[LIST_KEYS, NAV_KEYS, GLOBAL_PLAYER_KEYS],
                None => &[],
            },
        };
        groups.concat()
    }

    pub fn on_key(&mut self, k: KeyEvent) {
        if matches!(self.modal, Some(Modal::Search(_))) {
            return self.on_search_key(k);
        }
        // only while a list has focus, so digits still jump sidebar sections (1-6) as
        // before; a leading 0 is left alone (nothing is bound to it) like vim's `0` motion
        if self.screen == Screen::Browse(Focus::List)
            && self.modal.is_none()
            && let KeyCode::Char(c @ '0'..='9') = k.code
            && (c != '0' || self.pending_count.is_some())
        {
            let digit = u32::from(c as u8 - b'0');
            self.pending_count = Some(
                self.pending_count
                    .unwrap_or(0)
                    .saturating_mul(10)
                    .saturating_add(digit)
                    .min(9999),
            );
            return;
        }
        if let Some(action) = keys::lookup(k, &self.get_supported_actions()) {
            self.on_action(action);
        } else {
            self.pending_count = None;
        }
    }

    fn on_action(&mut self, action: Action) {
        if !self.get_supported_actions().contains(&action) {
            return;
        }
        // every key the help modal accepts closes it
        if matches!(self.modal, Some(Modal::Help)) {
            self.modal = None;
            return;
        }
        #[cfg(feature = "cast")]
        if matches!(self.modal, Some(Modal::Cast(_))) {
            return self.on_cast_key(action);
        }

        let count = self.pending_count.take();
        let half = (self.browser.list_height / 2).max(1) as isize;
        match action {
            Action::Down => self.move_by(count.unwrap_or(1) as isize),
            Action::Up => self.move_by(-(count.unwrap_or(1) as isize)),
            Action::Top => self.jump_or(count, isize::MIN / 2),
            Action::Bottom => self.jump_or(count, isize::MAX / 2),
            Action::HalfDown => self.move_by(half),
            Action::HalfUp => self.move_by(-half),
            Action::Open => self.open(),
            Action::Back => self.back(),
            Action::ToggleFocus => {
                if let Screen::Browse(f) = &mut self.screen {
                    *f = match f {
                        Focus::Sidebar => Focus::List,
                        Focus::List => Focus::Sidebar,
                    };
                }
            }
            Action::PlayPause => self.playback.toggle_pause(),
            Action::Next => self.playback.skip(),
            Action::Previous => self.playback.previous(),
            Action::SeekForward => self.playback.seek_by(true),
            Action::SeekBack => self.playback.seek_by(false),
            Action::VolumeUp => self.playback.change_volume(true),
            Action::VolumeDown => self.playback.change_volume(false),
            Action::Shuffle => self.playback.toggle_shuffle(),
            Action::Repeat => self.playback.cycle_repeat(),
            Action::Append => self.add_selected(AddMode::Append),
            Action::PlayNext => self.add_selected(AddMode::Next),
            Action::Remove => self.queue_edit(|p, i| {
                p.remove_at(i);
                i
            }),
            Action::MoveDown => self.queue_edit(|p, i| p.move_at(i, true)),
            Action::MoveUp => self.queue_edit(|p, i| p.move_at(i, false)),
            Action::Clear => self.queue_edit(|p, _| {
                p.clear_queue();
                0
            }),
            Action::Search => {
                self.browser.show_search();
                self.screen = Screen::Browse(Focus::List);
                self.modal = Some(Modal::Search(String::new()));
            }
            Action::Help => self.modal = Some(Modal::Help),
            Action::Quit => self.request_quit(),
            // Play is always shuffled when playing on Artist level
            Action::Play => self.add_selected(AddMode::PlayFromStart),
            Action::PlayShuffle => self.add_selected(AddMode::PlayShuffled),
            Action::TogglePlayer => {
                self.screen = match self.screen {
                    Screen::Browse(_) => Screen::Player,
                    Screen::Player => Screen::Browse(Focus::List),
                }
            }
            // routed through on_search_key while the search modal is open, never via lookup
            Action::SearchSubmit | Action::SearchCancel => {}
            Action::ToggleLyrics => self.playback.toggle_lyrics(),
            Action::ToggleVisualizer => self.playback.toggle_visualizer(),
            Action::Radio => self.start_radio(),
            #[cfg(feature = "cast")]
            Action::Cast => self.open_cast_picker(),
        }
    }

    fn move_by(&mut self, delta: isize) {
        match self.screen {
            Screen::Browse(Focus::Sidebar) => self.browser.move_section(delta),
            Screen::Browse(Focus::List) => {
                let len = self.list_len();
                self.browser.move_selection(delta, len);
            }
            Screen::Player => {
                if let LoadState::Loaded(l) = &self.playback.lyrics.lyrics
                    && !l.timed
                {
                    self.playback.lyrics_offset = self
                        .playback
                        .lyrics_offset
                        .saturating_add_signed(delta)
                        .min(l.lines.len().saturating_sub(1));
                }
            }
        }
    }

    /// with a count: jumps to that absolute (1-indexed) row.
    /// without one: falls back to `sentinel`, a `move_by` delta large enough to clamp
    /// to the first (negative) or last (positive) row.
    fn jump_or(&mut self, count: Option<u32>, sentinel: isize) {
        match count {
            Some(n) => {
                let target = n.saturating_sub(1) as usize;
                let current = self.browser.view().map_or(0, |v| v.selected);
                self.move_by(target as isize - current as isize);
            }
            None => self.move_by(sentinel),
        }
    }

    fn open(&mut self) {
        if self.screen == Screen::Browse(Focus::Sidebar) {
            self.screen = Screen::Browse(Focus::List);
            return;
        }
        let Some(v) = self.browser.view() else { return };
        if matches!(v.kind, ListKind::Queue) {
            return self.playback.play_index(v.selected);
        }
        let (kind, title) = match v.selected() {
            Some(Selected::Artist(a)) => (
                ListKind::ArtistAlbums(a.rating_key.clone()),
                a.title.clone(),
            ),
            Some(Selected::Album(a)) => {
                let title = if a.parent_title.is_empty() {
                    a.title.clone()
                } else {
                    format!("{} — {}", a.title, a.parent_title)
                };
                (ListKind::AlbumTracks(a.rating_key.clone()), title)
            }
            Some(Selected::Playlist(p)) => (
                ListKind::PlaylistTracks(p.rating_key.clone()),
                p.title.clone(),
            ),
            Some(Selected::Mood(m)) => (ListKind::MoodTracks(m.key.clone()), m.title.clone()),
            Some(Selected::Track(_, Some(list))) => {
                return self.playback.play_tracks(list.to_vec(), v.selected);
            }
            Some(Selected::Track(t, None)) => return self.playback.play_from_album(t.clone()),
            None => return,
        };
        self.browser.push(kind, title);
    }

    /// `a` / `n`: queues the selected track directly, or fetches every track of an album, artist or playlist
    fn add_selected(&mut self, mode: AddMode) {
        let source = match self.browser.view().and_then(View::selected) {
            Some(Selected::Track(t, _)) => return self.playback.add_tracks(mode, vec![t.clone()]),
            Some(Selected::Album(a)) => TrackSource::Album(a.rating_key.clone()),
            Some(Selected::Artist(a)) => TrackSource::Artist(a.rating_key.clone()),
            Some(Selected::Playlist(p)) => TrackSource::Playlist(p.rating_key.clone()),
            Some(Selected::Mood(m)) => TrackSource::Mood(m.key.clone()),
            None => return,
        };
        self.playback.add_source(source, mode);
    }

    /// `R`: a shuffled mix of the selected (or currently playing) artist and similar artists,
    /// replacing the queue
    fn start_radio(&mut self) {
        let artist = match self.browser.view().and_then(View::selected) {
            Some(Selected::Artist(a)) => Some(a.rating_key.clone()),
            Some(Selected::Track(t, _)) => Some(t.grandparent_rating_key.clone()),
            _ => None,
        }
        .or_else(|| {
            self.playback
                .now
                .track
                .as_ref()
                .map(|t| t.grandparent_rating_key.clone())
        });
        let Some(artist) = artist else {
            self.error("radio: select an artist or track, or play something first".to_owned());
            return;
        };
        self.playback
            .add_source(TrackSource::ArtistRadio(artist), AddMode::PlayShuffled);
    }

    /// applies `f` to the selected queue entry; `f` returns the index to select afterwards
    fn queue_edit(&mut self, f: impl FnOnce(&mut Playback, usize) -> usize) {
        let Some(v) = self.browser.view_mut() else {
            return;
        };
        let i = f(&mut self.playback, v.selected);
        v.selected = i.min(self.playback.queue.len().saturating_sub(1));
    }

    fn back(&mut self) {
        if self.screen == Screen::Browse(Focus::List) && self.browser.stack.len() > 1 {
            self.browser.stack.pop();
        } else {
            self.screen = Screen::Browse(Focus::Sidebar);
        }
    }

    /// quits right away unless something is playing, then asks for a second `q`
    fn request_quit(&mut self) {
        let now = &self.playback.now;
        let playing = now.track.is_some() && !now.paused;
        if !playing || self.quit_armed.is_some_and(|t| t.elapsed() < QUIT_CONFIRM) {
            self.quit = true;
        } else {
            self.quit_armed = Some(Instant::now());
            self.info("press q again to quit".into());
        }
    }

    /// keys typed while the search modal is open
    fn on_search_key(&mut self, k: KeyEvent) {
        let Some(Modal::Search(input)) = &mut self.modal else {
            return;
        };
        match keys::lookup(k, SEARCH_INPUT_KEYS) {
            Some(Action::SearchCancel) => self.modal = None,
            Some(Action::SearchSubmit) => {
                let query = input.trim().to_owned();
                self.modal = None;
                if !query.is_empty()
                    && let Err(e) = self.browser.search(query)
                {
                    self.error(e);
                }
            }
            _ => match k.code {
                KeyCode::Backspace => {
                    input.pop();
                }
                KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => input.clear(),
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => input.push(c),
                _ => {}
            },
        }
    }
}
