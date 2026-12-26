use super::*;
use crate::idasen::{MAX_HEIGHT, MIN_HEIGHT};
use state::SavedPosition;

pub(super) struct Editor {
    pub index: Option<usize>,
    pub delete: bool,
    pub name: String,
    pub height: String,
    pub editing_height: bool,
}

impl Editor {
    fn preset(&self) -> Option<SavedPosition> {
        let name = self.name.trim();
        let height = self.height.parse::<f64>().ok()?;
        if name.is_empty() || !(MIN_HEIGHT as f64..=MAX_HEIGHT as f64).contains(&(height * 100.)) {
            return None;
        }
        Some(SavedPosition {
            name: name.into(),
            height: (height * 100.).round() as u16,
        })
    }
}

impl App {
    pub(super) fn persist(&mut self, config: Config) -> bool {
        if !self.demo {
            if let Err(error) = config.save() {
                self.notify(format!("Save failed: {error}"), true);
                return false;
            }
        }
        self.default_mac = config.predefined_mac;
        self.state.positions_list.set(config.saved_positions);
        self.notify(
            if self.demo {
                "Updated demo • changes are temporary"
            } else {
                "Saved"
            },
            false,
        );
        true
    }

    pub(super) fn open_editor(&mut self, key: KeyCode) {
        let list = &self.state.positions_list;
        let (index, name, height) = if key == KeyCode::Char('a') {
            let Some(p) = self.state.position else {
                self.notify("Connect a desk to capture its height", true);
                return;
            };
            (None, String::new(), p.position)
        } else if let Some(item) = list.get_selected() {
            (list.selected_index(), item.name.clone(), item.height)
        } else {
            return;
        };
        self.editor = Some(Editor {
            index,
            name,
            height: format!("{:.2}", height as f32 / 100.),
            delete: key == KeyCode::Delete,
            editing_height: false,
        });
    }

    pub(super) fn edit_key(&mut self, key: KeyCode) {
        use KeyCode::*;
        let editor = self.editor.as_mut().unwrap();
        match key {
            Esc => self.editor = None,
            Enter => {
                let mut items: Vec<_> = self.state.positions_list.iter().cloned().collect();
                let index = editor.index.unwrap_or(items.len());
                if editor.delete {
                    items.remove(index);
                } else if let Some(item) = editor.preset() {
                    if editor.index.is_some() {
                        items[index] = item;
                    } else {
                        items.push(item);
                    }
                } else {
                    self.notify("Enter a name and a height from 62 to 127 cm", true);
                    return;
                }
                if self.persist(Config {
                    theme: self.theme,
                    predefined_mac: self.default_mac.clone(),
                    saved_positions: items,
                }) {
                    self.state.positions_list.select(index);
                    self.editor = None;
                }
            }
            _ if editor.delete => (),
            Tab | BackTab => editor.editing_height = !editor.editing_height,
            _ => {
                let field = if editor.editing_height {
                    &mut editor.height
                } else {
                    &mut editor.name
                };
                match key {
                    Backspace => {
                        field.pop();
                    }
                    Char(c) if !c.is_control() && field.chars().count() < 32 => field.push(c),
                    _ => (),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_demo_presets_without_writing_config() {
        use KeyCode::*;
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(Config::default(), tx);
        app.demo = true;
        app.state.position = Some(crate::idasen::PositionSpeed {
            position: 7200,
            speed: 0,
        });
        app.open_editor(Char('a'));
        for code in [Char('q'), Tab, Char('9'), Enter] {
            app.edit_key(code);
        }
        assert_eq!(
            app.state.positions_list.get_selected().unwrap().height,
            7201
        );
        app.open_editor(Char('e'));
        app.edit_key(Char('x'));
        app.edit_key(Enter);
        assert_eq!(app.state.positions_list.get_selected().unwrap().name, "qx");
        app.open_editor(Delete);
        app.edit_key(Esc);
        app.open_editor(Delete);
        app.edit_key(Enter);
        assert!(app.state.positions_list.get_selected().is_none());
    }
}
