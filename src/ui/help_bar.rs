use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::keys::{BINDINGS, key_name};
use crate::app::state::AppState;
use crate::ui::string_formatting::truncate;
use crate::ui::theme::THEME;

fn draw_message(f: &mut Frame, s: &AppState, area: Rect) {
    if let Some(m) = &s.message {
        let text = truncate(&m.text, area.width as usize);
        let style = if m.error {
            Style::new().fg(THEME.error).bold()
        } else {
            Style::new().fg(THEME.info)
        };
        f.render_widget(Paragraph::new(text).style(style), area);
    }
}

pub fn draw_help_bar(f: &mut Frame, s: &AppState, area: Rect) {
    if s.message.is_some() {
        return draw_message(f, s, area);
    }

    let key_style = Style::new().fg(s.accent).add_modifier(Modifier::BOLD);
    let mut spans: Vec<Span> = Vec::new();
    if let Some(n) = s.pending_count {
        // a filled badge rather than plain text, so a count-in-progress is unmistakable
        spans.push(Span::styled(
            format!(" {n} "),
            Style::new().fg(THEME.bg).bg(s.accent).bold(),
        ));
        spans.push(Span::raw(" "));
    }
    spans.extend(
        s.get_supported_actions()
            .iter()
            .filter_map(|&action| {
                BINDINGS
                    .iter()
                    .filter(|b| b.show_in_help_bar)
                    .find(|b| b.action == action)
                    .map(|b| (b, action))
            })
            .flat_map(|(b, action)| {
                [
                    Span::styled(key_name(b), key_style),
                    Span::styled(format!(" {}   ", action.describe_short()), THEME.fg_dim),
                ]
            }),
    );
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}
