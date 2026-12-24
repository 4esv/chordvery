use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Widget,
};

use crate::theory::{ProgressionNode, Substitution};
use crate::ui::theme::Theme;

pub struct ChordTree {
    root: Option<ProgressionNode>,
    substitutions: Vec<Substitution>,
    show_substitutions: bool,
    depth: usize,
}

impl Default for ChordTree {
    fn default() -> Self {
        Self::new()
    }
}

impl ChordTree {
    pub fn new() -> Self {
        Self {
            root: None,
            substitutions: Vec::new(),
            show_substitutions: false,
            depth: 2,
        }
    }

    pub fn root(mut self, node: ProgressionNode) -> Self {
        self.root = Some(node);
        self
    }

    pub fn substitutions(mut self, subs: Vec<Substitution>) -> Self {
        self.substitutions = subs;
        self
    }

    pub fn show_substitutions(mut self, show: bool) -> Self {
        self.show_substitutions = show;
        self
    }

    pub fn depth(mut self, d: usize) -> Self {
        self.depth = d;
        self
    }

    fn render_tree(&self, area: Rect, buf: &mut Buffer) {
        let Some(node) = &self.root else {
            let line = Line::from(vec![Span::styled("Play a chord...", Theme::text_dim())]);
            buf.set_line(area.x + 1, area.y + area.height / 2, &line, area.width);
            return;
        };

        // Two levels need a row for each of the four leaves; a short area gets one level.
        let tree_rows: u16 = if area.height >= 7 { 7 } else { 3 };
        let sub_lines = if self.show_substitutions {
            self.substitutions.len().min(4) // Show max 4 substitutions
        } else {
            0
        };

        let total_lines = tree_rows
            + if sub_lines > 0 {
                sub_lines as u16 + 1
            } else {
                0
            };
        let start_y = area.y + area.height.saturating_sub(total_lines) / 2;
        let center_y = start_y + tree_rows / 2;
        // How far the first level sits above and below the current chord.
        let spread = if tree_rows == 7 { 2 } else { 1 };

        let current_x = area.x + 1;
        let current_name = node.chord.name();
        put(
            buf,
            area,
            current_x,
            center_y,
            &current_name,
            Theme::tree_current(),
        );

        let junction_x = current_x + current_name.len() as u16 + 1;
        put(
            buf,
            area,
            junction_x,
            center_y,
            "─┤",
            Theme::tree_connector(),
        );
        let branch_x = junction_x + 1;
        for y in center_y - spread + 1..center_y + spread {
            if y != center_y {
                put(buf, area, branch_x, y, "│", Theme::tree_connector());
            }
        }

        let name_width = [&node.left, &node.right]
            .iter()
            .filter_map(|n| n.as_ref().map(|n| n.chord.name().len() as u16))
            .max()
            .unwrap_or(0);

        let branches = [
            (&node.left, center_y - spread, "┌─", Theme::tree_expected()),
            (&node.right, center_y + spread, "└─", Theme::tree_surprise()),
        ];
        for (child, y, corner, style) in branches {
            let Some(child) = child else { continue };
            let name = child.chord.name();
            let name_x = branch_x + 3;
            put(buf, area, branch_x, y, corner, Theme::tree_connector());
            put(buf, area, name_x, y, &name, style);

            if tree_rows < 7 {
                continue;
            }
            let (Some(first), Some(second)) = (&child.left, &child.right) else {
                continue;
            };
            // Pad short names so both forks line up.
            let fill_x = name_x + name.len() as u16 + 1;
            let fill = "─".repeat((name_width - name.len() as u16 + 1) as usize);
            put(buf, area, fill_x, y, &fill, Theme::tree_connector());
            let fork_x = name_x + name_width + 2;
            put(buf, area, fork_x, y, "┤", Theme::tree_connector());

            put(buf, area, fork_x, y - 1, "┌─", Theme::tree_connector());
            put(
                buf,
                area,
                fork_x + 3,
                y - 1,
                &first.chord.name(),
                Theme::tree_expected(),
            );
            put(buf, area, fork_x, y + 1, "└─", Theme::tree_connector());
            put(
                buf,
                area,
                fork_x + 3,
                y + 1,
                &second.chord.name(),
                Theme::tree_surprise(),
            );
        }

        // Render substitutions below the tree
        if self.show_substitutions && !self.substitutions.is_empty() {
            let sub_start_y = start_y + tree_rows;

            // Separator line
            if sub_start_y < area.y + area.height {
                let sep = "─".repeat((area.width as usize).saturating_sub(2));
                buf.set_string(area.x + 1, sub_start_y, &sep, Theme::text_dim());
            }

            for (i, sub) in self.substitutions.iter().take(4).enumerate() {
                let y = sub_start_y + 1 + i as u16;
                if y >= area.y + area.height {
                    break;
                }

                let label = format!("[{}]", sub.name);
                let chord_name = sub.chord.name();

                buf.set_string(area.x + 2, y, &label, Theme::substitution_label());
                buf.set_string(
                    area.x + 2 + label.len() as u16 + 1,
                    y,
                    &chord_name,
                    Theme::substitution_chord(),
                );
            }
        }
    }
}

/// Writes `text`, cut off at the edge of `area`.
fn put(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) {
    if x < area.right() && y >= area.top() && y < area.bottom() {
        buf.set_stringn(x, y, text, (area.right() - x) as usize, style);
    }
}

impl Widget for ChordTree {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.height < 5 || area.width < 20 {
            return;
        }

        self.render_tree(area, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theory::{Chord, Note, Quality};

    #[test]
    fn test_render_single_node() {
        let chord = Chord::new(Note::new(60), Quality::Major);
        let node = ProgressionNode::new(chord);

        let tree = ChordTree::new().root(node);
        let area = Rect::new(0, 0, 60, 10);
        let mut buf = Buffer::empty(area);

        tree.render(area, &mut buf);

        let content: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(content.contains("C"));
    }

    #[test]
    fn test_render_two_levels() {
        let c_major = Chord::new(Note::new(60), Quality::Major);
        let f_major = Chord::new(Note::new(65), Quality::Major);
        let a_minor = Chord::new(Note::new(69), Quality::Minor);
        let g_major = Chord::new(Note::new(67), Quality::Major);
        let d_minor = Chord::new(Note::new(62), Quality::Minor);

        let left = ProgressionNode::new(f_major).with_children(
            ProgressionNode::new(g_major.clone()),
            ProgressionNode::new(d_minor.clone()),
        );
        let right = ProgressionNode::new(a_minor)
            .with_children(ProgressionNode::new(d_minor), ProgressionNode::new(g_major));
        let root = ProgressionNode::new(c_major).with_children(left, right);

        let tree = ChordTree::new().root(root).depth(2);
        let area = Rect::new(0, 0, 60, 10);
        let mut buf = Buffer::empty(area);

        tree.render(area, &mut buf);

        let content: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(content.contains("C"));
        assert!(content.contains("F"));
        assert!(content.contains("Am"));
    }

    fn rows(height: u16) -> Vec<String> {
        let chord = Chord::new(Note::new(62), Quality::Minor7);
        let node = crate::theory::ProgressionTree::new().suggest(&chord, None);
        let area = Rect::new(0, 0, 40, height);
        let mut buf = Buffer::empty(area);
        ChordTree::new().root(node).render(area, &mut buf);
        (0..height)
            .map(|y| {
                let row: String = (0..40).map(|x| buf[(x, y)].symbol()).collect();
                row.trim_end().to_string()
            })
            .collect()
    }

    #[test]
    fn test_labels_do_not_overwrite_each_other() {
        assert_eq!(
            rows(7),
            [
                "             ┌─ A",
                "      ┌─ G ──┤",
                "      │      └─ D",
                " Dm7 ─┤",
                "      │      ┌─ Em",
                "      └─ Bm ─┤",
                "             └─ G",
            ]
        );
    }

    #[test]
    fn test_short_area_shows_one_level() {
        assert_eq!(rows(5), ["", "      ┌─ G", " Dm7 ─┤", "      └─ Bm", ""]);
    }
}
