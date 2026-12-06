//! Home stacks: rows of media from linked sources.
//! Configuration lives in preferences; fetched items live in State.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CardShape {
    /// 2:3 posters, 6 per row plus a peek (movies, series, games).
    #[default]
    Poster,
    /// 1:1, 6 per row plus a peek (music).
    Square,
    /// 16:9, 3 per row (YouTube).
    Wide,
}

impl CardShape {
    pub const ALL: [CardShape; 3] = [CardShape::Poster, CardShape::Square, CardShape::Wide];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Poster => "Poster 2:3",
            Self::Square => "Square",
            Self::Wide => "Wide 16:9",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Poster => "Movies, series, games · 6 in a row",
            Self::Square => "Music · 6 in a row",
            Self::Wide => "Videos · 3 in a row",
        }
    }
    /// Card size on the 1920×1080 Home grid.
    pub fn size(self) -> (f32, f32) {
        match self {
            Self::Poster => (270., 405.),
            Self::Square => (270., 270.),
            Self::Wide => (566.4, 318.6),
        }
    }
    pub fn pitch(self) -> f32 {
        match self {
            Self::Wide => 592.8,
            _ => crate::state::HOME_TILE_PITCH,
        }
    }
}

/// Card pitch of the n-th VISIBLE stack row on Home (hidden/empty rows skipped).
pub fn row_pitch(state: &crate::state::State, row: usize) -> f32 {
    visible_rows(state)
        .nth(row)
        .map_or(crate::state::HOME_TILE_PITCH, |(_, s)| s.shape.pitch())
}

/// Cards a Home row shows before its View Library card: long
/// rows made the glide back to the first card stutter.
pub const HOME_ROW_MAX: usize = 20;

/// Whether rows of this source end with the View Library card.
pub fn has_library(source: &str) -> bool {
    matches!(source, "jellyfin" | "plex")
}

/// Posters the n-th visible row shows on Home (the library card not counted).
pub fn row_shown(state: &crate::state::State, row: usize) -> usize {
    visible_rows(state)
        .nth(row)
        .map_or(0, |(i, _)| items(state, i).len().min(HOME_ROW_MAX))
}

/// Cards of a row by its stack index ([`crate::continue_watching::STACK`] for Continue
/// watching, which is not in `preferences.stacks`).
pub fn items(state: &crate::state::State, stack: usize) -> &[StackItem] {
    if stack == crate::continue_watching::STACK {
        &state.continue_items
    } else {
        state.stack_items.get(stack).map_or(&[], Vec::as_slice)
    }
}

/// A row's configuration by its stack index.
pub fn config(state: &crate::state::State, stack: usize) -> Option<&StackConfig> {
    if stack == crate::continue_watching::STACK {
        Some(&crate::continue_watching::CONFIG)
    } else {
        state.preferences.stacks.get(stack)
    }
}

/// Number of cards in the n-th visible stack row, with the "View Library"
/// card that ends it.
pub fn row_len(state: &crate::state::State, row: usize) -> usize {
    // Desktop design QA rows (stacks_view): 12 placeholders and the library card.
    #[cfg(debug_assertions)]
    if row < 2
        && visible_rows(state).next().is_none()
        && std::env::var_os("SPLENDID_STACK_PREVIEW").is_some()
    {
        return 13;
    }
    visible_rows(state).nth(row).map_or(0, |(_, s)| {
        row_shown(state, row) + usize::from(has_library(&s.source))
    })
}

/// Index in preferences.stacks of the n-th visible row.
pub fn row_stack(state: &crate::state::State, row: usize) -> Option<usize> {
    visible_rows(state).nth(row).map(|(i, _)| i)
}

/// Rows Home shows, top to bottom: Continue watching first (when on and not empty), then the
/// configured rows. Each with its stack index.
pub fn visible_rows(
    state: &crate::state::State,
) -> impl Iterator<Item = (usize, &StackConfig)> + '_ {
    let on = state.addon_on(crate::addons::Addon::ContinueWatching);
    let watching = (on && !state.continue_items.is_empty()).then(|| {
        (
            crate::continue_watching::STACK,
            &*crate::continue_watching::CONFIG,
        )
    });
    watching.into_iter().chain(
        state
            .preferences
            .stacks
            .iter()
            .enumerate()
            .filter(move |(i, s)| {
                s.show
                    && source_enabled(state, &s.source)
                    // Continue watching already has the servers' unfinished titles.
                    && !(on && resume_row(s))
                    && state.stack_items.get(*i).is_some_and(|v| !v.is_empty())
            }),
    )
}

/// A server's own "continue watching" row (Jellyfin's Resume, Plex's On Deck).
pub fn resume_row(stack: &StackConfig) -> bool {
    matches!(
        (stack.source.as_str(), stack.collection.as_str()),
        ("jellyfin", "resume") | ("plex", "ondeck")
    )
}

/// The add-on that provides a stack source.
pub fn source_addon(source: &str) -> Option<crate::addons::Addon> {
    match source {
        "jellyfin" => Some(crate::addons::Addon::Jellyfin),
        "plex" => Some(crate::addons::Addon::Plex),
        _ => None,
    }
}

/// Rows of a switched-off add-on are neither fetched nor shown.
pub fn source_enabled(state: &crate::state::State, source: &str) -> bool {
    source_addon(source).is_none_or(|addon| state.addon_on(addon))
}

/// (id, name, available now).
pub const SOURCES: [(&str, &str, bool); 2] =
    [("jellyfin", "Jellyfin", true), ("plex", "Plex", true)];
/// Collection, Type, Card shape, Show on Home, Move up, Move down, Remove.
pub const OPTION_COUNT: usize = 7;

/// Sources whose stack options have no Type row and end with a sign-out row:
/// Collection, Card shape, Show on Home, Move up, Move down, Sign out, Remove.
pub fn compact(source: &str) -> bool {
    matches!(source, "jellyfin" | "plex")
}
pub fn option_count(_source: &str) -> usize {
    OPTION_COUNT
}

/// Every "what" choice: the fixed ones, then bookmark folders and collections
/// (id, label) from the linked account.
pub fn collection_choices(state: &crate::state::State, stack: usize) -> Vec<(String, String)> {
    if state
        .preferences
        .stacks
        .get(stack)
        .is_some_and(|s| s.source == "jellyfin")
    {
        return crate::jellyfin::COLLECTIONS
            .iter()
            .map(|(id, label)| ((*id).to_owned(), (*label).to_owned()))
            .chain(state.jellyfin_views.iter().cloned())
            .collect();
    }
    if state
        .preferences
        .stacks
        .get(stack)
        .is_some_and(|s| s.source == "plex")
    {
        return crate::plex::COLLECTIONS
            .iter()
            .map(|(id, label)| ((*id).to_owned(), (*label).to_owned()))
            .chain(state.plex_views.iter().cloned())
            .collect();
    }
    vec![]
}

/// Home row title for a collection and type, e.g. "New Movies".
pub fn row_title(stack: &StackConfig) -> String {
    if matches!(stack.source.as_str(), "jellyfin" | "plex") {
        return collection_label(stack);
    }
    collection_label(stack)
}

pub fn source_name(id: &str) -> &'static str {
    SOURCES
        .iter()
        .find(|s| s.0 == id)
        .map_or("Media server", |s| s.1)
}
pub fn collection_label(stack: &StackConfig) -> String {
    if stack.source == "jellyfin" {
        return crate::jellyfin::COLLECTIONS
            .iter()
            .find(|c| c.0 == stack.collection)
            .map_or_else(|| stack.list_title.clone(), |c| c.1.to_owned());
    }
    if stack.source == "plex" {
        return crate::plex::COLLECTIONS
            .iter()
            .find(|c| c.0 == stack.collection)
            .map_or_else(|| stack.list_title.clone(), |c| c.1.to_owned());
    }
    stack.list_title.clone()
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct StackConfig {
    pub name: String,
    /// "jellyfin" or "plex".
    pub source: String,
    /// "fresh", "popular", "hot", "continue", "history", "bookmark:<id>", "pick:<id>".
    pub collection: String,
    /// Title of a bookmark folder or collection, shown in Settings.
    pub list_title: String,
    pub shape: CardShape,
    pub show: bool,
}

impl Default for StackConfig {
    fn default() -> Self {
        Self {
            name: "New Movies".into(),
            source: "jellyfin".into(),
            collection: "fresh".into(),
            list_title: String::new(),
            shape: CardShape::Poster,
            show: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StackItem {
    pub title: String,
    /// Cached poster file, when downloaded.
    pub poster: Option<String>,
    /// Media item id (0 for placeholders).
    pub id: i64,
}

/// Whether Home row `index` still shows this source and collection (fetch replies come late).
pub fn row_is(state: &crate::state::State, index: usize, source: &str, collection: &str) -> bool {
    state
        .preferences
        .stacks
        .get(index)
        .is_some_and(|s| s.source == source && s.collection == collection)
}
