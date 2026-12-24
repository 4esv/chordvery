use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::KeyCode;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

use crate::midi::MidiInput;
use crate::theory::{substitutions_for, Chord, Note, ProgressionTree, Quality};
use crate::ui::components::{ChordHistory, ChordTree, Piano};
use crate::ui::theme::Theme;

/// How long the held notes must stay put before they are named, so the fingers of
/// one chord landing a few milliseconds apart do not name a chord each.
const SETTLE: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Discovery,
    Jam,
}

impl Mode {
    pub fn name(&self) -> &'static str {
        match self {
            Mode::Discovery => "Discovery",
            Mode::Jam => "Jam",
        }
    }
}

/// The major key the suggestions count from: a minor chord's relative major, so a
/// song that opens on A minor is offered the chords of C, not of A major. A
/// diminished chord leads up to its key, as B diminished does to C.
fn major_key_of(chord: &Chord) -> Note {
    let above_root = match chord.quality {
        Quality::Diminished | Quality::Diminished7 | Quality::HalfDim7 => 1,
        q if q.is_minor() => 3,
        _ => 0,
    };
    Note::new((chord.root.pitch_class() + above_root) % 12 + 60)
}

pub struct App {
    pub mode: Mode,
    pub midi: Option<MidiInput>,
    pub current_chord: Option<Chord>,
    pub history: ChordHistory,
    pub tree: ProgressionTree,
    pub should_quit: bool,
    pub extended_chords: bool,
    pub show_substitutions: bool,
    pub show_help: bool,
    key: Option<Note>,
    last_notes: HashSet<u8>,
    /// When the held notes last changed, while a newly struck key waits to be named.
    unnamed_since: Option<Instant>,
    /// The keys down when the last one was struck, less any left over from the
    /// chord before.
    struck: HashSet<u8>,
    /// The keys of the last named chord that have been down ever since.
    held_over: HashSet<u8>,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        Self {
            mode: Mode::Discovery,
            midi: None,
            current_chord: None,
            history: ChordHistory::new(16),
            tree: ProgressionTree::new(),
            should_quit: false,
            extended_chords: false,
            show_substitutions: true, // On by default for learning
            show_help: false,
            key: None,
            last_notes: HashSet::new(),
            unnamed_since: None,
            struck: HashSet::new(),
            held_over: HashSet::new(),
        }
    }

    pub fn connect_midi(&mut self) -> Result<()> {
        self.midi = Some(MidiInput::connect_first()?);
        Ok(())
    }

    pub fn connect_midi_port(&mut self, port: usize) -> Result<()> {
        self.midi = Some(MidiInput::connect(port)?);
        Ok(())
    }

    pub fn toggle_mode(&mut self) {
        self.mode = match self.mode {
            Mode::Discovery => Mode::Jam,
            Mode::Jam => Mode::Discovery,
        };
        self.history.set_fade(self.mode == Mode::Jam);
    }

    pub fn toggle_extended(&mut self) {
        self.extended_chords = !self.extended_chords;
        self.tree.set_extended(self.extended_chords);
    }

    pub fn toggle_substitutions(&mut self) {
        self.show_substitutions = !self.show_substitutions;
    }

    pub fn toggle_help(&mut self) {
        self.show_help = !self.show_help;
    }

    pub fn tick(&mut self) {
        let changes = self
            .midi
            .as_ref()
            .map(|m| m.take_changes())
            .unwrap_or_default();

        for (at, notes) in changes {
            self.play(notes, at);
        }
        self.play(self.last_notes.clone(), Instant::now());
        self.history.tick();
    }

    /// Takes the keys held at `now`. A chord is named once the hand holds still.
    /// Lifting keys names nothing: a hand that comes off a chord one finger at a
    /// time has not played the chords left on the way.
    fn play(&mut self, notes: HashSet<u8>, now: Instant) {
        if self
            .unnamed_since
            .is_some_and(|since| now.saturating_duration_since(since) >= SETTLE)
        {
            self.name_chord(&self.last_notes.clone());
        }

        if notes == self.last_notes {
            return;
        }
        if !notes.is_subset(&self.last_notes) {
            self.unnamed_since = Some(now);
            self.struck = notes.clone();
        } else if self.unnamed_since.is_some() {
            if notes.is_empty() {
                // A chord tapped faster than it settles still counts.
                self.name_chord(&self.struck.clone());
            } else {
                self.unnamed_since = Some(now);
                let held_over = &self.held_over;
                self.struck
                    .retain(|n| notes.contains(n) || !held_over.contains(n));
            }
        }
        self.held_over.retain(|n| notes.contains(n));
        self.last_notes = notes;
    }

    fn name_chord(&mut self, notes: &HashSet<u8>) {
        self.unnamed_since = None;
        self.held_over = notes.clone();
        if let Some(chord) = Chord::detect(notes) {
            // The history leaves out a repeat of its newest chord.
            self.history.push(chord.clone());
            self.key.get_or_insert(major_key_of(&chord));
            self.current_chord = Some(chord);
        }
    }

    pub fn handle_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Tab => self.toggle_mode(),
            KeyCode::Char('e') => self.toggle_extended(),
            KeyCode::Char('s') => self.toggle_substitutions(),
            KeyCode::Char('?') => self.toggle_help(),
            KeyCode::Char('c') => {
                self.history.clear();
                self.key = None;
            }
            _ => {}
        }
    }

    pub fn render(&self, frame: &mut Frame) {
        let area = frame.area();

        let main_layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(10),
                Constraint::Length(8),
                Constraint::Length(1),
            ])
            .split(area);

        self.render_title(frame, main_layout[0]);

        let content_layout = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(main_layout[1]);

        self.render_tree(frame, content_layout[0]);
        self.render_history(frame, content_layout[1]);

        self.render_piano(frame, main_layout[2]);
        self.render_status(frame, main_layout[3]);

        if self.show_help {
            self.render_help_overlay(frame, area);
        }
    }

    fn render_title(&self, frame: &mut Frame, area: Rect) {
        let input = match &self.midi {
            Some(midi) => midi.port_name(),
            None => "no MIDI input (see chordvery --list)",
        };
        let title = Paragraph::new(Line::from(vec![
            Span::styled(" Chordvery ", Theme::title()),
            Span::styled("─ Chord Discovery Tool ─ ", Theme::text_dim()),
            Span::styled(input, Theme::text_dim()),
        ]));
        frame.render_widget(title, area);
    }

    fn render_tree(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title(" Suggestions ")
            .borders(Borders::ALL)
            .border_style(Theme::border());

        let inner = block.inner(area);
        frame.render_widget(block, area);

        if let Some(chord) = &self.current_chord {
            let node = self.tree.suggest(chord, self.key);
            let subs = if self.show_substitutions {
                substitutions_for(chord, self.key.unwrap_or(chord.root))
            } else {
                Vec::new()
            };
            let tree_widget = ChordTree::new()
                .root(node)
                .substitutions(subs)
                .show_substitutions(self.show_substitutions);
            frame.render_widget(tree_widget, inner);
        } else {
            let tree_widget = ChordTree::new();
            frame.render_widget(tree_widget, inner);
        }
    }

    fn render_history(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title(" History ")
            .borders(Borders::ALL)
            .border_style(Theme::border());

        let inner = block.inner(area);
        frame.render_widget(block, area);
        frame.render_widget(&self.history, inner);
    }

    fn render_piano(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title(" Piano ")
            .borders(Borders::ALL)
            .border_style(Theme::border());

        let inner = block.inner(area);
        frame.render_widget(block, area);

        let notes = self.last_notes.clone();
        // Chords carry their root in a fixed octave, so light the held key with that
        // pitch, and none when it is not held.
        let root = self.current_chord.as_ref().and_then(|c| {
            notes
                .iter()
                .copied()
                .filter(|&n| n % 12 == c.root.pitch_class())
                .min()
        });

        let piano = Piano::dynamic(&notes).pressed(notes).root(root);
        frame.render_widget(piano, inner);
    }

    fn render_status(&self, frame: &mut Frame, area: Rect) {
        let mode_style = match self.mode {
            Mode::Discovery => Theme::mode_discovery(),
            Mode::Jam => Theme::mode_jam(),
        };

        let chord_text = self
            .current_chord
            .as_ref()
            .map(|c| c.name())
            .unwrap_or_else(|| "—".to_string());

        let extended_text = if self.extended_chords { "ON" } else { "OFF" };
        let subs_text = if self.show_substitutions { "ON" } else { "OFF" };

        let status = Line::from(vec![
            Span::styled(" [Tab] ", Theme::help_key()),
            Span::styled("Mode: ", Theme::status_bar()),
            Span::styled(self.mode.name(), mode_style),
            Span::styled(" │ ", Theme::status_bar()),
            Span::styled("Playing: ", Theme::status_bar()),
            Span::styled(&chord_text, Theme::chord_name()),
            Span::styled(" │ ", Theme::status_bar()),
            Span::styled("[e] ", Theme::help_key()),
            Span::styled("Ext: ", Theme::status_bar()),
            Span::styled(extended_text, Theme::text()),
            Span::styled(" │ ", Theme::status_bar()),
            Span::styled("[s] ", Theme::help_key()),
            Span::styled("Subs: ", Theme::status_bar()),
            Span::styled(subs_text, Theme::text()),
            Span::styled(" │ ", Theme::status_bar()),
            Span::styled("[?] ", Theme::help_key()),
            Span::styled("Help", Theme::status_bar()),
        ]);

        let paragraph = Paragraph::new(status);
        frame.render_widget(paragraph, area);
    }

    fn render_help_overlay(&self, frame: &mut Frame, area: Rect) {
        let help_width = 44;
        let help_height = 14;
        let x = (area.width.saturating_sub(help_width)) / 2;
        let y = (area.height.saturating_sub(help_height)) / 2;

        let help_area = Rect::new(x, y, help_width, help_height).intersection(area);

        let help_text = vec![
            Line::from(""),
            Line::from(vec![
                Span::styled("  Tab    ", Theme::help_key()),
                Span::styled("Toggle Discovery/Jam mode", Theme::help_text()),
            ]),
            Line::from(vec![
                Span::styled("  e      ", Theme::help_key()),
                Span::styled("Toggle extended chords", Theme::help_text()),
            ]),
            Line::from(vec![
                Span::styled("  s      ", Theme::help_key()),
                Span::styled("Toggle substitutions", Theme::help_text()),
            ]),
            Line::from(vec![
                Span::styled("  c      ", Theme::help_key()),
                Span::styled("Clear history", Theme::help_text()),
            ]),
            Line::from(vec![
                Span::styled("  ?      ", Theme::help_key()),
                Span::styled("Toggle this help", Theme::help_text()),
            ]),
            Line::from(vec![
                Span::styled("  q/Esc  ", Theme::help_key()),
                Span::styled("Quit", Theme::help_text()),
            ]),
            Line::from(""),
            Line::from(vec![Span::styled(
                "  Press any key to close",
                Theme::text_dim(),
            )]),
        ];

        let block = Block::default()
            .title(" Help ")
            .borders(Borders::ALL)
            .border_style(Theme::border_focused());

        let help = Paragraph::new(help_text).block(block);
        frame.render_widget(Clear, help_area);
        frame.render_widget(help, help_area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mode_toggle() {
        let mut app = App::new();
        assert_eq!(app.mode, Mode::Discovery);

        app.toggle_mode();
        assert_eq!(app.mode, Mode::Jam);

        app.toggle_mode();
        assert_eq!(app.mode, Mode::Discovery);
    }

    #[test]
    fn test_extended_toggle() {
        let mut app = App::new();
        assert!(!app.extended_chords);

        app.toggle_extended();
        assert!(app.extended_chords);

        app.toggle_extended();
        assert!(!app.extended_chords);
    }

    #[test]
    fn test_handle_key_quit() {
        let mut app = App::new();
        assert!(!app.should_quit);

        app.handle_key(KeyCode::Char('q'));
        assert!(app.should_quit);
    }

    #[test]
    fn test_handle_key_tab() {
        let mut app = App::new();
        assert_eq!(app.mode, Mode::Discovery);

        app.handle_key(KeyCode::Tab);
        assert_eq!(app.mode, Mode::Jam);
    }

    #[test]
    fn test_substitutions_toggle() {
        let mut app = App::new();
        assert!(app.show_substitutions); // On by default

        app.toggle_substitutions();
        assert!(!app.show_substitutions);

        app.toggle_substitutions();
        assert!(app.show_substitutions);
    }

    #[test]
    fn test_handle_key_subs() {
        let mut app = App::new();
        assert!(app.show_substitutions);

        app.handle_key(KeyCode::Char('s'));
        assert!(!app.show_substitutions);
    }

    fn lit_root_keys(held: &[u8]) -> usize {
        let mut app = App::new();
        app.current_chord = Some(Chord::new(Note::new(60), crate::theory::Quality::Major));
        app.last_notes = held.iter().copied().collect();
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| app.render(f)).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .filter(|c| {
                c.bg == Theme::white_key_root().bg.unwrap()
                    && c.fg == Theme::white_key_root().fg.unwrap()
            })
            .count()
    }

    #[test]
    fn test_root_highlight_follows_the_held_key() {
        assert!(lit_root_keys(&[48, 52, 55]) > 0);
        assert_eq!(lit_root_keys(&[]), 0);
        assert_eq!(lit_root_keys(&[52, 55, 59]), 0);
    }

    #[test]
    fn test_title_says_when_there_is_no_midi_input() {
        let app = App::new();
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| app.render(f)).unwrap();
        let content = &terminal.backend().buffer().content;
        let top: String = content.iter().take(80).map(|c| c.symbol()).collect();
        assert!(top.contains("no MIDI input"));
    }

    fn play_all(app: &mut App, steps: &[(u64, &[u8])]) {
        let start = Instant::now();
        for &(ms, held) in steps {
            let notes = held.iter().copied().collect();
            app.play(notes, start + Duration::from_millis(ms));
        }
    }

    fn played(app: &App) -> Vec<String> {
        app.history
            .entries()
            .iter()
            .map(|e| e.chord.name())
            .collect()
    }

    #[test]
    fn test_rolled_and_released_chord_is_named_once() {
        let mut app = App::new();
        play_all(
            &mut app,
            &[
                (0, &[60, 64, 67]),
                (10, &[60, 64, 67, 71]),
                (80, &[60, 64, 67, 71]),
                (500, &[64, 67, 71]),
                (700, &[]),
            ],
        );
        assert_eq!(played(&app), ["Cmaj7"]);
    }

    #[test]
    fn test_a_tapped_chord_still_counts() {
        let mut app = App::new();
        play_all(&mut app, &[(0, &[60, 64, 67]), (30, &[])]);
        assert_eq!(played(&app), ["C"]);
    }

    #[test]
    fn test_a_minor_opening_counts_from_the_relative_major() {
        let mut app = App::new();
        play_all(&mut app, &[(0, &[57, 60, 64]), (100, &[57, 60, 64])]);
        assert_eq!(app.key.map(|k| k.name()), Some("C"));
    }
    #[test]
    fn test_a_tapped_chord_released_unevenly_is_named_whole() {
        let mut app = App::new();
        play_all(
            &mut app,
            &[
                (0, &[60, 64, 67, 71]),
                (30, &[64, 67, 71]),
                (55, &[67]),
                (70, &[]),
            ],
        );
        assert_eq!(played(&app), ["Cmaj7"]);
    }

    #[test]
    fn test_keys_left_over_from_the_last_chord_are_not_in_the_next() {
        let mut app = App::new();
        play_all(
            &mut app,
            &[
                (0, &[60, 64, 67]),
                (100, &[60, 64, 67, 65, 69]),
                (120, &[60, 65, 69]),
                (140, &[]),
            ],
        );
        assert_eq!(played(&app), ["C", "F/C"]);
    }

    #[test]
    fn test_the_same_chord_counts_again_after_a_clear() {
        let mut app = App::new();
        play_all(&mut app, &[(0, &[60, 64, 67]), (30, &[])]);
        app.handle_key(KeyCode::Char('c'));
        play_all(&mut app, &[(0, &[60, 64, 67]), (30, &[])]);
        assert_eq!(played(&app), ["C"]);
        assert_eq!(app.key.map(|k| k.name()), Some("C"));
    }

    #[test]
    fn test_a_diminished_opening_leads_up_to_its_key() {
        let mut app = App::new();
        play_all(&mut app, &[(0, &[59, 62, 65]), (100, &[59, 62, 65])]);
        assert_eq!(app.key.map(|k| k.name()), Some("C"));
    }
}
