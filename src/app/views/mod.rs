mod theme;
pub(super) use super::config::Theme;
pub mod devices;
pub mod movement;
pub mod positions;

use super::{App, Views};
use ratatui::{
    layout::{Constraint::*, Layout, Rect},
    style::{Color, Stylize},
    widgets::{Block, BorderType, Clear, Paragraph},
    Frame,
};
use std::time::Duration;

const ACCENT: Color = Color::Rgb(103, 212, 232);
const MUTED: Color = Color::Rgb(155, 170, 187);
const MINT: Color = Color::Rgb(131, 214, 163);

fn panel(frame: &mut Frame, area: Rect, title: &str, focused: bool) -> Rect {
    let block = Block::bordered().border_type(BorderType::Rounded);
    let block = if focused {
        block.title(format!(" ▸ {title} ")).fg(ACCENT).bold()
    } else {
        block.title(format!(" {title} ")).fg(MUTED)
    };
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

fn is_compact(size: Rect) -> bool {
    size.width < 70 || size.height < 18
}

fn divider(frame: &mut Frame, area: Rect) {
    frame.render_widget(
        Paragraph::new("─".repeat(area.width.into())).fg(MUTED),
        area,
    );
}

fn section(theme: Theme, frame: &mut Frame, area: Rect, title: &str, focused: bool) -> Rect {
    let compact = is_compact(frame.size());
    let mut inner = area;
    if !compact {
        frame.render_widget(Block::default().bg(theme.surface(focused)), area);
        if focused && theme != Theme::Terminal {
            frame.render_widget(
                Block::default().bg(ACCENT),
                Rect::new(area.x, area.y, 1, area.height),
            );
        }
        let inset = u16::from(area.height >= 12);
        inner = Rect::new(
            area.x + 1,
            area.y + inset,
            area.width - 2,
            area.height - inset,
        );
    }
    let [heading, content] = Layout::vertical([Length(1), Min(0)]).areas(inner);
    let text = if focused {
        format!(" ▸ {title} ")
    } else {
        format!("   {title} ")
    };
    let text = if compact || theme == Theme::Terminal {
        let count = usize::from(heading.width).saturating_sub(text.chars().count());
        text + &"─".repeat(count)
    } else {
        text
    };
    frame.render_widget(
        Paragraph::new(text)
            .fg(if focused { ACCENT } else { MUTED })
            .bold(),
        heading,
    );
    content
}

impl App {
    pub(super) fn draw(&mut self, frame: &mut Frame) {
        let size = frame.size();
        self.notifications
            .retain(|n| n.created.elapsed() < Duration::from_secs(5));
        let status_rows = if self.state.status.is_none()
            && size.height >= 9
            && self
                .notifications
                .last()
                .is_some_and(|n| n.message.contains('\n'))
        {
            2
        } else {
            1
        };
        let [header, body, status, keys, actions] =
            Layout::vertical([Length(1), Min(1), Length(status_rows), Length(1), Length(1)])
                .areas(size);
        let connected = self.state.connected_device.is_some();
        let name = if self.demo {
            " IDÅSEN  /  DEMO"
        } else {
            " IDÅSEN"
        };
        frame.render_widget(Paragraph::new(name).bold().fg(ACCENT), header);
        let label = if connected {
            "● Connected "
        } else {
            "○ Disconnected "
        };
        if header.width >= 32 {
            frame.render_widget(
                Paragraph::new(label).right_aligned().fg(if connected {
                    MINT
                } else {
                    Color::Yellow
                }),
                header,
            );
        }
        let focus = self.state.current_view;
        let compact = is_compact(size);
        if !connected && focus == Views::DeviceList && !compact {
            let [intro, list] = Layout::vertical([Length(5), Min(3)]).areas(body);
            frame.render_widget(Paragraph::new("\n   Connect your desk\n\n   Select with ↑/↓ or j/k, then press Enter. Press r to scan again.").fg(ACCENT),intro);
            self.draw_device_list(frame, list);
        } else if compact {
            let content = if connected && focus != Views::Movement && body.height >= 5 {
                let [summary, content] = Layout::vertical([Length(3), Min(2)]).areas(body);
                self.draw_reading(frame, summary);
                content
            } else {
                body
            };
            match focus {
                Views::Movement => self.draw_movement(frame, content),
                Views::SavedPositions => self.draw_positions(frame, content),
                Views::DeviceList => self.draw_device_list(frame, content),
            }
        } else {
            let expanded = !connected || focus == Views::DeviceList;
            let pad = u16::from(body.height >= 18);
            let device_rows = if expanded { 5 } else { 1 + 2 * pad };
            let [_, top, rule, devices] =
                Layout::vertical([Length(pad), Min(8), Length(1), Length(device_rows)]).areas(body);
            let [left, seam, right] =
                Layout::horizontal([Percentage(55), Length(1), Min(1)]).areas(top);
            self.draw_movement(frame, left);
            self.draw_positions(frame, right);
            if self.theme == Theme::Terminal {
                frame.render_widget(
                    Paragraph::new("│\n".repeat(seam.height.into())).fg(MUTED),
                    seam,
                );
            }
            divider(frame, rule);
            if expanded {
                self.draw_device_list(frame, devices);
            } else {
                frame.render_widget(Block::default().bg(self.theme.surface(false)), devices);
                self.device_summary(
                    frame,
                    Rect::new(devices.x, devices.y + pad, devices.width, 1),
                );
            }
        }
        if let Some(s) = self.state.status {
            use super::state::Status;
            let phase = (self.started.elapsed().as_millis() / 200 % 4) as usize;
            let icon = match s {
                Status::Scanning | Status::Connecting => ["◐", "◓", "◑", "◒"][phase],
                Status::Moving => ["·  ", "·· ", "···", " ··"][phase],
                _ => " ",
            };
            frame.render_widget(
                Paragraph::new(format!(" {icon} {}", s.message())).yellow(),
                status,
            );
        } else if let Some(n) = self.notifications.last() {
            frame.render_widget(
                Paragraph::new(n.message.as_str()).fg(if n.error { Color::LightRed } else { MINT }),
                status,
            );
        }
        if !compact {
            frame.render_widget(
                Block::default().bg(self.theme.surface(false)),
                keys.union(actions),
            );
        }
        if self.state.status.is_none() && self.notifications.is_empty() {
            divider(frame, status);
        }
        let global = if compact {
            "Space Stop  Tab  ? Help  q Quit"
        } else if !connected {
            " [Tab] Focus  [1–3] Jump  [?] Help  [q] Quit"
        } else {
            " [Space] Stop  [Tab] Focus  [1–3] Jump  [?] Help  [q] Quit"
        };
        frame.render_widget(Paragraph::new(global).fg(ACCENT).bold(), keys);
        let hints = match focus {
            _ if self.state.status.is_some() => "",
            Views::Movement if connected => " [u] Up    [d] Down",
            Views::Movement => " [3] Choose a desk",
            Views::SavedPositions if compact && connected => {
                " [Enter] Move  [a] Add  [e] Edit  [Del] Del"
            }
            Views::DeviceList if compact && !self.demo => " [Enter] Connect  [r] Scan  [f] Default",
            Views::SavedPositions if connected => {
                " [a] Add  [e] Edit  [Del] Delete  [↑↓/jk] Select  [Enter] Move"
            }
            Views::SavedPositions => " [e] Edit  [Del] Delete  [↑↓/jk] Select",
            Views::DeviceList if self.demo => " Simulated desk • Bluetooth disabled",
            Views::DeviceList => " [Enter] Connect  [r] Scan  [c] Retry  [f] Default  [i] Address",
        };
        if let Some(n) = self
            .notifications
            .last()
            .filter(|n| n.error && self.state.status.is_some())
        {
            frame.render_widget(
                Paragraph::new(n.message.as_str()).fg(Color::LightRed),
                actions,
            );
        } else {
            frame.render_widget(Paragraph::new(hints).fg(MUTED), actions);
        }
        if let Some(editor) = &self.editor {
            let area = popup(body, 50, 7);
            frame.render_widget(Clear, area);
            let title = if editor.delete {
                "Delete preset?"
            } else if editor.index.is_some() {
                "Edit preset"
            } else {
                "New preset"
            };
            let inner = panel(frame, area, title, true);
            let message = if editor.delete {
                format!(
                    " {} · {} cm\n\n Enter Delete   Esc Cancel",
                    editor.name, editor.height
                )
            } else {
                let (name, height) = if editor.editing_height {
                    (" ", "▸")
                } else {
                    ("▸", " ")
                };
                format!("{name} Name       {}\n{height} Height cm  {}\n\n Tab Field   Enter Save   Esc Cancel",editor.name,editor.height)
            };
            frame.render_widget(Paragraph::new(message), inner);
            frame.render_widget(Clear, keys);
            frame.render_widget(Clear, actions);
            frame.render_widget(
                Paragraph::new(" [Esc] Cancel   [Enter] Confirm").fg(ACCENT),
                keys,
            );
        } else if self.help {
            let area = popup(size, 52, 11);
            frame.render_widget(Clear, area);
            let inner = panel(frame, area, "Keyboard  /  Esc to close", true);
            frame.render_widget(Paragraph::new(" Space          Stop from any panel\n Tab/Shift+Tab  Next/previous panel\n 1  Desk        u up • d down\n 2  Presets     Enter to move\n                a add • e edit • Del delete\n 3  Devices     r scan • Enter connect\n                f default • i address • c retry\n ↑↓ or j/k      Select a row\n q              Quit"),inner);
        }
        self.theme.apply(frame.buffer_mut());
    }
}

fn popup(size: Rect, w: u16, h: u16) -> Rect {
    let [_, row, _] = Layout::vertical([Fill(1), Length(h), Fill(1)]).areas(size);
    Layout::horizontal([Fill(1), Length(w), Fill(1)]).areas::<3>(row)[1]
}
