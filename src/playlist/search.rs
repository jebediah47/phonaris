use super::*;
use gpui::Keystroke;
use unicase::UniCase;

const KEYBOARD: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

#[derive(Clone, Copy)]
pub enum SearchAction {
    Edit,
    Done,
    Clear,
    Delete,
    Append(char),
}

#[derive(Default)]
pub(super) struct Search {
    pub(super) query: String,
    pub(super) editing: bool,
    pub(super) results: Vec<usize>,
    pub(super) list: UniformListScrollHandle,
    editing_offset: Option<Point<Pixels>>,
    unfiltered_offset: Option<Point<Pixels>>,
    unfiltered_list_offset: Option<Point<Pixels>>,
}

impl Search {
    pub(super) fn active(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub(super) fn extend(&mut self, offset: usize, items: &[PlaylistItem]) {
        let query = self.query.trim();
        if query.is_empty() {
            return;
        }
        let query = UniCase::new(query).to_folded_case();
        self.results
            .extend(items.iter().enumerate().filter_map(|(index, item)| {
                [
                    item.title.as_ref().map(|title| title.as_str()),
                    item.artist.as_ref().map(|artist| artist.as_str()),
                    item.album.as_ref().map(|album| album.as_str()),
                ]
                .into_iter()
                .flatten()
                .any(|value| UniCase::new(value).to_folded_case().contains(&query))
                .then_some(offset + index)
            }));
    }

    fn refresh(&mut self, items: &[PlaylistItem]) {
        self.results.clear();
        self.extend(0, items);
        self.list.scroll_to_item_strict(0, ScrollStrategy::Top);
    }
}

fn keyboard_columns(width: f32) -> usize {
    if width < 500. { 6 } else { 9 }
}

impl Player {
    pub fn update_playlist_search(&mut self, action: SearchAction) {
        let Some(view) = &mut self.playlist_view else {
            return;
        };
        let tracks = if view.liked_songs() {
            &self.library.liked_songs
        } else {
            &view.tracks
        };
        let search = &mut view.search;
        view.focused_track = None;
        view.playback_error = None;
        if matches!(
            action,
            SearchAction::Edit | SearchAction::Done | SearchAction::Clear
        ) && let Some(index) = self.choices.borrow().iter().position(|(choice, _)| {
            matches!(
                choice,
                Choice::PlaylistSearch(SearchAction::Edit | SearchAction::Done)
            )
        }) {
            self.cursor = index;
        }
        match action {
            SearchAction::Edit => {
                search.editing_offset = Some(self.scroll.offset());
                if !search.active() {
                    search.unfiltered_offset = search.editing_offset;
                    search.unfiltered_list_offset = Some(view.list.0.borrow().base_handle.offset());
                }
                search.editing = true;
                return;
            }
            SearchAction::Done | SearchAction::Clear => {
                search.editing = false;
                if let Some(offset) = search.editing_offset.take() {
                    self.scroll.set_offset(offset);
                }
                if matches!(action, SearchAction::Clear) {
                    search.query.clear();
                }
                if !search.active() {
                    if let Some(offset) = search.unfiltered_offset.take() {
                        self.scroll.set_offset(offset);
                    }
                    if let Some(offset) = search.unfiltered_list_offset.take() {
                        view.list.0.borrow().base_handle.set_offset(offset);
                    }
                }
                if matches!(action, SearchAction::Done) {
                    return;
                }
            }
            SearchAction::Delete => {
                search.query.pop();
                if !search.active()
                    && let Some(offset) = search.unfiltered_list_offset
                {
                    view.list.0.borrow().base_handle.set_offset(offset);
                }
            }
            SearchAction::Append(c) => search.query.push(c),
        }
        search.refresh(&tracks.items);
    }

    pub fn handle_playlist_search_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .playlist_view
            .as_ref()
            .is_some_and(|view| view.search.editing)
        {
            return false;
        }
        match key.key.as_str() {
            "escape" | "browserback" => self.update_playlist_search(SearchAction::Done),
            "backspace" | "delete" => self.update_playlist_search(SearchAction::Delete),
            "left" | "right" | "tab" | "enter" | "return" | "select" => return false,
            "up" | "down" => {
                let choices = self.choices.borrow();
                let Some((Choice::PlaylistSearch(SearchAction::Append(letter)), _)) =
                    choices.get(self.cursor)
                else {
                    return false;
                };
                let Some(index) = KEYBOARD.find(*letter) else {
                    return false;
                };
                let columns = keyboard_columns(f32::from(window.viewport_size().width));
                let next = if key.key == "up" {
                    index.checked_sub(columns)
                } else {
                    Some(index + columns)
                };
                let Some(next) = next.and_then(|index| KEYBOARD.as_bytes().get(index)) else {
                    return false;
                };
                let Some((index, (_, anchor))) = choices.iter().enumerate().find(|(_, (choice, _))| {
                    matches!(choice, Choice::PlaylistSearch(SearchAction::Append(c)) if *c == char::from(*next))
                }) else { return false };
                self.cursor = index;
                self.keyboard_focus = true;
                anchor.scroll_to(window, cx);
            }
            "space" => self.update_playlist_search(SearchAction::Append(' ')),
            _ if !key.modifiers.control && !key.modifiers.platform && !key.modifiers.function => {
                let Some(typed) = key
                    .key_char
                    .as_deref()
                    .or_else(|| (key.key.chars().count() == 1).then_some(key.key.as_str()))
                else {
                    return false;
                };
                let Some(view) = &mut self.playlist_view else {
                    return false;
                };
                let tracks = if view.liked_songs() {
                    &self.library.liked_songs
                } else {
                    &view.tracks
                };
                view.focused_track = None;
                view.playback_error = None;
                view.search
                    .query
                    .extend(typed.chars().filter(|c| !c.is_control()));
                view.search.refresh(&tracks.items);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn playlist_search_field(&self, search: &Search) -> Div {
        text(21.)
            .px_3()
            .py_2()
            .bg(rgb(self.theme.selection()))
            .truncate()
            .child(if search.query.is_empty() {
                "Track title, artist or album".to_owned()
            } else {
                search.query.clone()
            })
    }

    pub(super) fn playlist_keyboard(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let columns = keyboard_columns(width);
        col()
            .gap_1()
            .children(KEYBOARD.as_bytes().chunks(columns).map(|letters| {
                row().gap_1().children(letters.iter().map(|letter| {
                    let c = char::from(*letter);
                    self.target(Choice::PlaylistSearch(SearchAction::Append(c)), cx)
                        .bg(rgb(self.theme.style().surface))
                        .child(text(17.).child(c.to_string()))
                }))
            }))
            .child(
                row()
                    .gap_1()
                    .child(self.button(
                        "Space",
                        Choice::PlaylistSearch(SearchAction::Append(' ')),
                        cx,
                    ))
                    .child(self.button(
                        "Backspace",
                        Choice::PlaylistSearch(SearchAction::Delete),
                        cx,
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_folding_matches_partial_titles_with_final_sigma() {
        let (mut items, _) = spotify::demo_items(0);
        items[0].title = Some(soloist::TrackTitle::try_new("ΟΣ").expect("track title"));
        let mut search = Search {
            query: "σ".into(),
            ..Search::default()
        };
        search.extend(0, &items);
        assert_eq!(search.results, [0]);
    }

    #[test]
    fn search_matches_title_artist_and_album_in_later_batches() {
        for (query, expected) in [
            ("afTer MID", vec![2]),
            ("mIRA", vec![3, 4]),
            ("DAL lin", vec![3, 4]),
            ("not here", vec![]),
        ] {
            let mut search = Search {
                query: query.into(),
                ..Search::default()
            };
            for offset in [0, 2, 4] {
                let (items, _) = spotify::demo_items(offset);
                search.extend(offset, &items);
            }
            assert_eq!(search.results, expected);
        }
    }
}
