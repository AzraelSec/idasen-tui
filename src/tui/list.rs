use ratatui::{
    layout::{Alignment, Rect},
    style::{Modifier, Style, Stylize},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

pub trait ListableItem {
    fn render_row(&self, width: usize) -> String;
}

#[derive(Debug, Clone)]
pub struct StatefulList<T: ListableItem> {
    items: Vec<T>,
    state: ListState,
}

impl<T: ListableItem> StatefulList<T> {
    pub fn with_items(items: Vec<T>) -> Self {
        let state = if items.is_empty() {
            ListState::default()
        } else {
            ListState::default().with_selected(Some(0))
        };

        Self { items, state }
    }

    pub fn new() -> Self {
        Self::with_items(Vec::new())
    }

    pub fn select_prev(&mut self) {
        if let Some(last) = self.items.len().checked_sub(1) {
            let previous = self
                .state
                .selected()
                .and_then(|i| i.checked_sub(1))
                .unwrap_or(last);
            self.state.select(Some(previous));
        }
    }

    pub fn select_next(&mut self) {
        if !self.items.is_empty() {
            let next = self
                .state
                .selected()
                .map_or(0, |i| (i + 1) % self.items.len());
            self.state.select(Some(next));
        }
    }

    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.state.selected()
    }
    pub fn select(&mut self, index: usize) {
        self.state
            .select(self.items.len().checked_sub(1).map(|last| last.min(index)));
    }

    pub fn get_selected(&self) -> Option<&T> {
        self.items.get(self.state.selected()?)
    }

    pub fn set(&mut self, items: Vec<T>) {
        *self = Self::with_items(items);
    }

    pub fn draw(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        empty: &str,
        label: impl Fn(&T) -> (bool, bool, &'static str),
    ) {
        if self.items.is_empty() {
            frame.render_widget(Paragraph::new(empty).alignment(Alignment::Center), area)
        } else {
            let item_style = Style::default();
            let highlight_style = item_style.bold().green();

            let items: Vec<ListItem> = self
                .items
                .iter()
                .map(|i| {
                    let (active, target, suffix) = label(i);
                    let row_str = format!(
                        "{} {}{}",
                        if target {
                            "◇"
                        } else if active {
                            "●"
                        } else {
                            " "
                        },
                        i.render_row(area.width.saturating_sub(4) as usize),
                        suffix
                    );
                    ListItem::new(row_str).style(if target {
                        item_style.bold().yellow()
                    } else if active {
                        highlight_style
                    } else {
                        item_style
                    })
                })
                .collect();
            let list = List::new(items)
                .highlight_style(item_style.add_modifier(Modifier::BOLD | Modifier::REVERSED))
                .highlight_symbol("▸ ");

            frame.render_stateful_widget(list, area, &mut self.state)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    impl ListableItem for u8 {
        fn render_row(&self, _width: usize) -> String {
            self.to_string()
        }
    }

    #[test]
    fn wraps_selection_and_resets_after_refresh() {
        let mut list = StatefulList::with_items(vec![1u8, 2, 3]);
        list.select_prev();
        assert_eq!(list.get_selected(), Some(&3));
        list.select_next();
        assert_eq!(list.get_selected(), Some(&1));
        list.set(vec![]);
        list.select_prev();
        list.select_next();
        assert_eq!(list.get_selected(), None);
        list.set(vec![4]);
        assert_eq!(list.get_selected(), Some(&4));
    }
}
