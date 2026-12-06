//! Settings › System › TV status: live numbers on the left, every row on the right.
use super::*;

const CPU_LINE: u32 = 0x7fcdeb;
const WARM: u32 = 0xffc46b;
const HOT: u32 = 0xffa98f;

fn label(out: &mut Scene, value: &str, r: Rect) {
    out.text(value, r, text(22., 600, 0.04), c(0xffffff, 0.55), false);
}

/// A thin bar with a fill from 0 to 1.
fn meter(out: &mut Scene, r: Rect, fill: f32, color: u32) {
    out.shape(r, r.h / 2., c(0xffffff, 0.12));
    out.shape(
        Rect::new(r.x, r.y, (r.w * fill.clamp(0., 1.)).max(r.h), r.h),
        r.h / 2.,
        c(color, 0.95),
    );
}

/// One small stat: caption, big value, a meter and a line under it.
fn tile(
    out: &mut Scene,
    assets: &Assets,
    r: Rect,
    name: &str,
    value: &str,
    fill: Option<(f32, u32)>,
    line: &str,
) {
    out.shape(r, CELL_RADIUS, c(0xffffff, 0.06));
    let x = r.x + S16 + 4.;
    let w = r.w - 2. * (S16 + 4.);
    label(out, name, Rect::new(x, r.y + S24, w, 30.));
    out.text(
        value,
        Rect::new(x, r.y + 60., w, 56.),
        weather_type(assets, 44., 700, true),
        WHITE,
        false,
    );
    if let Some((fill, color)) = fill {
        meter(out, Rect::new(x, r.y + 128., w, 6.), fill, color);
    }
    out.text(
        trunc(assets, line, text(20., 500, 0.), w),
        Rect::new(x, r.y + 146., w, 28.),
        text(20., 500, 0.),
        c(0xffffff, 0.68),
        false,
    );
}

fn heat(temp: f32) -> u32 {
    if temp >= 80. {
        HOT
    } else if temp >= 65. {
        WARM
    } else {
        CPU_LINE
    }
}

/// The left glass: CPU now, each core, the last five minutes, then temperature, memory and
/// app storage.
fn live(out: &mut Scene, state: &State, assets: &Assets, h: f32) {
    let on = state.addon_on(crate::addons::Addon::Telemetry);
    let t = state.telemetry.as_ref().filter(|_| on);
    let title_y = TOP + h - 154.;
    let x = LEFT + S32;
    let w = LEFT_W - 2. * S32;
    let top = TOP + S24 + BACK_SIZE + S24;

    if let Some(t) = t {
        // CPU now and its clock.
        label(out, "CPU", Rect::new(x, top, 200., 30.));
        out.text(
            t.cpu_percent
                .map_or_else(|| "–".to_owned(), |v| format!("{v:.0}%")),
            Rect::new(x, top + 40., 260., 84.),
            weather_type(assets, 72., 700, true),
            WHITE,
            false,
        );
        let clock = match (t.cpu_mhz, t.cpu_max_mhz) {
            (Some(now), Some(max)) => format!(
                "{} of {} MHz",
                crate::tv_status::thousands(now),
                crate::tv_status::thousands(max)
            ),
            (Some(now), None) => format!("{} MHz", crate::tv_status::thousands(now)),
            _ => String::new(),
        };
        out.text(
            clock,
            Rect::new(x, top + 128., 300., 28.),
            text(20., 500, 0.),
            c(0xffffff, 0.68),
            false,
        );

        // A bar for each core; a parked core is an empty outline.
        let cores = t.core_percent.clone().unwrap_or_default();
        if !cores.is_empty() {
            let n = cores.len().min(8) as f32;
            let gap = S16;
            let bar_w = ((w - 300. - (n - 1.) * gap) / n).min(56.);
            let total = n * bar_w + (n - 1.) * gap;
            let bx = x + w - total;
            let (by, bh) = (top + 8., 120.);
            for (i, core) in cores.iter().take(8).enumerate() {
                let r = Rect::new(bx + i as f32 * (bar_w + gap), by, bar_w, bh);
                match core {
                    Some(p) => {
                        out.shape(r, 10., c(0xffffff, 0.10));
                        let fill = (bh * (p / 100.).clamp(0., 1.)).max(4.);
                        out.shape(
                            Rect::new(r.x, r.y + bh - fill, r.w, fill),
                            10.,
                            c(CPU_LINE, 0.95),
                        );
                    }
                    None => out.border(r, 10., 1.5, c(0xffffff, 0.16)),
                }
                out.text(
                    (i + 1).to_string(),
                    Rect::new(r.x, by + bh + 6., r.w, 26.),
                    text(18., 500, 0.),
                    c(0xffffff, 0.55),
                    true,
                );
            }
        }

        // The last five minutes on a fixed 0–100 scale, filling from the left.
        let chart = Rect::new(x, top + 168., w, 96.);
        out.shape(
            Rect::new(chart.x, chart.y + chart.h, chart.w, 1.),
            0.,
            c(0xffffff, 0.14),
        );
        let series: Vec<f64> = state.telemetry_cpu.iter().copied().collect();
        // Half a minute of samples before a line means anything.
        if series.len() >= 6 {
            let width = chart.w * (series.len() as f32 / 60.).clamp(0.08, 1.);
            super::super::widgets_view::sparkline_in(
                out,
                &series,
                Rect::new(chart.x, chart.y, width, chart.h),
                CPU_LINE,
                3.,
                true,
                Some((0., 100.)),
            );
        }
        out.text(
            "Last 5 minutes",
            Rect::new(x, chart.y + chart.h + 8., w, 26.),
            text(18., 500, 0.),
            c(0xffffff, 0.55),
            false,
        );

        // Temperature, memory, app storage.
        let ty = chart.y + chart.h + 48.;
        let tile_w = (w - 2. * S16) / 3.;
        let tile_h = title_y - S24 - ty;
        let at = |i: f32| Rect::new(x + i * (tile_w + S16), ty, tile_w, tile_h);
        if tile_h >= 180. {
            let (temp, temp_line) = match t.temperature_c {
                Some(v) => (
                    format!("{v:.0}°C"),
                    match (t.temperature_min_c, t.temperature_max_c) {
                        (Some(lo), Some(hi)) => format!("{lo:.0}–{hi:.0}°C"),
                        _ => "Processor".into(),
                    },
                ),
                None => ("–".into(), "Not reported".into()),
            };
            tile(
                out,
                assets,
                at(0.),
                "SOC",
                &temp,
                t.temperature_c
                    .map(|v| (((v - 30.) / 60.).clamp(0., 1.), heat(v))),
                &temp_line,
            );
            let memory = t.mem_used_percent();
            let memory_line = match (t.mem_total_mb, t.mem_available_mb) {
                (Some(total), Some(available)) => format!(
                    "{:.1} of {:.1} GB",
                    total.saturating_sub(available) as f32 / 1024.,
                    total as f32 / 1024.
                ),
                _ => "Not reported".into(),
            };
            tile(
                out,
                assets,
                at(1.),
                "MEMORY",
                &memory.map_or_else(|| "–".into(), |v| format!("{v:.0}%")),
                memory.map(|v| ((v / 100.).clamp(0., 1.), CPU_LINE)),
                &memory_line,
            );
            let storage = match (t.storage_free_mb, t.storage_total_mb) {
                (Some(free), Some(total)) if total > 0 => Some((free, total)),
                _ => None,
            };
            tile(
                out,
                assets,
                at(2.),
                "APPS",
                &storage.map_or_else(|| "–".into(), |(free, _)| crate::tv_status::size_text(free)),
                storage.map(|(free, total)| (1. - free as f32 / total as f32, CPU_LINE)),
                &storage.map_or_else(
                    || "Not reported".into(),
                    |(_, total)| format!("free of {}", crate::tv_status::size_text(total)),
                ),
            );
        }
    } else {
        out.text(
            if on {
                "Reading the TV…"
            } else {
                "Turn on TV status in Settings › System › Add-ons"
            },
            Rect::new(x, top + 200., w, 44.),
            text(27., 500, 0.),
            c(0xffffff, 0.68),
            true,
        );
    }

    let text_w = LEFT_W - 2. * S24;
    out.text(
        "TV status",
        Rect::new(LEFT + S24, title_y, text_w, 44.),
        text(31., 600, 0.),
        WHITE,
        true,
    );
    out.text(
        if on {
            "Updated every 5 seconds"
        } else {
            "Off in Add-ons"
        },
        Rect::new(LEFT + S24, title_y + 52., text_w, 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.68),
        true,
    );
}

pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    live(out, state, assets, MAX_HEIGHT);
    // Not animated: the preview redraws only when new numbers arrive.
    out.settings_sidebar_key = 0;
    out.settings_sidebar_range = start..out.draw.len();
    let on = state.addon_on(crate::addons::Addon::Telemetry);
    let rows = crate::tv_status::rows(state.telemetry.as_ref().filter(|_| on));
    let entries = rows
        .iter()
        .enumerate()
        .map(|(i, row)| Entry {
            heading: row.heading,
            target: Target::TvStatusRow(i),
            content: CellContent {
                name: row.name,
                value: Some(&row.value),
                desc: row.desc.as_deref(),
                chevron: false,
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}
