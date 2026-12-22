//! Splendid's own settings by the shared schema (`splendid_protocol::settings`): read and
//! changed by id, the same way from the TV's Settings and from the server page.
//!
//! The server page's changes reach the launcher through the root agent: it writes
//! `settings.json` (`{"seq", "changes": {id: value}}`) in the run directory, which only root can
//! write, and waits for `inbox/settings-done` (`{"seq", "results": {id: "ok" | error}}`). The
//! launcher applies each change as if it were chosen on the TV (same follow-ups, same save), so a
//! change shows at once and nothing restarts. With no launcher running, the agent writes the
//! preferences file itself (helper/src/settings.rs).
use crate::state::{Effect, State};
use serde_json::{Map, Value};
use splendid_protocol::settings::{self, Actor, Kind, Setting, Store};
use std::path::Path;
use std::time::{Duration, Instant};

/// The request, in the run directory (root's).
const REQUEST: &str = "settings.json";
/// The answer, in the launcher's inbox.
const DONE: &str = "inbox/settings-done";
/// The largest request read.
const REQUEST_LIMIT: u64 = 64 * 1024;
/// How often the launcher looks for a request: the agent waits up to 6 s for the answer.
const POLL: Duration = Duration::from_millis(500);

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
    // An app by its name.
    if let Kind::App { options } = setting.kind
        && let Some(id) = value.as_str()
        && !options.iter().any(|o| o.value.matches(&value))
        && let Some(app) = state.inventory.apps.iter().find(|a| a.id == id)
    {
        return app.title.clone();
    }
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

/// What a setting's list offers, with each choice's label: its options, then for an app the
/// TV's apps by name (as the server page lists them, helper/src/remote_keys.rs `apps`), without
/// Splendid itself and the inputs, which are options where they can be chosen.
pub fn choices(state: &State, setting: &Setting) -> Vec<(Value, String)> {
    let (Kind::Choice { options } | Kind::App { options }) = setting.kind else {
        return vec![];
    };
    let mut out: Vec<(Value, String)> = options
        .iter()
        .map(|o| (o.value.to_value(), o.label.to_owned()))
        .collect();
    if matches!(setting.kind, Kind::App { .. }) {
        let mut apps: Vec<(Value, String)> = state
            .inventory
            .apps
            .iter()
            .filter(|app| {
                app.id != crate::platform::APP_ID
                    && !app.id.starts_with("com.webos.app.hdmi")
                    && settings::valid_app_id(&app.id)
                    && !out.iter().any(|(id, _)| *id == app.id.as_str())
            })
            .map(|app| (Value::from(app.id.as_str()), app.title.clone()))
            .collect();
        apps.sort_by_key(|(_, title)| title.to_lowercase());
        apps.dedup_by(|a, b| a.0 == b.0);
        out.extend(apps);
    }
    out
}

/// The title over a setting's list of choices: its name, or where the name alone ("Then")
/// needs its page's sense.
pub fn pick_title(setting: &Setting) -> &'static str {
    match setting.id {
        "screen_time.action" => "At the limit",
        "screen_time.app_action" => "At an app's limit",
        _ => setting.name,
    }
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
        "appearance.saver_preview" => state.preview_saver().map(|()| vec![]),
        _ => Err(format!("{}: this Splendid can't do it", setting.name)),
    }
}

/// A change set from the server page.
#[derive(Debug, PartialEq)]
pub struct Request {
    pub seq: String,
    pub changes: std::collections::BTreeMap<String, Value>,
}

/// Looks for the agent's requests every half second.
#[derive(Default)]
pub struct Remote {
    at: Option<Instant>,
    /// The last request answered: the agent removes it, but may not have yet.
    seq: Option<String>,
}

impl Remote {
    pub fn poll(&mut self, dir: Option<&Path>) -> Option<Request> {
        let dir = dir?;
        if self.at.is_some_and(|t| t.elapsed() < POLL) {
            return None;
        }
        self.at = Some(Instant::now());
        let request = read_request(&dir.join(REQUEST))?;
        if self.seq.as_deref() == Some(request.seq.as_str()) {
            return None;
        }
        self.seq = Some(request.seq.clone());
        Some(request)
    }
}

/// The request, when root wrote it (only root can write the run directory; checked again here).
fn read_request(path: &Path) -> Option<Request> {
    #[cfg(feature = "webos")]
    {
        use std::os::unix::fs::MetadataExt;
        // Tests write the request as whoever runs them.
        #[cfg(test)]
        let root = unsafe { libc::geteuid() };
        #[cfg(not(test))]
        let root = 0;
        if std::fs::symlink_metadata(path).ok()?.uid() != root {
            return None;
        }
    }
    let bytes = crate::storage::read_file(path, REQUEST_LIMIT).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let seq = value["seq"].as_str()?;
    if seq.is_empty() || seq.len() > 64 {
        return None;
    }
    let changes = value["changes"]
        .as_object()?
        .iter()
        .map(|(id, v)| (id.clone(), v.clone()))
        .collect();
    Some(Request {
        seq: seq.to_owned(),
        changes,
    })
}

/// Applies a request from the server page: the results by id, and the effects to run before
/// answering (the save comes first, so the agent reads the new values back).
pub fn apply(state: &mut State, request: &Request) -> (Map<String, Value>, Vec<Effect>) {
    let mut results = Map::new();
    let mut effects = Vec::new();
    match settings::check_changes(&request.changes) {
        Ok(changes) => {
            for (setting, value) in changes {
                let result = match set(state, setting, &value) {
                    Ok(more) => {
                        effects.extend(more);
                        "ok".to_owned()
                    }
                    Err(error) => error,
                };
                results.insert(setting.id.into(), result.into());
            }
        }
        Err(error) => {
            for id in request.changes.keys() {
                results.insert(id.clone(), error.clone().into());
            }
        }
    }
    // One save is enough for the whole set.
    let mut saved = false;
    effects.retain(|e| !matches!(e, Effect::Save) || !std::mem::replace(&mut saved, true));
    (results, effects)
}

/// Tells the agent how a request went.
pub fn answer(dir: Option<&Path>, seq: &str, results: Map<String, Value>) {
    let Some(dir) = dir else { return };
    let text = serde_json::json!({ "seq": seq, "results": results }).to_string();
    if let Err(error) = crate::safety_link::write_inbox(&dir.join(DONE), &text) {
        eprintln!("Splendid settings from the server: {error}");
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
            if let Kind::Choice { options } | Kind::App { options } = setting.kind {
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
            crate::model::UiResolution::OFFERED.len()
        );
        assert_eq!(
            count("appearance.accent"),
            crate::model::ACCENT_SOLIDS.len() + crate::model::ACCENT_GRADIENTS.len()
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

        // A page that still offers 1440p gets 1080p.
        let resolution = settings::find("appearance.ui_resolution").unwrap();
        set(&mut state, resolution, &json!("4k")).unwrap();
        set(&mut state, resolution, &json!("1440p")).unwrap();
        assert_eq!(value(&state, resolution), "1080p");
        assert_eq!(label(&state, resolution), "1080p");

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

    #[test]
    fn requests_are_answered_once_with_one_save() {
        let dir = Folder::new("requests");
        std::fs::create_dir(dir.path().join("inbox")).unwrap();
        let request = json!({"seq": "ab12", "changes": {
            "general.hour_24": true,
            "general.greeting_name": "Ana",
            "home.idle_off_hours": 2,
        }});
        std::fs::write(dir.path().join(REQUEST), request.to_string()).unwrap();
        let mut remote = Remote::default();
        let mut state = state();
        let got = remote.poll(Some(dir.path())).unwrap();
        assert_eq!(got.seq, "ab12");
        let (results, effects) = apply(&mut state, &got);
        assert_eq!(results["general.hour_24"], "ok");
        assert_eq!(results["general.greeting_name"], "ok");
        assert_eq!(results["home.idle_off_hours"], "ok");
        assert_eq!(effects, vec![Effect::Save]);
        assert!(state.preferences.hour_24);
        assert_eq!(state.preferences.greeting_name, "Ana");
        assert_eq!(state.preferences.idle_off_hours, 2);
        answer(Some(dir.path()), &got.seq, results);
        let done: Value =
            serde_json::from_slice(&std::fs::read(dir.path().join(DONE)).unwrap()).unwrap();
        assert_eq!(done["seq"], "ab12");
        assert_eq!(done["results"]["general.hour_24"], "ok");
        // The same request again (not yet removed) is not applied twice.
        remote.at = None;
        assert_eq!(remote.poll(Some(dir.path())), None);

        // One unknown id or bad value refuses the whole set.
        let bad = Request {
            seq: "cd34".into(),
            changes: [
                ("nope.nothing".to_owned(), json!(1)),
                ("home.idle_off_hours".to_owned(), json!(3)),
            ]
            .into(),
        };
        let (results, effects) = apply(&mut state, &bad);
        assert!(effects.is_empty());
        assert!(
            results["home.idle_off_hours"]
                .as_str()
                .unwrap()
                .contains("not a valid")
        );
        assert_eq!(results["nope.nothing"], results["home.idle_off_hours"]);
        assert_eq!(state.preferences.idle_off_hours, 2);
    }

    /// A folder of its own under the temporary folder, removed afterwards.
    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("splendid-settings-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
