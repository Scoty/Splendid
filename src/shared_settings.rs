//! Splendid's own settings by the shared schema (`splendid_protocol::settings`): read and
//! changed by id, the same way from the TV's Settings and from the server page.
use crate::state::{Effect, State};
use serde_json::Value;
use splendid_protocol::settings::{self, Actor, Setting, Store};
use std::time::Instant;

/// Splendid's preferences as the schema sees them (the file's JSON shape).
fn preferences(state: &State) -> Value {
    serde_json::to_value(&state.preferences).unwrap_or_default()
}

/// One Splendid setting's value. Only its own top-level field is serialized: the TV controls
/// page draws every frame while its illustration moves, and the whole file (apps played, playback
/// positions) costs far more.
pub fn value(state: &State, setting: &Setting) -> Value {
    let Store::Pref { pointer, .. } = setting.store else {
        return Value::Null;
    };
    let top = pointer
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("");
    let mut file = serde_json::Map::new();
    if let Some(found) = field::get(&state.preferences, top) {
        file.insert(top.to_owned(), found);
    }
    settings::pref_value(&Value::Object(file), setting)
}

/// A Splendid setting's value as shown in a row.
pub fn label(state: &State, setting: &Setting) -> String {
    let value = value(state, setting);
    let text = setting.label(&value);
    // The TV's own saver time, read from the TV, follows the switch.
    if setting.id == "home.tv_saver_handoff"
        && value == true
        && let Some(minutes) = state.saver_minutes
    {
        return format!("{text} · {minutes} min");
    }
    text
}

/// What OK on a Splendid setting's row does: the next value.
pub fn activate(state: &mut State, setting: &'static Setting) -> Vec<Effect> {
    let Some(next) = setting.next(&value(state, setting)) else {
        return vec![];
    };
    match set(state, setting, &next) {
        Ok(effects) => effects,
        Err(error) => {
            state.notify(error);
            vec![]
        }
    }
}

/// Changes one Splendid setting (a preference, or an action the launcher does), with what the
/// same choice in the TV's Settings does besides.
pub fn set(
    state: &mut State,
    setting: &'static Setting,
    value: &Value,
) -> Result<Vec<Effect>, String> {
    let value = setting.check(value)?;
    let pointer = match setting.store {
        Store::Pref { pointer, .. } => pointer,
        Store::Action {
            by: Actor::Launcher,
        } => return action(state, setting),
        _ => return Err(format!("{} is a TV setting", setting.name)),
    };
    if let Some(addon) = pointer
        .strip_prefix("/addons/")
        .and_then(crate::addons::Addon::from_id)
    {
        if state.safe_start {
            state.notify("Safe start: add-ons come back after a restart of Splendid");
        }
        return Ok(vec![Effect::Addon(addon, value == true)]);
    }
    let mut json = preferences(state);
    settings::set_pref(&mut json, setting, value)?;
    let mut next: crate::model::Preferences = serde_json::from_value(json)
        .map_err(|_| format!("{}: Splendid can't use this value", setting.name))?;
    next.sanitize();
    next.as_read = std::mem::take(&mut state.preferences.as_read);
    let previous = std::mem::replace(&mut state.preferences, next);
    follow_up(state, setting.id, &previous);
    state.dirty = true;
    Ok(vec![Effect::Save])
}

/// What the TV's Settings do after the same choice, beyond the value itself.
fn follow_up(state: &mut State, id: &str, previous: &crate::model::Preferences) {
    match id {
        "appearance.accent" => {
            let (from, to) = (previous.accent.colors(), state.preferences.accent.colors());
            if from != to {
                state.accent_transition = Some((from.0, from.1, Instant::now()));
            }
        }
        "wallpaper.background" => {
            let (old, new) = (&previous.background, state.preferences.background.clone());
            state.previous_background = (!state.preferences.reduced_motion
                && *old != new
                && old != "video"
                && new != "video")
                .then(|| (old.clone(), Instant::now()));
            if new != "video" {
                state.photo_background_backup = new;
            }
        }
        "general.language" => state.weather.cancel_search(),
        "widgets.show_weather" => {
            if state.preferences.show_weather {
                state.restore_weather_widget();
            }
            state.weather.invalidate_forecast();
        }
        _ => {}
    }
}

fn action(state: &mut State, setting: &Setting) -> Result<Vec<Effect>, String> {
    match setting.id {
        "general.run_setup" => {
            state.open_setup(false);
            Ok(vec![])
        }
        _ => Err(format!("{}: this Splendid can't do it", setting.name)),
    }
}

/// Serializes one field of a struct, skipping the others.
mod field {
    use serde::Serialize;
    use serde::ser::{Error as _, Impossible, SerializeStruct, Serializer};
    use serde_json::Value;

    pub fn get(value: &impl Serialize, name: &str) -> Option<Value> {
        let mut grab = Grab { name, found: None };
        value.serialize(&mut grab).ok()?;
        grab.found
    }

    struct Grab<'a> {
        name: &'a str,
        found: Option<Value>,
    }

    type Error = serde_json::Error;

    macro_rules! refuse {
        ($($method:ident($($arg:ty),*);)*) => {$(
            fn $method(self, $(_: $arg),*) -> Result<(), Error> {
                Err(Error::custom("not a struct"))
            }
        )*};
    }

    impl Serializer for &mut Grab<'_> {
        type Ok = ();
        type Error = Error;
        type SerializeSeq = Impossible<(), Error>;
        type SerializeTuple = Impossible<(), Error>;
        type SerializeTupleStruct = Impossible<(), Error>;
        type SerializeTupleVariant = Impossible<(), Error>;
        type SerializeMap = Impossible<(), Error>;
        type SerializeStruct = Self;
        type SerializeStructVariant = Impossible<(), Error>;

        refuse! {
            serialize_bool(bool); serialize_i8(i8); serialize_i16(i16); serialize_i32(i32);
            serialize_i64(i64); serialize_u8(u8); serialize_u16(u16); serialize_u32(u32);
            serialize_u64(u64); serialize_f32(f32); serialize_f64(f64); serialize_char(char);
            serialize_str(&str); serialize_bytes(&[u8]); serialize_none(); serialize_unit();
            serialize_unit_struct(&'static str);
            serialize_unit_variant(&'static str, u32, &'static str);
        }
        fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<(), Error> {
            Err(Error::custom("not a struct"))
        }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: &T,
        ) -> Result<(), Error> {
            Err(Error::custom("not a struct"))
        }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: &T,
        ) -> Result<(), Error> {
            Err(Error::custom("not a struct"))
        }
        fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Error> {
            Err(Error::custom("not a struct"))
        }
        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Error> {
            Err(Error::custom("not a struct"))
        }
        fn serialize_tuple_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleStruct, Error> {
            Err(Error::custom("not a struct"))
        }
        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleVariant, Error> {
            Err(Error::custom("not a struct"))
        }
        fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Error> {
            Err(Error::custom("not a struct"))
        }
        fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Error> {
            Ok(self)
        }
        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStructVariant, Error> {
            Err(Error::custom("not a struct"))
        }
    }

    impl SerializeStruct for &mut Grab<'_> {
        type Ok = ();
        type Error = Error;
        fn serialize_field<T: ?Sized + Serialize>(
            &mut self,
            key: &'static str,
            value: &T,
        ) -> Result<(), Error> {
            if key == self.name {
                self.found = Some(serde_json::to_value(value)?);
            }
            Ok(())
        }
        fn end(self) -> Result<(), Error> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Preferences;
    use serde_json::json;
    use splendid_protocol::settings::{Kind, Page, SETTINGS};

    fn state() -> State {
        State::new(Preferences::default())
    }

    /// Every Splendid preference in the schema names a real field, with the launcher's default,
    /// and every choice is one the launcher reads back as itself.
    #[test]
    fn the_schema_matches_the_launchers_preferences() {
        let defaults = serde_json::to_value(Preferences::default()).unwrap();
        for setting in SETTINGS {
            let Store::Pref { pointer, default } = setting.store else {
                continue;
            };
            let found = defaults.pointer(pointer);
            if let Some(addon) = pointer
                .strip_prefix("/addons/")
                .and_then(crate::addons::Addon::from_id)
            {
                assert_eq!(
                    default.to_value(),
                    json!(addon.info().default_on),
                    "{}",
                    setting.id
                );
                continue;
            }
            let found = found.unwrap_or_else(|| panic!("{}: no {pointer}", setting.id));
            assert!(default.matches(found), "{}: default {found}", setting.id);
            if let Kind::Choice { options } = setting.kind {
                for option in options {
                    let mut state = state();
                    set(&mut state, setting, &option.value.to_value())
                        .unwrap_or_else(|e| panic!("{}: {e}", setting.id));
                    let back = value(&state, setting);
                    assert_eq!(
                        back,
                        settings::pref_value(&preferences(&state), setting),
                        "{}: one field reads as the whole file",
                        setting.id
                    );
                    assert!(
                        option.value.matches(&back),
                        "{}: {:?} read back as {back}",
                        setting.id,
                        option.value
                    );
                }
            }
        }
    }

    /// Every add-on is in the schema, in the launcher's order, with its name.
    #[test]
    fn the_schema_lists_every_addon() {
        let rows: Vec<_> = settings::on_page(Page::Addons).collect();
        assert_eq!(rows.len(), crate::addons::Addon::ALL.len());
        for (setting, addon) in rows.iter().zip(crate::addons::Addon::ALL) {
            assert_eq!(setting.id, format!("addons.{}", addon.id()));
            assert_eq!(setting.name, addon.info().name, "{}", setting.id);
        }
    }

    /// The choices cover what the launcher offers: languages, fonts, sizes, wallpapers, units.
    #[test]
    fn the_choices_cover_the_launchers_own() {
        let count = |id| match settings::find(id).unwrap().kind {
            Kind::Choice { options } => options.len(),
            _ => 0,
        };
        assert_eq!(count("general.language"), crate::i18n::Language::ALL.len());
        assert_eq!(
            count("appearance.heading_font"),
            crate::typography::HeadingFont::ALL.len()
        );
        assert_eq!(
            count("appearance.text_font"),
            crate::typography::TextFont::ALL.len()
        );
        assert_eq!(
            count("appearance.ui_resolution"),
            crate::model::UiResolution::ALL.len()
        );
        assert_eq!(
            count("appearance.accent"),
            crate::model::ACCENT_SOLIDS.len() + crate::model::ACCENT_GRADIENTS.len()
        );
        assert_eq!(
            count("appearance.screensaver"),
            crate::state::SCREENSAVER_STEPS.len()
        );
        // The photos, and the video.
        assert_eq!(
            count("wallpaper.background"),
            crate::model::BACKGROUNDS.len() + 1
        );
        for font in crate::typography::HeadingFont::ALL {
            let value = serde_json::to_value(font).unwrap();
            let setting = settings::find("appearance.heading_font").unwrap();
            assert_eq!(setting.label(&value), font.name(), "{value}");
        }
        for font in crate::typography::TextFont::ALL {
            let value = serde_json::to_value(font).unwrap();
            let setting = settings::find("appearance.text_font").unwrap();
            assert_eq!(setting.label(&value), font.name(), "{value}");
        }
        let sizes = |id| match settings::find(id).unwrap().kind {
            Kind::Number { min, max, .. } => (min, max),
            _ => (0, 0),
        };
        assert_eq!(sizes("appearance.heading_size"), (85, 170));
        assert_eq!(sizes("appearance.text_size"), (90, 150));
    }

    #[test]
    fn a_change_does_what_the_tvs_settings_do() {
        let mut state = state();
        let accent = settings::find("appearance.accent").unwrap();
        assert_eq!(
            set(&mut state, accent, &json!("teal")),
            Ok(vec![Effect::Save])
        );
        assert_eq!(state.preferences.accent.kind, "solid");
        assert_eq!(state.preferences.accent.id, "Teal");
        assert!(state.accent_transition.is_some());
        set(&mut state, accent, &json!("Ruby")).unwrap();
        assert_eq!(state.preferences.accent.kind, "gradient");

        let size = settings::find("appearance.heading_size").unwrap();
        set(&mut state, size, &json!(152)).unwrap();
        assert_eq!(state.preferences.heading_size_pct, 150);
        assert!(set(&mut state, size, &json!("big")).is_err());

        let addon = settings::find("addons.crypto").unwrap();
        assert_eq!(
            set(&mut state, addon, &json!(true)),
            Ok(vec![Effect::Addon(crate::addons::Addon::Crypto, true)])
        );
        let tv = settings::find("tv.picture_mode").unwrap();
        assert!(set(&mut state, tv, &json!("vivid")).is_err());

        let ready = settings::find("home.ready_apps").unwrap();
        assert_eq!(activate(&mut state, ready), vec![Effect::Save]);
        assert_eq!(state.preferences.ready_apps, 2);
        let handoff = settings::find("home.tv_saver_handoff").unwrap();
        state.saver_minutes = Some(5);
        assert_eq!(label(&state, handoff), "On · 5 min");
    }
}
