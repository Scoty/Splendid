//! Home stack rows under Favorites. Cards are flat (no text, no gradients),
//! clipped by the bottom of the screen, and enter one after another.
use super::*;
use crate::stacks::{CardShape, StackItem};

const CARD_RADIUS: f32 = crate::view::TILE_RADIUS;

/// (title, source, shape, cards, ends with View Library, is Continue watching), top to bottom.
type Row = (String, String, CardShape, Vec<StackItem>, bool, bool);

fn rows(state: &State) -> Vec<Row> {
    let mut rows = Vec::new();
    for (i, stack) in crate::stacks::visible_rows(state) {
        let mut items = crate::stacks::items(state, i).to_vec();
        items.truncate(crate::stacks::HOME_ROW_MAX);
        let watching = i == crate::continue_watching::STACK;
        // Continue watching holds the titles of the Favorites app in focus. The row's title
        // leaves its name out (the tile above is that app); its cards use it to say which titles
        // open elsewhere.
        let source = if watching {
            state
                .continue_app
                .as_ref()
                .and_then(|id| state.inventory.apps.iter().find(|a| &a.id == id))
                .map_or_else(String::new, |app| app.title.clone())
        } else {
            source_label(&stack.source).to_owned()
        };
        rows.push((
            stack.name.clone(),
            source,
            stack.shape,
            items,
            crate::stacks::has_library(&stack.source),
            watching,
        ));
    }
    // Desktop-only design QA: SPLENDID_STACK_PREVIEW=1 shows placeholder "New" and "Popular" rows.
    #[cfg(debug_assertions)]
    if rows.is_empty() && std::env::var_os("SPLENDID_STACK_PREVIEW").is_some() {
        rows.push((
            "Continue Watching".into(),
            "Jellyfin".into(),
            CardShape::Poster,
            vec![StackItem::default(); 12],
            true,
            false,
        ));
        rows.push((
            "Popular Movies".into(),
            "Media".into(),
            CardShape::Poster,
            vec![StackItem::default(); 12],
            true,
            false,
        ));
    }
    rows
}

pub(super) fn home_stacks(out: &mut Scene, state: &State, assets: &Assets, top: f32) {
    let mut y = top;
    for (row, (name, source, shape, items, library, watching)) in
        rows(state).into_iter().enumerate()
    {
        if y > 1080. {
            // Off screen: not drawn, but the page can still scroll down to it.
            y += SECTION_TITLE_H + SECTION_TITLE_GAP + shape.size().1 + 48.;
            continue;
        }
        let row_start = out.draw.len();
        let title_start = out.draw.len();
        stack_title(out, assets, &name, if watching { "" } else { &source }, y);
        out.enter(title_start, state, 0.36 + 0.12 * row as f32, 22.);
        let (w, h) = shape.size();
        let card_y = y + SECTION_TITLE_H + SECTION_TITLE_GAP;
        let shift = if state.stack_scroll.0 == row {
            state.stack_scroll.1
        } else {
            0.
        } + state.stack_return_shift(row)
            + state.bounce_at(crate::state::BounceAxis::Stack(row));
        let count = items.len() + usize::from(library);
        for index in 0..count {
            let item = items.get(index);
            let x = crate::state::HOME_STRIP_LEFT + index as f32 * shape.pitch() - shift;
            if x > 1920. {
                break;
            }
            if x + w < 0. {
                continue;
            }
            let target = Target::StackCard(row, index);
            let rect = Rect::new(x, card_y, w, h);
            let start = out.draw.len();
            let f = state.focus_level(&target);
            let (pop, sheen) = state.focus_pop(&target);
            let zoom = 1. + 0.06 * pop;
            let r = Rect::new(
                rect.x - rect.w * (zoom - 1.) / 2.,
                rect.y - rect.h * (zoom - 1.) / 2.,
                rect.w * zoom,
                rect.h * zoom,
            );
            out.shadow(r, CARD_RADIUS, 26. + 14. * f, 8. + 4. * f, 0.16 + 0.1 * f);
            out.accent_glow(r, CARD_RADIUS, f, state);
            let meta = item
                .filter(|_| watching)
                .and_then(|i| state.continue_meta.get(&i.id));
            if item.is_none() {
                library_card(out, assets, r, f);
            } else if let Some(path) = item.and_then(|i| i.poster.as_ref()) {
                out.draw.push(Draw::TintedImage(
                    path.clone(),
                    r,
                    CARD_RADIUS,
                    false,
                    [1.; 4],
                ));
            } else {
                out.shape(
                    r,
                    CARD_RADIUS,
                    if index % 2 == 0 {
                        c(0x3a3d44, 1.)
                    } else {
                        c(0x34373e, 1.)
                    },
                );
            }
            if let (Some(meta), Some(it)) = (meta, item) {
                watching_overlay(out, assets, state, r, it, meta, &source);
            } else if item.is_some_and(|it| it.poster.is_none()) {
                let it = item.unwrap();
                out.text(
                    &it.title,
                    Rect::new(r.x + 20., r.y + r.h - 110., r.w - 40., 85.),
                    heading_fixed(assets, 28., 800),
                    c(0xffffff, 0.95),
                    false,
                );
            }
            out.border(r, CARD_RADIUS, 1., c(0xffffff, 0.06));
            out.focus_ring(r, CARD_RADIUS, f, state);
            if let Some(progress) = sheen {
                out.draw
                    .push(Draw::Sheen(r, CARD_RADIUS, progress, c(0xffffff, 0.14)));
            }
            // Scrollable: focusing a row lifts Home until the whole card is visible.
            out.control(target, rect, true);
            out.input_cascade(start, state, index + row * 2);
        }
        // Continue watching's titles change with the app in focus: they rise in, briefly.
        if watching && let Some(at) = state.continue_changed {
            let t = motion::progress(at.elapsed().as_secs_f32(), crate::continue_watching::FADE);
            for draw in &mut out.draw[row_start..] {
                motion::transform(draw, 0., 12. * (1. - t), t);
            }
        }
        // Clean wallpaper mode: rows drop away one after another.
        // Row after row, each card a beat after the one to its left.
        crate::view::ambient_move(
            &mut out.draw[row_start..],
            state,
            0.,
            (1180. - y).max(400.),
            |r| 6. + 1.5 * row as f32 + (r.x / 1920.).clamp(0., 1.),
        );
        y = card_y + h + 48.;
    }
    out.page_bottom = out.page_bottom.max(y - 48.);
}

/// Continue watching: title, where it is and how far it got, over the card's lower part. The
/// row is the app in focus; a card that opens elsewhere (a Litefin row's title without a TMDB id
/// opens Splendid's Jellyfin page) says where.
fn watching_overlay(
    out: &mut Scene,
    assets: &Assets,
    state: &State,
    r: Rect,
    item: &StackItem,
    meta: &crate::continue_watching::Meta,
    row_app: &str,
) {
    let shade = Rect::new(r.x, r.y + r.h * 0.38, r.w, r.h * 0.62);
    out.draw.push(Draw::RoundedGradient(
        shade,
        CARD_RADIUS,
        c(0x000000, 0.),
        c(0x000000, 0.78),
    ));
    let x = r.x + 22.;
    let w = r.w - 44.;
    let bar_y = r.y + r.h - 18.;
    let mut y = r.y + r.h - 34.;
    if let Some(progress) = meta.progress {
        out.shape(Rect::new(x, bar_y, w, 5.), 2.5, c(0xffffff, 0.28));
        let (a, b) = state.accent_colors();
        let b = if state.preferences.accent.kind == "gradient" {
            b
        } else {
            a
        };
        out.draw.push(Draw::HGradient(
            Rect::new(x, bar_y, (w * progress.clamp(0.02, 1.)).max(6.), 5.),
            2.5,
            c(a, 1.),
            c(b, 1.),
        ));
        y -= 8.;
    }
    let small = TextStyle::new(19.).weight(500);
    let second = if meta.app == row_app || meta.app.is_empty() {
        meta.detail.clone()
    } else if meta.detail.is_empty() {
        meta.app.clone()
    } else {
        format!("{}  ·  {}", meta.app, meta.detail)
    };
    if second.is_empty() {
        // The title takes the second line's place.
        y += 24.;
    } else {
        out.text(
            &second,
            Rect::new(x, y - 24., w, 26.),
            small,
            c(0xffffff, 0.72),
            false,
        );
    }
    out.text(
        &item.title,
        Rect::new(x, y - 62., w, 36.),
        heading_fixed(assets, 27., 700),
        c(0xffffff, 0.96),
        false,
    );
}

/// Last card of a row: the grey View Library card that opens the whole list.
fn library_card(out: &mut Scene, assets: &Assets, r: Rect, f: f32) {
    out.glass(r, CARD_RADIUS);
    out.shape(r, CARD_RADIUS, c(0xffffff, 0.06 + 0.04 * f));
    let disc = r.h * 0.18;
    let circle = Rect::new(
        r.x + (r.w - disc) / 2.,
        r.y + r.h / 2. - disc - 14.,
        disc,
        disc,
    );
    out.shape(circle, disc / 2., c(0xffffff, 0.12));
    out.icon(assets, "grid", circle.inset(disc * 0.24), c(0xffffff, 0.95));
    let style = heading_fixed(assets, 32., 600).tracking(-0.01);
    out.text(
        "View Library",
        Rect::new(r.x, r.y + r.h / 2. + 14., r.w, 44.),
        style,
        c(0xffffff, 0.94),
        true,
    );
}

/// Where a row comes from, as people know it: media rows are media lists.
fn source_label(source: &str) -> &'static str {
    match source {
        "media" => "Media",
        "jellyfin" => "Jellyfin",
        "plex" => "Plex",
        _ => "",
    }
}

/// Row headline with its source beside it, quieter than the headline.
fn stack_title(out: &mut Scene, assets: &Assets, name: &str, source: &str, y: f32) {
    section_title(out, assets, name, y);
    if source.is_empty() {
        return;
    }
    let head = heading_fixed(assets, 31., 700).tracking(-0.01);
    let x = 84. + assets.width(name, head);
    let variant = std::env::var("SPLENDID_SOURCE_STYLE").unwrap_or_default();
    match variant.as_str() {
        "b" => {
            let style = TextStyle::new(20.).weight(600);
            let w = assets.width(source, style) + 32.;
            let pill = Rect::new(x + 16., y + (SECTION_TITLE_H - 34.) / 2. + 2., w, 34.);
            out.glass(pill, 17.);
            out.text(
                source,
                line_box(pill, style),
                style,
                c(0xffffff, 0.78),
                true,
            );
        }
        "c" => {
            let style = TextStyle::new(18.).weight(600).tracking(0.12);
            out.text(
                source.to_uppercase(),
                Rect::new(84., y - 26., 600., 24.),
                style,
                c(0xffffff, 0.55),
                false,
            );
        }
        _ => {
            let style = heading_fixed(assets, 31., 500).tracking(-0.01);
            out.text(
                format!("  ·  {source}"),
                Rect::new(x, y, 600., SECTION_TITLE_H),
                style,
                c(0xffffff, 0.5),
                false,
            );
        }
    }
}
