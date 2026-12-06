use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Flex, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Widget};
use ratatui_image::{FontSize, Image};
use unicode_width::UnicodeWidthStr;

use crate::app::browser::ListKind;
use crate::app::load_state::LoadState;
use crate::app::now_playing::NowPlaying;
use crate::app::queue::Repeat;
use crate::app::state::AppState;
use crate::plex::models::{Track, TrackLyrics};
use crate::ui::string_formatting::{fit, fmt_ms, truncate};
use crate::ui::theme::{THEME, frequency_color};
use crate::ui::track_row;

fn player_title(action: &str, accent: Color) -> Vec<Span<'static>> {
    vec![
        Span::raw(" Player <"),
        Span::styled("m", Style::new().fg(accent).add_modifier(Modifier::BOLD)),
        Span::raw(format!(" {action}>")),
    ]
}

const INFO_LINES: u16 = 4;
/// total height of the mirrored spectrum strip under the timeline
const VIZ_ROWS: u16 = 4;
const LYRICS_OFFSET: usize = 1;

pub fn draw_minimized_player(f: &mut Frame, s: &AppState, area: Rect) {
    let block = Block::bordered()
        .title(player_title("maximize", s.accent))
        .border_style(Style::new().fg(THEME.border));
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(block, area);
    f.render_widget(Paragraph::new(info_lines(s, inner.width as usize)), inner);
}

pub fn draw_maximized_player(f: &mut Frame, s: &mut AppState, area: Rect) {
    let block = Block::bordered()
        .title(player_title("minimize", s.accent))
        .border_style(Style::new().fg(s.accent));
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(block, area);
    let Some(track) = s.playback.now.track.clone() else {
        f.render_widget(Paragraph::new(info_lines(s, inner.width as usize)), inner);
        return;
    };

    let cover = if track.thumb.is_empty() {
        None
    } else {
        let FontSize {
            width: cw,
            height: ch,
        } = s.playback.art_picker().font_size();
        let ratio = f32::from(ch) / f32::from(cw);
        let rows = inner
            .height
            .min(16)
            .min((f32::from(inner.width / 3) / ratio) as u16);
        let cols = (f32::from(rows) * ratio).round() as u16;
        (rows >= 4).then_some((cols, rows))
    };

    let show_mid = s.playback.lyrics_enabled;
    let min_header = if s.playback.visualizer_enabled {
        INFO_LINES + 1 + VIZ_ROWS
    } else {
        INFO_LINES
    };
    let header_height =
        Constraint::Length(cover.map_or(min_header, |(_, rows)| rows.max(min_header)));
    let [header, mid_area, list] = if show_mid {
        Layout::vertical([header_height, Constraint::Min(6), Constraint::Fill(1)])
            .spacing(1)
            .areas(inner)
    } else {
        let [header, list] = Layout::vertical([header_height, Constraint::Fill(1)])
            .spacing(1)
            .areas(inner);
        [header, Rect::default(), list]
    };

    let info = match cover {
        Some((cols, rows)) => {
            let [art_area, info] =
                Layout::horizontal([Constraint::Length(cols), Constraint::Fill(1)])
                    .spacing(2)
                    .areas(header);
            if let Some(proto) = s.playback.art_protocol(&track.thumb, (cols, rows)) {
                f.render_widget(Image::new(proto), art_area);
            }
            info
        }
        None => header,
    };

    // the visualizer sits directly under the timeline, so it isn't centered along
    // with the rest of the info block when it's on
    let (info, viz_area) = if s.playback.visualizer_enabled {
        let [info, viz_area] =
            Layout::vertical([Constraint::Length(INFO_LINES), Constraint::Fill(1)])
                .spacing(1)
                .areas(info);
        (info, Some(viz_area))
    } else {
        let [info] = Layout::vertical([Constraint::Length(INFO_LINES)])
            .spacing(1)
            .flex(Flex::Center)
            .areas(info);
        (info, None)
    };

    if s.playback.lyrics_enabled {
        f.render_widget(
            Paragraph::new(lyrics(s, mid_area.height as usize)),
            mid_area,
        );
    }
    if let Some(viz_area) = viz_area {
        if s.playback.now.track.is_some() {
            s.playback.visualizer.update();
        }
        f.render_widget(
            Spectrum {
                bars: &s.playback.visualizer.bars,
                peaks: &s.playback.visualizer.peaks,
            },
            viz_area,
        );
    }
    f.render_widget(Paragraph::new(info_lines(s, info.width as usize)), info);

    let queue = &s.playback.queue;
    let width = list.width as usize;
    let next = queue.current.map_or(0, |i| i + 1);

    if list.height < 2 || next >= queue.len() {
        return;
    }

    let mut lines = vec![section_title("up next")];

    lines.extend(
        queue.entries[next..]
            .iter()
            .map(|e| {
                let (left, right) = track_row(&ListKind::Queue, &e.track, false);
                Line::raw(fit(&left, &right, width))
            })
            .take(list.height as usize - 1),
    );
    f.render_widget(Paragraph::new(lines), list);
}

/// an audio spectrum mirrored around a center line — each bar grows up and down
/// symmetrically, seamless with its neighbors (no gap between columns). Colored
/// by frequency (bass → mid → treble) rather than by how loud each bar is.
struct Spectrum<'a> {
    bars: &'a [f32],
    peaks: &'a [f32],
}

impl Widget for Spectrum<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.height == 0 || self.bars.is_empty() {
            return;
        }
        let n = self.bars.len() as u16;
        let col_w = (area.width / n).max(1);
        let x0 = area.x + (area.width.saturating_sub(col_w * n)) / 2;
        let half_height = f32::from(area.height) / 2.0;
        let last = (self.bars.len() - 1).max(1) as f32;

        // the row(s) closest to the mirror's center, so near-silent bars still
        // show a faint baseline instead of leaving the strip looking empty
        let center_dist = (0..area.height)
            .map(|row| (f32::from(row) - half_height + 0.5).abs())
            .fold(f32::INFINITY, f32::min);

        for (i, (&level, &peak)) in self.bars.iter().zip(self.peaks).enumerate() {
            let x = x0 + i as u16 * col_w;
            if x + col_w > area.x + area.width {
                break;
            }
            let level = level.clamp(0.0, 1.0);
            let color = frequency_color(i as f32 / last, level);
            let half_extent = level * half_height;
            let peak_extent = peak.clamp(0.0, 1.0) * half_height;

            for row in 0..area.height {
                let dist = (f32::from(row) - half_height + 0.5).abs();
                let (ch, fg) = if dist <= half_extent {
                    ('█', color)
                } else if peak_extent > half_extent + 0.5 && (dist - peak_extent).abs() < 0.5 {
                    ('━', THEME.fg)
                } else if half_extent < 0.5 && dist <= center_dist {
                    ('─', THEME.border)
                } else {
                    continue;
                };
                for dx in 0..col_w {
                    if let Some(cell) = buf.cell_mut((x + dx, area.y + row)) {
                        cell.set_char(ch).set_fg(fg);
                    }
                }
            }
        }
    }
}

/// title, artist and album, progress and status, shared by both player views
fn info_lines(s: &AppState, width: usize) -> Vec<Line<'static>> {
    let now = &s.playback.now;
    let Some(track) = &now.track else {
        return vec![Line::styled("■ not playing", THEME.fg_dim)];
    };

    let artist_album: Vec<&str> = [&track.grandparent_title, &track.parent_title]
        .into_iter()
        .map(String::as_str)
        .filter(|p| !p.is_empty())
        .collect();

    vec![
        Line::styled(
            fit(
                &track.title,
                if now.buffering { "buffering…" } else { "" },
                width,
            ),
            Modifier::BOLD,
        ),
        Line::raw(truncate(&artist_album.join(" — "), width)),
        progress_line(now, track, width, s.accent),
        status_line(s),
    ]
}

fn section_title(s: &str) -> Line<'_> {
    Line::styled(s, Style::new().fg(THEME.fg_dim).bold())
}

fn lyrics<'a>(s: &'a AppState, line_count: usize) -> Vec<Line<'a>> {
    let lyrics = match &s.playback.lyrics.lyrics {
        LoadState::Idle => vec![Line::styled("No lyrics found", THEME.fg_dim)],
        LoadState::Loading => vec![Line::styled("Loading lyrics…", THEME.fg_dim)],
        LoadState::Failed => vec![Line::styled("Couldn't load lyrics", THEME.error)],
        LoadState::Loaded(lyrics) => match lyrics.timed {
            true => timed_lyrics(s, lyrics, line_count),
            false => lyrics
                .lines
                .iter()
                .skip(s.playback.lyrics_offset)
                .take(line_count)
                .map(|l| Line::styled(l.text.as_str(), THEME.fg))
                .collect(),
        },
    };

    let mut lyrics_lines = vec![section_title("lyrics")];
    lyrics_lines.extend(lyrics);

    lyrics_lines
}

fn timed_lyrics<'a>(s: &AppState, lyrics: &'a TrackLyrics, line_count: usize) -> Vec<Line<'a>> {
    let pos = s.playback.now.position_ms;
    let active = lyrics
        .lines
        .iter()
        .rposition(|l| l.start_ms <= pos as usize);
    let top = active.unwrap_or(0).saturating_sub(LYRICS_OFFSET);
    lyrics
        .lines
        .iter()
        .enumerate()
        .skip(top)
        .take(line_count)
        .map(|(i, l)| match Some(i) == active {
            true => Line::styled(l.text.as_str(), Style::new().fg(s.accent).bold()),
            false => Line::styled(l.text.as_str(), THEME.fg_dim),
        })
        .collect()
}

fn progress_line(now: &NowPlaying, track: &Track, width: usize, accent: Color) -> Line<'static> {
    let icon = if now.paused { "‖" } else { "▶" };
    let left = format!("{icon} {} ", fmt_ms(now.position_ms));
    let right = track
        .duration_ms
        .map_or(String::new(), |d| format!(" {}", fmt_ms(d)));
    let bar_width = width.saturating_sub(left.width() + right.width());
    let filled = match track.duration_ms {
        Some(d) if d > 0 => {
            ((now.position_ms.min(d) as f64 / d as f64) * bar_width as f64) as usize
        }
        _ => 0,
    };
    Line::from(vec![
        Span::styled(left, accent),
        Span::styled("━".repeat(filled), accent),
        Span::styled("─".repeat(bar_width - filled), THEME.fg_dim),
        Span::styled(right, THEME.fg_dim),
    ])
}

fn status_line(s: &AppState) -> Line<'static> {
    let queue = &s.playback.queue;
    let style = |active: bool| match active {
        true => Style::new().fg(s.accent).bold(),
        false => Style::new().fg(THEME.fg_dim),
    };
    let repeat = match queue.repeat {
        Repeat::Off => "repeat off",
        Repeat::All => "repeat all",
        Repeat::One => "repeat one",
    };
    let mut spans = vec![
        Span::styled("shuffle", style(queue.shuffle)),
        Span::raw(" · "),
        Span::styled(repeat, style(queue.repeat != Repeat::Off)),
    ];
    let now = &s.playback.now;
    let vol = match (now.casting, now.device_volume) {
        (false, _) => format!(" · vol {:.0}%", now.volume * 100.0),
        (true, None) => " · device vol –".into(),
        (true, Some(d)) if d.muted => " · device muted".into(),
        (true, Some(d)) => format!(" · device vol {:.0}%", d.level * 100.0),
    };
    spans.push(Span::raw(vol));
    Line::from(spans)
}
