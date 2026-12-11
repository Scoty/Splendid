//! Settings › System › TV controls: the TV's own settings and power actions, in Splendid's
//! style, so LG's menus are rarely needed. Ported from GlassHouse's feature catalogue (MIT,
//! Rory Gallagher): only ordinary user settings are changed, the same ones LG's menus change,
//! so nothing here needs undoing when Splendid is removed.
//!
//! The rows, their values and what OK does come from the shared settings schema
//! (`splendid_protocol::settings`, the same one the server page shows); reading and writing LG's
//! settings is `settings::tv`, which the root agent uses too. Luna calls run as root through the
//! Homebrew Channel when it has root, else as the app.
use serde_json::Value;
pub use splendid_protocol::settings::tv::Luna;
use splendid_protocol::settings::{self, Page, SETTINGS, Setting, Store};
use std::collections::BTreeMap;

/// A change to make on the TV: a schema setting and its new value (`null` for an action).
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub id: &'static str,
    pub value: Value,
}

impl Change {
    pub fn screen_saver() -> Self {
        Self {
            id: "tv.screen_saver",
            value: Value::Null,
        }
    }
    pub fn power_off() -> Self {
        Self {
            id: "tv.power_off",
            value: Value::Null,
        }
    }
}

/// The TV controls rows, in order. The picture mode is not one: LG's list of modes depends on
/// the model, the input and the kind of picture, and holds the modes people save, so Home's TV
/// settings button opens LG's own picture settings for it (the server page reads it out).
pub fn rows() -> impl Iterator<Item = &'static Setting> {
    settings::on_page(Page::TvControls).filter(|s| s.id != "tv.picture_mode")
}

/// What the TV reported. A setting missing from `values` is not read yet or not on this TV.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TvState {
    pub values: BTreeMap<&'static str, Value>,
    pub root: bool,
}

impl TvState {
    pub fn get(&self, id: &str) -> &Value {
        self.values.get(id).unwrap_or(&Value::Null)
    }

    /// The row's value as shown; `None` for actions.
    pub fn value(&self, setting: &Setting) -> Option<String> {
        if setting.is_action() {
            return None;
        }
        let value = self.get(setting.id);
        if value.is_null() && setting.root && !self.root {
            return Some("Needs root".into());
        }
        Some(setting.label(value))
    }

    /// The change OK on a row makes: the next value, or the action.
    pub fn next_change(&self, setting: &'static Setting) -> Option<Change> {
        let value = if setting.is_action() {
            Value::Null
        } else {
            setting.next(self.get(setting.id))?
        };
        Some(Change {
            id: setting.id,
            value,
        })
    }
}

/// Every TV-side setting of the schema, in one call per settings category. The Game page's act
/// on the HDMI input on screen, which is never an input while Splendid is: not read here.
/// Ambient light has its own read ([`read_ambient`]): asking those apps starts them.
pub fn read(luna: &impl Luna) -> TvState {
    let reading = settings::tv::read(
        luna,
        SETTINGS
            .iter()
            .filter(|s| !matches!(s.page, Page::Game | Page::Ambient)),
    );
    TvState {
        values: reading.values,
        root: reading.root,
    }
}

/// PicCap and Hue Sync, each only when installed (Settings › System › Ambient light).
pub fn read_ambient(luna: &impl Luna) -> TvState {
    let reading = settings::tv::read(luna, settings::on_page(Page::Ambient));
    TvState {
        values: reading.values,
        root: reading.root,
    }
}

pub fn apply(luna: &impl Luna, change: &Change) -> Result<(), String> {
    let setting = settings::find(change.id).ok_or("Unknown setting")?;
    if matches!(setting.store, Store::Pref { .. }) {
        return Err(format!("{} is not a TV setting", setting.name));
    }
    settings::tv::write(luna, setting, &change.value)
}

/// Desktop preview values for ambient light: PicCap installed and off, Hue Sync paired.
pub fn demo_ambient() -> TvState {
    let values = [
        ("ambient.piccap", Value::from(false)),
        ("ambient.huesync", Value::from(true)),
        (
            "ambient.huesync_bridge",
            Value::from("Connected · Living room"),
        ),
        ("ambient.huesync_mode", Value::from(0)),
        ("ambient.huesync_intensity", Value::from(2)),
        ("ambient.huesync_brightness", Value::from(75)),
        ("ambient.huesync_background_video", Value::from(true)),
        ("ambient.huesync_background_games", Value::from(false)),
        ("ambient.huesync_auto_start", Value::from(true)),
        ("ambient.huesync_notice", Value::from(false)),
    ]
    .into_iter()
    .collect();
    TvState { values, root: true }
}

/// Desktop preview values (no TV).
pub fn demo() -> TvState {
    let values = [
        ("tv.backlight", Value::from(80)),
        ("tv.energy_saving", Value::from("off")),
        ("tv.sound_output", Value::from("external_arc")),
        ("tv.sleep_timer", Value::from(0)),
        ("tv.screen_shift", Value::from(true)),
        ("tv.logo_luminance", Value::from("low")),
        ("tv.panel_hours", Value::from("4769 h")),
        ("tv.promotions", Value::from(false)),
        ("tv.smart_tips", Value::from(false)),
        (
            "privacy.status",
            Value::from("Viewing information, ad tracking · ACR running"),
        ),
        ("tv.quick_start", Value::from(true)),
        ("tv.block_updates", Value::from(true)),
        ("service.locked", Value::from(true)),
    ]
    .into_iter()
    .collect();
    TvState { values, root: true }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rows_label_values_and_say_when_root_is_missing() {
        let tv = demo();
        let label = |id| tv.value(settings::find(id).unwrap());
        assert_eq!(label("tv.sleep_timer").unwrap(), "Off");
        assert_eq!(label("tv.promotions").unwrap(), "Off");
        assert_eq!(label("tv.restart"), None);
        let unrooted = TvState::default();
        assert_eq!(
            unrooted.value(settings::find("tv.panel_hours").unwrap()),
            Some("Needs root".into())
        );
        assert_eq!(
            unrooted.value(settings::find("tv.quick_start").unwrap()),
            Some("—".into())
        );
    }

    #[test]
    fn ok_cycles_choices_and_wraps() {
        let mut tv = TvState::default();
        tv.values.insert("tv.picture_mode", json!("Sports"));
        tv.values.insert("tv.backlight", json!(100));
        // Read out only, and not a row here: nothing to step through.
        let mode = settings::find("tv.picture_mode").unwrap();
        assert_eq!(tv.next_change(mode), None);
        let light = settings::find("tv.backlight").unwrap();
        assert_eq!(tv.next_change(light).unwrap().value, json!(20));
        assert_eq!(
            tv.next_change(settings::find("tv.panel_hours").unwrap()),
            None
        );
        let restart = settings::find("tv.restart").unwrap();
        assert_eq!(tv.next_change(restart).unwrap().value, Value::Null);
        assert!(restart.destructive());
        assert_eq!(rows().next().unwrap().id, "tv.backlight");
        assert_eq!(rows().next().unwrap().group, Some("PICTURE AND SOUND"));
        assert!(rows().all(|s| s.id != "tv.picture_mode"));
    }
}
