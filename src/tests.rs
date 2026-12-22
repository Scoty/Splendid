use crate::{
    model::{App, Input, InputMode, Preferences, demo_inventory},
    platform::{normalize_apps, normalize_inputs},
    state::{Direction, Effect, Overlay, Page, State, Target},
    storage, view,
};
use serde_json::json;
use std::{collections::BTreeMap, path::PathBuf};

fn ready() -> State {
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    state
}

fn scene(state: &State) -> view::Scene {
    let assets = view::Assets {
        root: PathBuf::new(),
        version: "test".into(),
        metrics: Default::default(),
        catalog_metrics: Default::default(),
        active_heading: std::cell::Cell::new(crate::typography::HeadingFont::default()),
        active_text: std::cell::Cell::new(crate::typography::TextFont::default()),
        heading_pct: std::cell::Cell::new(state.preferences.heading_size_pct),
        text_pct: std::cell::Cell::new(state.preferences.text_size_pct),
        artwork: crate::app_artwork::Service::new(false),
    };
    let navigation = view::navigation_for(&assets, state.preferences.language, false);
    view::scene_with_pill(
        state,
        &assets,
        navigation.items[state.page_index()].x,
        navigation.items[state.page_index()].w,
        time::OffsetDateTime::UNIX_EPOCH,
    )
}

fn controls(state: &State) -> Vec<crate::state::Control> {
    scene(state).controls
}

/// Every line of text on screen.
fn texts(state: &State) -> Vec<String> {
    scene(state)
        .draw
        .iter()
        .filter_map(|d| match d {
            crate::renderer::Draw::Text(text, ..) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Opens Settings on the menu that holds a row, with that row focused, as the remote reaches it.
fn open_menu_row(state: &mut State, row: usize) {
    state.open(2);
    let section = crate::state::SECTION_ORDER
        .into_iter()
        .find(|&section| crate::settings_hub::ids(section).contains(&row))
        .expect("the row is in a section's menu");
    state.focus = Target::Sidebar(section);
    state.activate();
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Section);
    state.focus = Target::Setting(row);
}

#[test]
fn remote_routes_from_header_and_back_through_settings() {
    let mut state = ready();
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::App("netflix".into()));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::Nav(0));
    state.open(2);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(0));
    state.activate();
    // Home screen opens on its first row, the clock.
    assert_eq!(state.focus, Target::Setting(1));
    assert!(state.back().is_empty());
    assert_eq!(state.focus, Target::Sidebar(0));
    state.back();
    assert_eq!(state.focus, Target::Nav(2));
    state.back();
    assert_eq!(state.page, Page::Home);
    // Back on Home opens the apps in memory (GlassHouse); Back again closes it.
    assert_eq!(state.back(), vec![Effect::Running(None)]);
    assert!(state.back().is_empty());
    assert_eq!(state.focus, Target::Nav(0));
}

#[test]
fn hiding_restores_nearest_app_and_hidden_filter_can_restore_it() {
    let mut state = ready();
    state.open(1);
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.hidden.contains(&"netflix".into()));
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
    state.filter = 5;
    assert_eq!(state.apps().len(), 1);
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(1);
    state.activate();
    assert!(state.preferences.hidden.is_empty());
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert_eq!(state.filter, 0);
}

#[test]
fn reorder_persists_order_and_keeps_selected_identity() {
    let mut state = ready();
    state.focus = Target::App("netflix".into());
    state.hold();
    assert_eq!(
        state.direction(Direction::Right, &controls(&state)),
        vec![Effect::Save]
    );
    assert_eq!(
        &state.preferences.favorites(&state.inventory.apps)[..2],
        &["youtube.leanback.v4", "netflix"]
    );
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.back().is_empty());
    assert!(state.moving.is_none());
}

#[test]
fn keyboard_is_modal_and_back_preserves_then_clears_search() {
    let mut state = ready();
    state.open(1);
    state.focus = Target::Search;
    state.activate();
    assert!(
        controls(&state)
            .iter()
            .all(|c| matches!(c.target, Target::Key(_) | Target::CloseDialog))
    );
    state.text("netflix");
    state.delete();
    state.text("x");
    state.back();
    assert_eq!(state.query, "netflix");
    assert_eq!(state.focus, Target::Search);
    assert_eq!(state.apps().len(), 1);
    state.back();
    assert!(state.query.is_empty());
    assert_eq!(state.focus, Target::Nav(1));
    assert_eq!(state.page, Page::Apps);
}

#[test]
fn partial_refresh_preserves_valid_inputs_and_never_invents_tv_apps() {
    let mut state = ready();
    state.set_inventory(
        crate::model::Inventory::default(),
        Some("Inputs unavailable".into()),
    );
    assert!(state.inventory.apps.is_empty());
    assert_eq!(state.inventory.inputs.len(), 3);
    assert_eq!(state.first_content(), Target::Browse);
}

#[test]
fn inventory_filters_system_apps_duplicates_and_unsafe_identifiers() {
    let apps = normalize_apps(&json!([
        {"id":"netflix","title":" Netflix\n"}, {"id":"netflix","title":"Duplicate"},
        {"id":"bad;command","title":"Bad"}, {"id":"com.webos.app.hidden","title":"Internal"},
        {"id":"com.webos.app.livetv","visible":false,"title":"Live TV"},
        {"id":"com.luma.launcher.native","visible":true},
        {"id":"com.webos.app.hdmi1","visible":true},
        {"id":"hidden","visible":"false"}
    ]))
    .unwrap();
    assert_eq!(apps.len(), 2);
    assert_eq!(
        apps.iter().find(|a| a.id == "netflix").unwrap().title,
        "Netflix"
    );
    assert!(normalize_apps(&json!({"apps":[]})).is_err());
    let inputs = normalize_inputs(&json!([
        {"appId":"com.webos.app.hdmi1","id":"HDMI_1","port":1,"connected":true},
        {"appId":"com.webos.app.hdmi2","id":"HDMI_4"},
        {"appId":"com.webos.app.hdmi3"}, {"appId":"com.webos.app.hdmi3"},
        {"appId":"com.webos.app.hdmi4","label":"Console"}
    ]))
    .unwrap();
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[1].connected, None);
}

#[test]
fn inventory_visibility_cases_match_the_launcher_filters() {
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../tests/fixtures/app-visibility.json")).unwrap();
    let inventory: Vec<_> = cases.iter().map(|case| case["app"].clone()).collect();
    let actual: std::collections::BTreeSet<_> = normalize_apps(&json!(inventory))
        .unwrap()
        .into_iter()
        .map(|app| app.id)
        .collect();
    let expected: std::collections::BTreeSet<_> = cases
        .iter()
        .filter(|case| case["include"] == true)
        .map(|case| case["app"]["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn asset_loading_and_unknown_app_cards_do_not_require_collected_artwork() {
    let root =
        std::env::temp_dir().join(format!("splendid-assets-no-dumps-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("version.txt"), "test").unwrap();
    std::fs::write(root.join("font-metrics.json"), "{}").unwrap();
    for webos in [false, true] {
        let assets = view::Assets::load(root.clone(), webos).unwrap();
        let mut state = State::new(Preferences::default());
        state.set_inventory(
            crate::model::Inventory {
                apps: vec![App::new("com.example.regional", "Regional App")],
                inputs: vec![],
            },
            None,
        );
        state.open(1);
        let scene = view::scene_with_pill(
            &state,
            &assets,
            800.,
            100.,
            time::OffsetDateTime::UNIX_EPOCH,
        );
        assert!(scene.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::TintedImage(path, ..) if path.ends_with("ui-icons/generic.lvec"))));
        assert!(scene.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::Text(value, ..) if value == "Regional App")));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn auto_input_visibility_requires_a_positive_connection_report() {
    let mut preferences = Preferences::default();
    let mut input = Input {
        id: "com.webos.app.hdmi1".into(),
        title: "Console".into(),
        port: "HDMI 1".into(),
        connected: None,
        signal: None,
        cec: false,
    };
    assert!(!preferences.input_visible(&input));
    input.connected = Some(true);
    assert!(preferences.input_visible(&input));
    preferences
        .input_modes
        .insert(input.id.clone(), InputMode::Off);
    assert!(!preferences.input_visible(&input));
    preferences
        .input_modes
        .insert(input.id.clone(), InputMode::On);
    input.connected = Some(false);
    assert!(preferences.input_visible(&input));
}

#[test]
fn auto_keeps_a_sleeping_hdmi_cec_device_on_home() {
    let preferences = Preferences::default();
    // A Fire TV asleep: cable in, no picture.
    let mut input = Input {
        id: "com.webos.app.hdmi2".into(),
        title: "HDMI 2".into(),
        port: "HDMI 2".into(),
        connected: Some(true),
        signal: Some(false),
        cec: false,
    };
    assert!(!preferences.input_visible(&input));
    // It answers over HDMI-CEC, so switching to it wakes it.
    input.cec = true;
    assert!(preferences.input_visible(&input));
    // Cable out: gone, whatever the last CEC list said.
    input.connected = Some(false);
    assert!(!preferences.input_visible(&input));
    // Awake and sending a picture: shown with or without CEC.
    input.cec = false;
    input.connected = Some(true);
    input.signal = Some(true);
    assert!(preferences.input_visible(&input));
    // A C4 with its Fire TV Stick asleep on HDMI 3 (eim replies, trimmed): CEC still lists
    // it, powered off. HDMI 1 has a cable but no picture and no CEC device: hidden.
    let raw = serde_json::json!([
        {"id": "HDMI_1", "label": "HDMI 1", "port": 1, "connected": true,
         "appId": "com.webos.app.hdmi1", "hdmiPlugIn": true, "hdmiSignalExist": false,
         "subList": [], "subCount": 0},
        {"id": "HDMI_2", "label": "HDMI 2", "port": 2, "connected": true,
         "appId": "com.webos.app.hdmi2", "hdmiPlugIn": false, "hdmiSignalExist": false,
         "subList": [], "subCount": 0},
        {"id": "HDMI_3", "label": "Fire TV Stick", "port": 3, "connected": true,
         "appId": "com.webos.app.hdmi3", "hdmiPlugIn": true, "hdmiSignalExist": false,
         "subList": [{"id": "SIMPLINK", "portId": 3, "depth": 1, "osdName": "Fire TV Stick",
                      "cecpDevType": 4, "cecPower": "Off"}], "subCount": 1}
    ]);
    let signals = crate::platform::parse_signals(&serde_json::json!({"returnValue": true,
        "HDMI1": {"5v": "TRUE", "signal": "FALSE"}, "HDMI2": {"5v": "FALSE", "signal": "FALSE"},
        "HDMI3": {"5v": "TRUE", "signal": "FALSE"}, "HDMI4": {"5v": "FALSE", "signal": "FALSE"}}));
    let mut inputs = crate::platform::normalize_inputs(&raw).unwrap();
    crate::model::apply_signals(&mut inputs, &signals);
    let shown: Vec<&str> = inputs
        .iter()
        .filter(|i| preferences.input_visible(i))
        .map(|i| i.title.as_str())
        .collect();
    assert_eq!(shown, ["Fire TV Stick"]);
}

#[test]
fn preferences_round_trip_and_corrupt_data_is_not_silently_overwritten() {
    let directory =
        std::env::temp_dir().join(format!("splendid-native-test-{}", std::process::id()));
    let path = directory.join("preferences.json");
    let mut preferences = Preferences {
        favorites: Some(vec![]),
        background: "forest".into(),
        ..Preferences::default()
    };
    preferences
        .input_modes
        .insert("com.webos.app.hdmi1".into(), InputMode::Off);
    storage::save(&path, &preferences).unwrap();
    let loaded = storage::load(&path).unwrap();
    assert_eq!(loaded.favorites, Some(vec![]));
    assert_eq!(loaded.background, "forest");
    assert_eq!(loaded.input_modes["com.webos.app.hdmi1"], InputMode::Off);
    std::fs::write(&path, "broken").unwrap();
    assert!(storage::load(&path).is_err());
    // Starting never fails over it: defaults, a note, and the old file kept aside.
    let (recovered, note) = storage::load_or_recover(&path);
    assert!(note.is_some());
    assert_eq!(recovered.background, Preferences::default().background);
    assert_eq!(
        std::fs::read(path.with_extension("json.broken")).unwrap(),
        b"broken"
    );
    // A setting this build doesn't know the value of isn't used; the rest is.
    let mut saved = serde_json::to_value(&preferences).unwrap();
    saved["heading_font"] = json!("a-font-from-a-newer-build");
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(storage::load(&path).is_err());
    let (recovered, note) = storage::load_or_recover(&path);
    assert!(note.is_some());
    assert_eq!(recovered.background, "forest");
    assert_eq!(recovered.input_modes["com.webos.app.hdmi1"], InputMode::Off);
    assert_eq!(recovered.heading_font, Preferences::default().heading_font);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn settings_a_newer_build_saved_outlive_a_rollback() {
    use crate::typography::HeadingFont;
    let directory =
        std::env::temp_dir().join(format!("splendid-newer-settings-{}", std::process::id()));
    let path = directory.join("preferences.json");
    std::fs::create_dir_all(&directory).unwrap();
    // What a newer build saved: a setting this build doesn't have, a font and a background it
    // doesn't have, and a name.
    let mut saved = serde_json::to_value(Preferences {
        greeting_name: "Ana".into(),
        ..Preferences::default()
    })
    .unwrap();
    saved["a_setting_from_a_newer_build"] = json!({"on": true});
    saved["heading_font"] = json!("a-font-from-a-newer-build");
    saved["background"] = json!("a-background-from-a-newer-build");
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let file =
        || -> serde_json::Value { serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap() };

    // This build runs on its own defaults for them...
    let (mut preferences, note) = storage::load_or_recover(&path);
    assert!(note.unwrap().contains("keeps them"));
    assert_eq!(
        preferences.heading_font,
        Preferences::default().heading_font
    );
    assert_eq!(preferences.background, "dunes");
    assert_eq!(preferences.greeting_name, "Ana");
    // ...and saving a change of its own keeps them in the file for the newer build.
    preferences.show_seconds = !preferences.show_seconds;
    storage::save(&path, &preferences).unwrap();
    let after = file();
    assert_eq!(after["a_setting_from_a_newer_build"], json!({"on": true}));
    assert_eq!(after["heading_font"], json!("a-font-from-a-newer-build"));
    assert_eq!(
        after["background"],
        json!("a-background-from-a-newer-build")
    );
    assert_eq!(after["greeting_name"], json!("Ana"));
    assert_eq!(after["show_seconds"], json!(preferences.show_seconds));
    let (again, _) = storage::load_or_recover(&path);
    assert_eq!(again.show_seconds, preferences.show_seconds);

    // A setting chosen here replaces the newer build's.
    assert_ne!(Preferences::default().heading_font, HeadingFont::Inter);
    preferences.heading_font = HeadingFont::Inter;
    preferences.background = "forest".into();
    storage::save(&path, &preferences).unwrap();
    let after = file();
    assert_eq!(
        after["heading_font"],
        serde_json::to_value(HeadingFont::Inter).unwrap()
    );
    assert_eq!(after["background"], json!("forest"));
    assert_eq!(after["a_setting_from_a_newer_build"], json!({"on": true}));

    // A file this build reads whole keeps the newer build's settings too, with no note.
    let (current, note) = storage::load_or_recover(&path);
    assert!(note.is_none());
    storage::save(&path, &current).unwrap();
    assert_eq!(file()["a_setting_from_a_newer_build"], json!({"on": true}));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn home_clip_extends_to_screen_bottom_without_changing_other_pages() {
    let mut state = ready();
    for (page, expected_bottom, expected_left, expected_width) in [
        (Page::Home, 1080., 0., 1920.),
        (Page::Apps, 1080., 64., 1792.),
        (Page::Settings, 994.4, 0., 1920.),
    ] {
        state.page = page;
        assert_eq!(state.main_bottom(), expected_bottom);
        let clip = scene(&state)
            .draw
            .into_iter()
            .find_map(|draw| match draw {
                crate::renderer::Draw::Clip(Some(rect)) => Some(rect),
                _ => None,
            })
            .expect("page content clip");
        assert_eq!(clip.x, expected_left);
        assert_eq!(clip.y, if page == Page::Settings { 0. } else { 108.8 });
        assert_eq!(clip.w, expected_width);
        assert!((clip.y + clip.h - expected_bottom).abs() < 0.01);
        let inset = if page == Page::Settings { 12. } else { 64. };
        assert_eq!(state.focus_bottom(), expected_bottom - inset);
    }
    state.page = Page::Home;
    state.moving = Some("test".to_string());
    assert_eq!(state.main_bottom(), 994.4);
}

#[test]
fn favorites_scroll_uses_physical_edges_and_card_aligned_focus() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.page = Page::Home;
    state.preferences.favorites = Some(
        state
            .inventory
            .apps
            .iter()
            .take(8)
            .map(|app| app.id.clone())
            .collect(),
    );
    let target_id = state.apps()[1].id.clone();
    state.focus(Target::App(target_id.clone()), &controls(&state));
    let card = controls(&state)
        .into_iter()
        .find(|control| control.target == Target::App(target_id.clone()))
        .expect("focused favorite card");
    assert!(
        (card.rect.x - (crate::state::HOME_STRIP_LEFT + crate::state::HOME_TILE_PITCH)).abs()
            < 0.01
    );
    assert_eq!(state.home_scroll_goal, 0.);
    assert!(
        (state.home_scroll / crate::state::HOME_TILE_PITCH)
            .fract()
            .abs()
            < 0.01
    );

    state.home_scroll = 0.;
    state.home_scroll_goal = 0.;
    state.scroll_favorites(crate::state::HOME_TILE_PITCH * 0.6);
    state.tick();
    let expected_scroll = state.home_scroll_max().min(crate::state::HOME_TILE_PITCH);
    assert!((state.home_scroll - expected_scroll).abs() < 0.01);

    let scene = scene(&state);
    let clip = scene
        .draw
        .iter()
        .find_map(|draw| match draw {
            crate::renderer::Draw::Clip(Some(rect)) => Some(*rect),
            _ => None,
        })
        .expect("vertical body clip");
    assert_eq!(clip.x, crate::state::HOME_VIEWPORT_LEFT);
    assert_eq!(
        clip.w,
        crate::state::HOME_VIEWPORT_RIGHT - crate::state::HOME_VIEWPORT_LEFT
    );
    let first = scene
        .controls
        .iter()
        .find(|control| control.target == Target::App(state.apps()[0].id.clone()))
        .expect("first favorite control");
    if state.home_scroll > 0. {
        assert!(first.rect.x < crate::state::HOME_VIEWPORT_LEFT);
        assert!(first.rect.x + first.rect.w > crate::state::HOME_VIEWPORT_LEFT);
    } else {
        assert_eq!(first.rect.x, crate::state::HOME_STRIP_LEFT);
    }
}

#[test]
fn favorites_remote_focus_scrolls_only_at_physical_edges() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.page = Page::Home;
    state.preferences.favorites = Some(
        state
            .inventory
            .apps
            .iter()
            .take(8)
            .map(|app| app.id.clone())
            .collect(),
    );
    let ids: Vec<_> = state.apps().iter().map(|app| app.id.clone()).collect();
    state.focus(Target::App(ids[0].clone()), &controls(&state));

    for id in &ids[1..=5] {
        state.direction(Direction::Right, &controls(&state));
        assert_eq!(state.focus, Target::App(id.clone()));
        assert_eq!(state.home_scroll_goal, 0.);
    }

    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::App(ids[6].clone()));
    assert!(
        (state.home_scroll_goal - crate::state::HOME_TILE_PITCH).abs() < 0.01,
        "edge focus should advance by one card pitch"
    );
    assert!((state.home_scroll - state.home_scroll_goal).abs() < 0.01);

    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::App(ids[5].clone()));
    assert!(
        (state.home_scroll_goal - crate::state::HOME_TILE_PITCH).abs() < 0.01,
        "moving back inside the visible row must not undo the scroll"
    );
}

#[test]
fn home_inputs_are_header_circles_left_of_settings() {
    let mut state = ready();
    for input in &state.inventory.inputs {
        state
            .preferences
            .input_modes
            .insert(input.id.clone(), InputMode::On);
    }
    let home = controls(&state);
    let settings = home
        .iter()
        .find(|c| c.target == Target::TvSettings)
        .expect("TV settings circle");
    let circles: Vec<_> = home
        .iter()
        .filter(|c| matches!(c.target, Target::Input(_)))
        .collect();
    assert!(!circles.is_empty());
    for circle in circles {
        assert_eq!(circle.rect.h, 68.);
        assert_eq!(circle.rect.y, settings.rect.y);
        assert!(circle.rect.x < settings.rect.x);
    }
}
#[test]
fn home_inputs_read_hdmi_1_2_3_from_left_to_right() {
    let mut state = ready();
    // eim may list the ports in any order.
    let mut inventory = demo_inventory();
    inventory.inputs = normalize_inputs(&json!([
        {"appId": "com.webos.app.hdmi3", "id": "HDMI_3", "port": 3, "label": "HDMI 3"},
        {"appId": "com.webos.app.hdmi1", "id": "HDMI_1", "port": 1, "label": "HDMI 1"},
        {"appId": "com.webos.app.hdmi4", "id": "HDMI_4", "port": 4, "label": "HDMI 4"},
        {"appId": "com.webos.app.hdmi2", "id": "HDMI_2", "port": 2, "label": "HDMI 2"},
    ]))
    .unwrap();
    let ports: Vec<_> = inventory.inputs.iter().map(|i| i.port.as_str()).collect();
    assert_eq!(ports, ["HDMI 1", "HDMI 2", "HDMI 3", "HDMI 4"]);
    state.set_inventory(inventory, None);
    // HDMI 3 hidden: the others close up in order.
    for (id, mode) in [
        ("com.webos.app.hdmi1", InputMode::On),
        ("com.webos.app.hdmi2", InputMode::On),
        ("com.webos.app.hdmi3", InputMode::Off),
        ("com.webos.app.hdmi4", InputMode::On),
    ] {
        state.preferences.input_modes.insert(id.into(), mode);
    }
    let mut circles: Vec<_> = controls(&state)
        .into_iter()
        .filter(|c| matches!(c.target, Target::Input(_) | Target::TvSettings))
        .collect();
    circles.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
    let order: Vec<_> = circles.iter().map(|c| c.target.clone()).collect();
    assert_eq!(
        order,
        [
            Target::Input("com.webos.app.hdmi1".into()),
            Target::Input("com.webos.app.hdmi2".into()),
            Target::Input("com.webos.app.hdmi4".into()),
            Target::TvSettings,
        ]
    );
}

#[test]
fn tv_boxes_have_their_own_input_icon() {
    // The icon Home draws for an input the TV names `title`, renamed to `custom` if given.
    let icon = |title: &str, custom: Option<&str>| {
        let mut state = ready();
        // A TV that never saw a device named on HDMI 1.
        state.preferences.seen_input_names.clear();
        let id = "com.webos.app.hdmi1";
        let mut inventory = demo_inventory();
        inventory.inputs = vec![Input {
            id: id.into(),
            title: title.into(),
            port: "HDMI 1".into(),
            connected: Some(true),
            signal: None,
            cec: true,
        }];
        state.set_inventory(inventory, None);
        state
            .preferences
            .input_modes
            .insert(id.into(), InputMode::On);
        if let Some(name) = custom {
            state.preferences.set_input_name(id, name);
        }
        scene(&state)
            .draw
            .iter()
            .find_map(|draw| match draw {
                crate::renderer::Draw::TintedImage(path, ..) => path
                    .split("ui-icons/input-")
                    .nth(1)?
                    .strip_suffix(".lvec")
                    .map(str::to_owned),
                _ => None,
            })
            .expect("an input icon")
    };
    for title in [
        "Sky Q",
        "TV Box",
        "Humax",
        "TiVo",
        "Android TV",
        "Set-top box",
        "STB",
    ] {
        assert_eq!(icon(title, None), "set-top-box", "{title}");
    }
    assert_eq!(icon("HDMI 1", Some("Cable box")), "set-top-box");
    // The other kinds keep theirs; an unknown device keeps the HDMI icon.
    assert_eq!(icon("Fire TV Stick", None), "streamer");
    assert_eq!(icon("Xbox Series X", None), "console");
    assert_eq!(icon("Apple TV", None), "apple-tv");
    assert_eq!(icon("HDMI 1", None), "hdmi");
}

#[test]
fn gallery_and_grid_navigation_scroll_to_keep_focus_visible() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(1);
    state.activate();
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::WallpaperPhotos
    );
    // Dunes, the default photo, is the fourth.
    assert_eq!(state.focus, Target::Background(3));
    for _ in 0..5 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::Background(8));
    // The last photo is below the panel's fold: the list scrolls to it.
    state.reveal_focus(&controls(&state));
    assert!(state.scroll_goal > 0.);
    state.back();
    assert_eq!(state.focus, Target::WallpaperMenu(1));
    state.back();
    assert_eq!(state.focus, Target::Sidebar(1));
    state.open(1);
    let last = state.apps().last().unwrap().id.clone();
    state.focus(Target::App(last), &controls(&state));
    assert!(state.scroll_goal > 0.);
}

#[test]
fn cancelling_options_preserves_identity_and_does_not_save() {
    let mut state = ready();
    state.focus = Target::App("netflix".into());
    state.options();
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    state.focus = Target::CloseDialog;
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.overlay.is_none());
}

#[test]
fn pointer_focus_does_not_scroll_the_clicked_control() {
    let mut state = ready();
    state.open(1);
    state.scroll = 150.;
    state.pointer_focus(Target::App("netflix".into()));
    assert_eq!(state.scroll, 150.);
    state.focus(Target::Nav(1), &controls(&state));
    assert_eq!(state.scroll_goal, 0.);
    assert_eq!(state.scroll, 150.);
    state.tick();
    assert!(state.scroll < 150.);
}

#[test]
fn photo_list_moves_by_row_and_left_goes_back() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(1);
    state.activate();
    state.focus = Target::Background(2);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Background(3));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::Background(2));
    // A list, not a grid: Right chooses, like OK; Left and Up from the top reach Back.
    assert_eq!(
        state.direction(Direction::Right, &controls(&state)),
        vec![Effect::Save]
    );
    assert_eq!(state.focus, Target::Background(2));
    assert_eq!(state.preferences.background, "prism");
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::SettingsBack);
    state.focus = Target::Background(0);
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::SettingsBack);
    state.back();
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Section);
    assert_eq!(state.focus, Target::WallpaperMenu(1));
}

#[test]
fn wallpaper_plays_its_videos_full_screen_from_its_own_page() {
    use crate::state::FULL_SCREEN_VIDEOS_ROW;
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    // Under Play Next Clip, inside the panel; no longer a row of System.
    state.focus = Target::VideoNext;
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(FULL_SCREEN_VIDEOS_ROW));
    let row = controls(&state)
        .into_iter()
        .find(|c| c.target == state.focus)
        .unwrap();
    assert!(row.rect.y + row.rect.h <= 184. + 732. - 32.);
    assert_eq!(
        state.activate(),
        vec![Effect::Launch("uk.scoty.splendid.aerials".into())]
    );
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::VideoNext);
    assert!(
        !crate::settings_hub::ids(crate::state::SYSTEM_SECTION).contains(&FULL_SCREEN_VIDEOS_ROW)
    );
}

#[test]
fn wallpaper_menu_reaches_the_photo_list_from_the_remote() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    assert_eq!(state.focus, Target::WallpaperMenu(0));
    // Down from Type lands on Photo, then Videos: every row is on screen and reachable.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::WallpaperMenu(1));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::WallpaperMenu(2));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::WallpaperMenu(1));
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::WallpaperPhotos);
    let rendered = scene(&state);
    for (i, _) in crate::model::BACKGROUNDS.iter().enumerate() {
        assert!(
            rendered
                .controls
                .iter()
                .any(|c| c.target == Target::Background(i)),
            "photo {i} has a row"
        );
    }
}

#[test]
fn choosing_a_photo_makes_it_the_wallpaper_even_from_video() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.preferences.background = "video".into();
    state.photo_background_backup = "yosemite".into();
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(1);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::WallpaperPhotos);
    // It opens on the photo Type › Photo would use.
    let yosemite = crate::model::BACKGROUNDS
        .iter()
        .position(|(id, _)| *id == "yosemite")
        .unwrap();
    assert_eq!(state.focus, Target::Background(yosemite));
    let forest = crate::model::BACKGROUNDS
        .iter()
        .position(|(id, _)| *id == "forest")
        .unwrap();
    state.focus = Target::Background(forest);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.background, "forest");
    assert_eq!(state.effective_background(), "forest");
    // OK keeps the page open on the chosen photo, ticked.
    assert_eq!(state.settings_level, SettingsLevel::WallpaperPhotos);
    assert_eq!(state.photo_choice(), forest);
    // Type › Video and back to Photo keeps the chosen photo.
    state.back();
    state.focus = Target::WallpaperMenu(0);
    state.activate();
    state.focus = Target::WallpaperTab(1);
    state.activate();
    assert_eq!(state.preferences.background, "video");
    assert_eq!(state.photo_choice(), forest);
    state.focus = Target::WallpaperMenu(0);
    state.activate();
    state.focus = Target::WallpaperTab(0);
    state.activate();
    assert_eq!(state.preferences.background, "forest");
}

#[test]
fn picking_a_clip_turns_a_photo_wallpaper_into_that_video() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.preferences.background = "forest".into();
    let clip = crate::video_catalog::groups(0)[0].2[1];
    let id = crate::video_catalog::all()[clip].id.clone();
    let shows = |state: &State, hint: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(t, ..) if t == hint))
    };
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    assert!(shows(&state, "Home shows a photo now."));
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    state.focus = Target::VideoGroup(0);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::WallpaperCategory(0));
    assert!(shows(&state, "OK plays a clip as your wallpaper."));
    // A clip taken out of the rotation before plays all the same, and is back in it.
    state.preferences.video_excluded.insert(id.clone());
    state.focus = Target::VideoPick(clip);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.effective_background(), "video");
    assert_eq!(state.preferences.video_index, clip);
    assert!(!state.preferences.video_excluded.contains(&id));
    // From then on OK chooses which clips play, as the page says.
    assert!(shows(
        &state,
        "OK adds or removes a clip. Hold OK plays it now."
    ));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.video_excluded.contains(&id));
    assert_eq!(state.effective_background(), "video");
    // Type › Photo goes back to the photo there was.
    state.focus = Target::WallpaperTab(0);
    state.activate();
    assert_eq!(state.effective_background(), "forest");
}

#[test]
fn play_next_clip_starts_the_videos_over_a_photo() {
    let mut state = ready();
    state.preferences.background = "forest".into();
    let before = state.preferences.video_index;
    state.open(2);
    state.section = 1;
    state.settings_level = crate::state::SettingsLevel::Section;
    state.focus = Target::VideoNext;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.effective_background(), "video");
    assert_ne!(state.preferences.video_index, before);
    assert!(state.notice.is_none());
}

#[test]
fn choosing_video_says_when_video_wallpapers_are_off() {
    let mut state = ready();
    let video = crate::addons::Addon::VideoWallpaper.id();
    state.preferences.addons.insert(video.into(), false);
    state.open(2);
    state.focus = Target::WallpaperTab(1);
    state.activate();
    assert_ne!(state.effective_background(), "video");
    assert_eq!(
        state.notice.as_ref().map(|(text, _)| text.as_str()),
        Some("Video wallpapers are off in Settings › System › Add-ons")
    );
}

#[test]
fn photo_preview_follows_focus() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open(2);
    state.section = 1;
    state.settings_level = SettingsLevel::WallpaperPhotos;
    let preview = |state: &State| {
        let rendered = scene(state);
        rendered.draw[rendered.settings_sidebar_range.clone()]
            .iter()
            .find_map(|draw| match draw {
                crate::renderer::Draw::Image(path, ..) => Some(path.clone()),
                _ => None,
            })
            .unwrap()
    };
    state.focus = Target::Background(0);
    assert!(preview(&state).ends_with("thumbnails/slate.jpg"));
    state.focus = Target::Background(8);
    assert!(preview(&state).ends_with("thumbnails/northern-lights.jpg"));
    // On the Wallpaper menu, the Photo row shows the chosen photo.
    state.settings_level = SettingsLevel::Section;
    state.preferences.background = "summit".into();
    state.focus = Target::WallpaperMenu(1);
    assert!(preview(&state).ends_with("thumbnails/summit.jpg"));
}

#[test]
fn reordering_skips_hidden_and_unavailable_favorite_slots() {
    let mut state = ready();
    state.preferences.favorites = Some(vec![
        "netflix".into(),
        "missing".into(),
        "youtube.leanback.v4".into(),
        "amazon".into(),
    ]);
    state.preferences.hidden.push("youtube.leanback.v4".into());
    state.focus = Target::App("netflix".into());
    state.hold();
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(
        state.preferences.favorites.unwrap(),
        vec!["amazon", "missing", "youtube.leanback.v4", "netflix"]
    );
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn focused_navigation_tabs_switch_pages_immediately() {
    let mut state = ready();
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, Target::Nav(1));
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.focus, Target::Nav(2));
}

#[test]
fn greeting_subpage_opens_the_keyboard_and_back_restores_its_parent() {
    let mut state = ready();
    open_menu_row(&mut state, 6);
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::Greeting));
    assert_eq!(state.focus, Target::GreetingStyle);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::GreetingName);
    assert!(!state.text_input_active());
    assert!(state.activate().is_empty());
    assert!(state.text_input_active());
    state.text("Ana");
    assert_eq!(state.editing_text(), "Ana");
    assert!(state.preferences.greeting_name.is_empty());
    assert_eq!(state.finish_text_input(), vec![Effect::Save]);
    assert_eq!(state.focus, Target::GreetingName);
    assert!(state.finish_text_input().is_empty());
    assert_eq!(
        crate::i18n::Language::En.greeting(9, &state.preferences.greeting_name),
        "Good morning, Ana."
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::Greeting));
    assert!(state.back().is_empty());
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::Setting(6));
}

#[test]
fn greeting_name_replacement_commits_on_every_keyboard_completion_route() {
    for route in 0..3 {
        let mut state = ready();
        state.preferences.greeting_name = "Ana".into();
        open_menu_row(&mut state, 6);
        state.activate();
        state.direction(Direction::Down, &controls(&state));
        state.activate();
        assert!(state.editing_text().is_empty());
        state.text("  BobX ");
        state.delete_surrounding_text(-3, 3);
        assert_eq!(state.editing_text(), "  Bo");
        state.text("b  ");
        assert_eq!(state.preferences.greeting_name, "Ana");
        let effects = match route {
            0 => {
                state.overlay = Some(Overlay::SystemKeyboard);
                state.finish_text_input()
            }
            1 => state.back(),
            _ => {
                state.focus = Target::Key(crate::state::KEYS.len() - 1);
                state.activate()
            }
        };
        assert_eq!(effects, vec![Effect::Save]);
        assert_eq!(state.preferences.greeting_name, "Bob");
        assert_eq!(state.focus, Target::GreetingName);
        assert!(state.finish_text_input().is_empty());
        state.activate();
        state.text("   ");
        assert!(state.back().is_empty());
        assert_eq!(state.preferences.greeting_name, "Bob");
    }
}

#[test]
fn remote_can_clear_a_saved_greeting_name_without_moving_the_controls() {
    let mut state = ready();
    state.preferences.greeting_name = "Ana".into();
    open_menu_row(&mut state, 6);
    state.activate();
    state.direction(Direction::Down, &controls(&state));
    let before: Vec<_> = controls(&state)
        .iter()
        .map(|c| (c.target.clone(), c.rect.y))
        .collect();
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::GreetingNameClear);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.greeting_name.is_empty());
    assert_eq!(state.focus, Target::GreetingName);
    let after: Vec<_> = controls(&state)
        .iter()
        .map(|c| (c.target.clone(), c.rect.y))
        .collect();
    assert_eq!(
        before.iter().map(|(target, _)| target).collect::<Vec<_>>(),
        after.iter().map(|(target, _)| target).collect::<Vec<_>>()
    );
    assert!(
        before
            .iter()
            .zip(after.iter())
            .all(|(a, b)| (a.1 - b.1).abs() < 1.)
    );
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Setting(6));
    assert!(state.subpage.is_none());
}

#[test]
fn app_name_settings_use_independent_defaults_including_with_legacy_preferences() {
    let old: Preferences = serde_json::from_value(json!({"show_names": true})).unwrap();
    assert!(!old.show_home_names);
    assert!(old.show_app_names);
    let mut state = ready();
    assert!(!state.preferences.show_home_names);
    assert!(state.preferences.show_app_names);
    open_menu_row(&mut state, 0);
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::AppNames));
    assert_eq!(state.focus, Target::AppNamesHome);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.show_home_names);
    assert!(state.preferences.show_app_names);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::AppNamesApps);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.show_home_names);
    assert!(!state.preferences.show_app_names);
    assert_eq!(state.subpage, Some(crate::state::Subpage::AppNames));
    let restored: Preferences =
        serde_json::from_value(serde_json::to_value(&state.preferences).unwrap()).unwrap();
    assert!(restored.show_home_names);
    assert!(!restored.show_app_names);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Setting(0));
    assert!(state.subpage.is_none());
}

#[test]
fn home_and_apps_render_only_their_own_caption_preference() {
    let mut state = ready();
    for (home, apps) in [(false, true), (true, false), (true, true), (false, false)] {
        state.preferences.show_home_names = home;
        state.preferences.show_app_names = apps;
        for (page, expected) in [(0, home), (1, apps)] {
            state.open(page);
            let scene = scene(&state);
            let caption = scene.draw.iter().any(
                |draw| matches!(draw, crate::renderer::Draw::Text(value, ..) if value == "Netflix"),
            );
            assert_eq!(caption, expected, "Home={home}, Apps={apps}, page={page}");
            let card = scene
                .controls
                .iter()
                .find(|c| c.target == Target::App("netflix".into()))
                .unwrap();
            assert_eq!(
                card.rect.h > 154.4,
                expected,
                "Hidden captions must not reserve space"
            );
        }
    }
}

#[test]
fn input_name_actions_only_highlight_the_focused_row_and_keep_the_saved_mode() {
    let mut state = ready();
    legacy_look(&mut state.preferences);
    state.preferences.reduced_motion = true;
    state
        .preferences
        .set_input_name("com.webos.app.hdmi1", "Console");
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    state.focus = Target::InputMode("com.webos.app.hdmi1".into());
    state.activate();
    for target in [Target::InputRename, Target::InputNameReset] {
        state.pointer_focus(target.clone());
        let screen = scene(&state);
        assert!(screen.controls.iter().any(|c| c.target == target));
        assert!(screen.draw.iter().any(|d| matches!(d,
            crate::renderer::Draw::Shape(_, 16., 0., rgba) if rgba[3] > 0.99)));
        assert_eq!(
            state
                .preferences
                .input_modes
                .get("com.webos.app.hdmi1")
                .copied()
                .unwrap_or_default(),
            InputMode::Auto
        );
        assert!(screen.draw.iter().any(|d| matches!(d,
            crate::renderer::Draw::Text(value, ..) if value == "Clear name")));
    }
}

#[test]
fn clock_choices_only_highlight_focus_while_preserving_saved_checkmarks() {
    let mut state = ready();
    legacy_look(&mut state.preferences);
    state.preferences.reduced_motion = true;
    state.preferences.show_seconds = true;
    state.open(2);
    state.focus = Target::Sidebar(0);
    state.activate();
    state.focus = Target::Setting(1);
    state.activate();
    state.focus = Target::ClockTimeFormat;
    state.activate();
    for index in 0..2 {
        state.pointer_focus(Target::Choice(index));
        let screen = scene(&state);
        assert!(
            screen
                .controls
                .iter()
                .any(|c| c.target == Target::Choice(index))
        );
        assert!(screen.draw.iter().any(|d| matches!(d,
            crate::renderer::Draw::Shape(_, 16., 0., rgba) if rgba[3] > 0.99)));
        assert!(state.preferences.show_seconds);
    }
}

#[test]
fn clock_format_subpage_saves_and_restores_its_parent_row() {
    let mut state = ready();
    state.preferences.hour_24 = false;
    state.preferences.show_seconds = false;
    open_menu_row(&mut state, 1);
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::ClockFormat));
    assert_eq!(state.focus, Target::Choice(0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.hour_24);
    assert!(!state.preferences.show_seconds);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    state.direction(Direction::Left, &controls(&state));
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::Setting(1));
    state.activate();
    state.activate();
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    state.back();
    assert_eq!(state.focus, Target::Setting(1));
    assert!(state.subpage.is_none());
}

#[test]
fn time_format_selects_seconds_without_changing_the_hour_format() {
    let mut state = ready();
    state.preferences.hour_24 = true;
    state.preferences.show_seconds = false;
    open_menu_row(&mut state, 1);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert!(!state.preferences.show_seconds);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(crate::state::Subpage::TimeFormat));
    assert_eq!(state.focus, Target::Choice(0));
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::Choice(2))
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Choice(1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.show_seconds);
    assert!(state.preferences.hour_24);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.activate();
    assert_eq!(state.focus, Target::Choice(1));
    state.back();
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.activate();
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.show_seconds);
    assert!(state.preferences.hour_24);
    state.back();
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::Setting(1));
}

#[test]
fn system_category_owns_refresh_and_quit_and_restores_sidebar_focus() {
    let mut state = ready();
    state.open(2);
    assert!(
        !controls(&state)
            .iter()
            .any(|c| matches!(c.target, Target::Setting(3 | 5)))
    );
    assert!(
        controls(&state)
            .iter()
            .any(|c| c.target == Target::Sidebar(crate::state::SYSTEM_SECTION))
    );
    // System closes Settings' list.
    let order = crate::state::SECTION_ORDER;
    state.focus = Target::Sidebar(order[order.len() - 2]);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    assert_eq!(state.section, crate::state::SYSTEM_SECTION);
    state.direction(Direction::Right, &controls(&state));
    // Language, Add-ons, Splendid as Home, Apps, TV status; then, under ADVANCED, what is
    // rarely needed.
    assert_eq!(state.focus, Target::Setting(4));
    for target in [
        11,
        12,
        crate::state::APPS_ROW,
        crate::state::TV_STATUS_ROW,
        3,
    ] {
        state.direction(Direction::Down, &controls(&state));
        assert_eq!(state.focus, Target::Setting(target));
    }
    assert!(texts(&state).iter().any(|t| t == "ADVANCED"));
    assert_eq!(state.activate(), vec![Effect::Reload]);
    for target in [
        crate::state::SERVICE_MENU_ROW,
        crate::state::RUN_SETUP_ROW,
        5,
    ] {
        state.direction(Direction::Down, &controls(&state));
        assert_eq!(state.focus, Target::Setting(target));
    }
    assert_eq!(state.activate(), vec![Effect::Quit]);
    state.back();
    assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(0));
    assert_eq!(state.section, 0);
}

#[test]
fn input_visibility_has_explicit_choices_and_returns_to_the_same_input() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::INPUTS_SECTION;
    let id = "com.webos.app.hdmi1".to_string();
    state.focus = Target::InputMode(id.clone());
    state.activate();
    assert_eq!(state.focus, Target::Choice(2));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.input_modes[&id], InputMode::Off);
    assert_eq!(state.focus, Target::InputMode(id.clone()));
    assert!(!state.preferences.input_visible(&state.inventory.inputs[0]));
    state.activate();
    state.back();
    assert_eq!(state.focus, Target::InputMode(id));
    assert!(state.subpage.is_none());
}

#[test]
fn background_entry_restores_the_applied_background() {
    let mut state = ready();
    state.open(2);
    state.preferences.background = "forest".into();
    state.focus = Target::Sidebar(1);
    state.activate();
    assert_eq!(state.focus, Target::WallpaperMenu(0));
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Section);
    state.activate();
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::WallpaperType
    );
    state.back();
    assert_eq!(state.focus, Target::WallpaperMenu(0));
    state.back();
    assert_eq!(state.focus, Target::Sidebar(1));
    assert_eq!(state.preferences.background, "forest");
}

#[test]
fn categories_and_search_have_clear_actions_and_conditional_hidden_control() {
    let mut state = ready();
    state.open(1);
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::Filter(5))
    );
    state.focus = Target::Search;
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Filter(4));
    state.preferences.hidden.push("netflix".into());
    state.focus = Target::Search;
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Filter(5));
    state.activate();
    assert_eq!(state.apps().len(), 1);
    state.query = "YouTube".into();
    state.focus = Target::ClearSearch;
    state.activate();
    assert!(state.query.is_empty());
    assert_eq!(state.focus, Target::Search);
}

#[test]
fn a_notice_does_not_escape_modal_focus_and_closing_restores_the_app() {
    let mut state = ready();
    state.open(1);
    state.notify("Saved");
    state.focus = Target::App("netflix".into());
    state.options();
    assert!(
        controls(&state)
            .iter()
            .all(|c| matches!(c.target, Target::Option(_) | Target::CloseDialog))
    );
    state.focus = Target::Option(2);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Option(2));
    state.back();
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn remote_toolbar_focus_normalizes_scroll_but_hover_does_not() {
    let mut state = ready();
    state.open(1);
    state.scroll = 100.;
    state.pointer_focus(Target::Filter(1));
    assert_eq!(state.scroll, 100.);
    state.focus(Target::Filter(2), &controls(&state));
    assert_eq!(state.scroll_goal, 0.);
    state.tick();
    assert!(state.scroll <= 100.);
}

#[test]
fn long_captions_expand_rows_without_overlapping_the_next_row() {
    let mut state = ready();
    state.open(1);
    state.inventory.apps.iter_mut().find(|app| app.id == "netflix").unwrap().title = "A very long installed application title that needs more than two lines to remain fully readable".into();
    let targets = controls(&state);
    let title = targets
        .iter()
        .find(|c| c.target == Target::App("netflix".into()))
        .unwrap();
    let next_id = state.apps()[6].id.clone();
    let next = targets
        .iter()
        .find(|c| c.target == Target::App(next_id.clone()))
        .unwrap();
    assert!(title.rect.h > 240.);
    assert!(next.rect.y > title.rect.y + title.rect.h);
}

#[test]
fn reduced_motion_disables_panel_wallpaper_and_notification_animation() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    open_menu_row(&mut state, 1);
    // Opening the menu ends on the next frame.
    state.tick();
    assert!(!state.animating());
    state.activate();
    assert!(!state.animating());
    state.back();
    state.focus = Target::Background(6);
    state.activate();
    state.notify("Saved");
    assert!(!state.animating());
}

#[test]
fn pinning_a_hidden_app_restores_it_and_leaves_hidden_when_empty() {
    let mut state = ready();
    state.open(1);
    state.filter = 5;
    state.preferences.hidden.push("org.jellyfin.webos".into());
    state.focus = Target::App("org.jellyfin.webos".into());
    state.options();
    state.activate();
    assert!(state.preferences.hidden.is_empty());
    assert_eq!(state.filter, 0);
    assert!(
        state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&"org.jellyfin.webos".into())
    );
    assert_eq!(state.focus, Target::App("org.jellyfin.webos".into()));
}

#[test]
fn weather_location_keyboard_back_and_sidebar_routes_restore_focus() {
    let mut state = ready();
    // Widgets opens from Home screen; Weather is its fourth row.
    open_menu_row(&mut state, crate::state::WIDGETS_ROW);
    state.activate();
    assert_eq!(state.focus, Target::WidgetRow(0));
    for _ in 0..3 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::WidgetRow(3));
    state.activate();
    assert_eq!(state.focus, Target::WeatherToggle);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::WeatherLocation);
    state.activate();
    assert_eq!(state.focus, Target::WeatherQuery);
    state.activate();
    state.text("Vienna");
    state.back();
    assert_eq!(state.focus, Target::WeatherSearch);
    assert_eq!(state.weather.query, "Vienna");
    assert_eq!(state.subpage, Some(crate::state::Subpage::WeatherLocation));
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::WeatherLocation);
    assert!(state.subpage.is_none());
}

#[test]
fn weather_units_save_without_replacing_celsius_cache_and_hide_keeps_city() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::WEATHER_SECTION;
    let place = crate::weather::Location {
        name: "Vienna".into(),
        region: "Vienna".into(),
        country: "Austria".into(),
        latitude: 48.2085,
        longitude: 16.3721,
    };
    state.preferences.weather_location = Some(place.clone());
    state.weather.cache = Some(crate::weather::Cache {
        key: place.key(),
        updated_at: 1000,
        reading: crate::weather::Reading {
            temperature: 14.2,
            code: 2,
            is_day: true,
            wind_speed: 0.,
            temperature_3h_ago: None,
            hours: [None; 5],
        },
    });
    state.focus = Target::WeatherTemperature;
    state.activate();
    assert_eq!(state.focus, Target::Choice(0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.temperature_unit,
        crate::weather::Unit::Fahrenheit
    );
    assert_eq!(
        state.weather.cache.as_ref().unwrap().reading.temperature,
        14.2
    );
    assert_eq!(state.focus, Target::WeatherTemperature);
    state.focus = Target::WeatherToggle;
    state.activate();
    assert!(!state.preferences.show_weather);
    assert_eq!(state.preferences.weather_location, Some(place));
}

#[test]
fn removing_weather_location_clears_cache_and_cancels_pending_results() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::WEATHER_SECTION;
    state.focus = Target::WeatherLocation;
    state.activate();
    state.focus = Target::WeatherClear;
    let effects = state.activate();
    assert_eq!(
        effects,
        vec![
            Effect::Save,
            Effect::Weather(crate::weather::Command::ClearCache)
        ]
    );
    assert!(state.weather.cache.is_none());
    assert!(state.preferences.weather_location.is_none());
    assert_eq!(state.focus, Target::WeatherSearch);
}

#[test]
fn language_selection_restores_its_parent_and_is_saved_with_preferences() {
    let mut state = ready();
    open_menu_row(&mut state, 4);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(crate::state::Subpage::Language));
    assert_eq!(state.focus, Target::Choice(0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.language, crate::i18n::Language::De);
    assert_eq!(state.focus, Target::Setting(4));
    state.activate();
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Setting(4));
}

#[test]
fn remote_can_select_and_restore_every_language() {
    for (index, language) in crate::i18n::Language::ALL.into_iter().enumerate() {
        let mut state = ready();
        open_menu_row(&mut state, 4);
        state.activate();
        for _ in 0..index {
            state.direction(Direction::Down, &controls(&state));
        }
        assert_eq!(state.focus, Target::Choice(index));
        assert_eq!(state.activate(), vec![Effect::Save]);
        assert_eq!(state.preferences.language, language);
        assert_eq!(state.focus, Target::Setting(4));

        let saved = serde_json::to_value(&state.preferences).unwrap();
        let mut restored = State::new(serde_json::from_value(saved).unwrap());
        restored.open(2);
        restored.focus = Target::Setting(4);
        restored.activate();
        assert_eq!(restored.preferences.language, language);
        assert_eq!(restored.focus, Target::Choice(index));
        restored.direction(Direction::Down, &controls(&restored));
        assert_eq!(
            restored.focus,
            Target::Choice((index + 1) % crate::i18n::Language::ALL.len())
        );
    }
}

#[test]
fn unsupported_language_preferences_recover_without_losing_other_choices() {
    let preferences: Preferences = serde_json::from_value(
        json!({"language":"unknown","favorites":["netflix"],"show_home_names":true}),
    )
    .unwrap();
    assert_eq!(preferences.language, crate::i18n::Language::En);
    assert!(preferences.show_home_names);
    assert_eq!(preferences.favorites, Some(vec!["netflix".into()]));
}

#[test]
fn unrelated_app_ids_and_titles_keep_their_installed_artwork() {
    for (id, title) in [
        ("com.tvweb.dashboard", "Glasshouse"),
        ("com.example.ardent", "Notes"),
        ("com.example.3ard", "Notes"),
        ("com.example.ard3", "Notes"),
        ("com.example.plexus", "Notes"),
        ("com.example.media", "Standard dashboard"),
        ("com.example.media", "netflixer"),
        ("com.example.media", "preNetflix"),
        ("amazon.alexa.view", "Amazon Alexa"),
        ("com.example.spotify", "Spotify tools"),
        ("com.example.media", "Plex"),
        ("com.example.browser", "Web Browser"),
        ("com.example.livetv", "Live TV"),
    ] {
        // The title may still choose the Apps tab ("Plex" is streaming): see app_category.rs.
        let app = App::new(id, title);
        assert_eq!(
            app.brand.as_str(),
            "generic",
            "An unrelated application must not be rebranded: {id} / {title}"
        );
    }
}

#[test]
fn curated_branding_does_not_use_title_words_or_partial_id_matches() {
    for (id, title) in [
        ("com.example.ard_more", "Notes"),
        ("com.example.more-ard", "Notes"),
        ("com.example.ARD", "Notes"),
        ("com.example.media", "ARD"),
        ("com.example.media", "(ARD)"),
        ("com.example.media", "ARD미디어테크"),
        ("com.example.media", "아에르데ARD"),
        ("com.example.media", "아에르데ARD미디어테크"),
        ("com.example.dashboard", "ARD"),
        ("com.example.media", "standard ardent ARD"),
    ] {
        let app = App::new(id, title);
        assert_eq!(
            (app.brand.as_str(), app.category.as_str()),
            ("generic", "Utilities"),
            "Only an exact app ID may select curated artwork: {id} / {title}"
        );
    }
}

#[test]
fn inventory_apps_get_their_tab_from_appinfo() {
    let apps = normalize_apps(&json!([
        {"id":"com.geforcenow.play","title":"NVIDIA GeForce® NOW™"},
        {"id":"com.example.lander","title":"Lander","cloudgame_active":true},
        {"id":"com.example.spin","title":"Neon Spin","vendor":"Sunny Games Ltd"},
        {"id":"com.example.town","title":"Coin Town","appDescription":"A relaxing puzzle"},
        {"id":"com.example.radio","title":"Radio Garden"},
        {"id":"com.example.pluto","title":"Pluto TV"},
        {"id":"com.example.notes","title":"Notes","appDescription":"Notes on your TV"}
    ]))
    .unwrap();
    let tab = |id: &str| {
        apps.iter()
            .find(|app| app.id == id)
            .map(|app| app.category.as_str())
            .unwrap()
    };
    assert_eq!(tab("com.geforcenow.play"), "Gaming");
    assert_eq!(tab("com.example.lander"), "Gaming");
    assert_eq!(tab("com.example.spin"), "Gaming");
    assert_eq!(tab("com.example.town"), "Gaming");
    assert_eq!(tab("com.example.radio"), "Music");
    assert_eq!(tab("com.example.pluto"), "Streaming");
    assert_eq!(tab("com.example.notes"), "Utilities");
}

#[test]
fn litefin_is_a_streaming_app() {
    let app = crate::model::App::new("org.litefin.app", "Litefin");
    assert_eq!(
        (app.brand.as_str(), app.category.as_str()),
        ("generic", "Streaming")
    );
}

#[test]
fn known_app_ids_preserve_the_curated_brands_and_categories() {
    let apps = demo_inventory().apps;
    let expected = [
        ("com.webos.app.livetv", "live-tv", "Streaming"),
        ("netflix", "netflix", "Streaming"),
        ("youtube.leanback.v4", "youtube", "Streaming"),
        ("com.apple.appletv", "apple-tv", "Streaming"),
        ("com.disney.disneyplus-prod", "disney-plus", "Streaming"),
        ("amazon", "prime-video", "Streaming"),
        ("plex", "plex", "Streaming"),
        ("spotify-beehive", "spotify", "Music"),
        ("org.jellyfin.webos", "jellyfin", "Streaming"),
        ("org.xbmc.kodi", "kodi", "Streaming"),
        ("com.limelight.webos", "gaming", "Gaming"),
        ("org.webosbrew.hbchannel", "homebrew", "Utilities"),
        ("com.webos.app.browser", "browser", "Utilities"),
        ("com.arte.tv", "arte", "Streaming"),
        ("de.zdf.app.zdfm3", "zdf", "Streaming"),
        ("ard.mediathek", "das-erste", "Streaming"),
    ];
    for (id, brand, category) in expected {
        let app = apps.iter().find(|app| app.id == id).unwrap();
        assert_eq!(
            (app.brand.as_str(), app.category.as_str()),
            (brand, category),
            "Known app {id} must retain its curated brand and category"
        );
    }
}

#[test]
fn hdmi_plug_in_reports_the_cable_state_when_connected_only_means_present() {
    let inputs = normalize_inputs(&json!([
        {"id":"HDMI_1","label":"HDMI 1","port":1,"connected":true,"appId":"com.webos.app.hdmi1","hdmiPlugIn":false},
        {"id":"HDMI_2","label":"AVR-X1800H","port":2,"connected":true,"appId":"com.webos.app.hdmi2","hdmiPlugIn":true},
        {"id":"HDMI_3","label":"HDMI 3","port":3,"connected":true,"appId":"com.webos.app.hdmi3","hdmiPlugIn":false},
        {"id":"HDMI_4","label":"HDMI 4","port":4,"connected":true,"appId":"com.webos.app.hdmi4","hdmiPlugIn":false}
    ]))
    .unwrap();
    let connected: Vec<_> = inputs
        .iter()
        .map(|input| (input.id.as_str(), input.connected))
        .collect();
    assert_eq!(
        connected,
        [
            ("com.webos.app.hdmi1", Some(false)),
            ("com.webos.app.hdmi2", Some(true)),
            ("com.webos.app.hdmi3", Some(false)),
            ("com.webos.app.hdmi4", Some(false)),
        ]
    );
    assert_eq!(inputs[1].title, "AVR-X1800H");
    let preferences = Preferences::default();
    let visible: Vec<_> = inputs
        .iter()
        .filter(|input| preferences.input_visible(input))
        .map(|input| input.id.as_str())
        .collect();
    assert_eq!(visible, ["com.webos.app.hdmi2"]);
}

#[test]
fn inputs_without_hdmi_plug_in_keep_the_connected_report() {
    let inputs = normalize_inputs(&json!([
        {"appId":"com.webos.app.hdmi1","id":"HDMI_1","port":1,"connected":true},
        {"appId":"com.webos.app.hdmi2","id":"HDMI_2","port":2,"connected":false},
        {"appId":"com.webos.app.hdmi3","connected":true,"hdmiPlugIn":"yes"},
        {"appId":"com.webos.app.hdmi4"}
    ]))
    .unwrap();
    let connected: Vec<_> = inputs.iter().map(|input| input.connected).collect();
    assert_eq!(connected, [Some(true), Some(false), Some(true), None]);
}

#[test]
fn input_names_are_sanitized_and_old_preferences_load_without_them() {
    let old: Preferences = serde_json::from_value(json!({"background": "forest"})).unwrap();
    assert!(old.input_names.is_empty());
    let mut preferences: Preferences = serde_json::from_value(json!({
        "input_names": {
            "com.webos.app.hdmi1": "  Play\nStation\t5  ",
            "com.webos.app.hdmi2": "   ",
            "bad;id": "Ignored",
            "com.webos.app.hdmi3": "A".repeat(60),
        }
    }))
    .unwrap();
    preferences.sanitize();
    assert_eq!(
        preferences.input_names,
        BTreeMap::from([
            (
                "com.webos.app.hdmi1".to_string(),
                "PlayStation5".to_string()
            ),
            (
                "com.webos.app.hdmi3".to_string(),
                "A".repeat(crate::model::INPUT_NAME_LIMIT)
            ),
        ])
    );
    assert!(preferences.set_input_name("com.webos.app.hdmi2", " DENON "));
    assert!(!preferences.set_input_name("com.webos.app.hdmi2", "DENON"));
    assert_eq!(preferences.input_names["com.webos.app.hdmi2"], "DENON");
    assert!(preferences.set_input_name("com.webos.app.hdmi2", ""));
    assert!(!preferences.input_names.contains_key("com.webos.app.hdmi2"));
    assert!(!preferences.set_input_name("bad;id", "Name"));
}

#[test]
fn custom_input_names_keep_the_label_port_and_status_as_detail() {
    let mut preferences = Preferences::default();
    let input = Input {
        id: "com.webos.app.hdmi2".into(),
        title: "AVR-X1800H".into(),
        port: "HDMI 2".into(),
        connected: Some(true),
        signal: None,
        cec: true,
    };
    let language = preferences.language;
    let status = |preferences: &Preferences| {
        view::input_status(&input, preferences.input_name(&input).is_some(), language)
    };
    assert_eq!(preferences.input_title(&input), "AVR-X1800H");
    assert_eq!(status(&preferences), "HDMI 2 · Connected");
    preferences.set_input_name(&input.id, "DENON");
    assert_eq!(preferences.input_title(&input), "DENON");
    assert_eq!(status(&preferences), "AVR-X1800H · HDMI 2 · Connected");
    let plain = Input {
        title: "HDMI 2".into(),
        ..input.clone()
    };
    assert_eq!(
        view::input_status(&plain, true, language),
        "HDMI 2 · Connected"
    );
    assert_eq!(view::input_status(&plain, false, language), "Connected");
}

#[test]
fn hdmi_cec_devices_name_their_inputs() {
    let raw = serde_json::json!([
        {"appId": "com.webos.app.hdmi1", "id": "HDMI_1", "port": 1, "label": "HDMI 1", "hdmiPlugIn": true,
         "subList": [{"id": "SIMPLINK", "osdName": "  PlayStation   5 ", "depth": 1}]},
        {"appId": "com.webos.app.hdmi2", "id": "HDMI_2", "port": 2, "label": "HDMI 2", "hdmiPlugIn": true,
         "subList": [
            {"id": "SIMPLINK", "osdName": "Denon AVR", "depth": 1},
            {"id": "SIMPLINK", "osdName": "Apple TV", "depth": 2},
            {"id": "SIMPLINK", "osdName": "Switch", "depth": 2},
            {"id": "OTHER", "osdName": "Ignored", "depth": 2}
         ]},
        {"appId": "com.webos.app.hdmi3", "id": "HDMI_3", "port": 3, "label": "Blu-ray", "hdmiPlugIn": true}
    ]);
    let inputs = crate::platform::normalize_inputs(&raw).unwrap();
    let titles: Vec<&str> = inputs.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["PlayStation 5", "Apple TV, Switch", "Blu-ray"]);
    let preferences = Preferences::default();
    assert_eq!(preferences.input_title(&inputs[0]), "PlayStation 5");
}

#[test]
fn lg_labels_name_inputs_and_port_names_do_not() {
    let raw = json!([
        // LG's own label, CEC silent (the C4's HDMI 1 with its box off).
        {"appId": "com.webos.app.hdmi1", "id": "HDMI_1", "port": 1, "label": "A1 Set-Top Box",
         "hdmiPlugIn": true, "subList": []},
        // Port names in any spelling are no names; LG's device name is.
        {"appId": "com.webos.app.hdmi2", "id": "HDMI_2", "port": 2, "label": "HDMI2",
         "deviceName": "Blu-ray", "hdmiPlugIn": true},
        {"appId": "com.webos.app.hdmi3", "id": "HDMI_3", "port": 3, "label": "hdmi 3",
         "deviceName": "HDMI_3", "hdmiPlugIn": true},
        {"appId": "com.webos.app.hdmi4", "id": "HDMI_4", "port": 4, "label": "HDMI 4",
         "hdmiPlugIn": true}
    ]);
    let inputs = normalize_inputs(&raw).unwrap();
    let titles: Vec<&str> = inputs.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["A1 Set-Top Box", "Blu-ray", "HDMI 3", "HDMI 4"]);
}

#[test]
fn a_box_that_is_off_keeps_the_name_and_icon_it_had_when_on() {
    // The G5's HDMI 4: an A1 box that names itself over HDMI-CEC only while it is on, on a port
    // LG left as "HDMI 4".
    let inventory = |cec: Option<&str>| {
        let sub = cec.map_or_else(Vec::new, |name| {
            vec![json!({"id": "SIMPLINK", "osdName": name, "depth": 1})]
        });
        let raw = json!([
            {"appId": "com.webos.app.hdmi4", "id": "HDMI_4", "port": 4, "label": "HDMI 4",
             "hdmiPlugIn": true, "subList": sub}
        ]);
        crate::model::Inventory {
            inputs: normalize_inputs(&raw).unwrap(),
            ..demo_inventory()
        }
    };
    let id = "com.webos.app.hdmi4";
    let header = |state: &State| {
        view::header_circle_targets(state)
            .into_iter()
            .find(|(target, ..)| *target == Target::Input(id.into()))
            .map(|(_, icon, caption)| (icon, caption))
            .unwrap()
    };
    let mut state = State::new(Preferences::default());
    state
        .preferences
        .input_modes
        .insert(id.into(), InputMode::On);
    // Never seen on: only the port, whatever happens later.
    assert!(!state.set_inventory(inventory(None), None));
    assert_eq!(
        header(&state),
        ("input-hdmi".to_owned(), "HDMI 4".to_owned())
    );
    // Powered on once: remembered (and saved).
    assert!(state.set_inventory(inventory(Some("A1 TV Box")), None));
    assert_eq!(state.preferences.seen_input_names[id], "A1 TV Box");
    // Off again: CEC says nothing, the name and the set-top box icon stay; nothing to save.
    assert!(!state.set_inventory(inventory(None), None));
    let off = (
        "input-set-top-box".to_owned(),
        "A1 TV Box · HDMI 4".to_owned(),
    );
    assert_eq!(header(&state), off);
    // Kept across restarts.
    let path =
        std::env::temp_dir().join(format!("splendid-seen-inputs-{}.json", std::process::id()));
    storage::save(&path, &state.preferences).unwrap();
    let mut state = State::new(storage::load(&path).unwrap());
    let _ = std::fs::remove_file(&path);
    assert!(!state.set_inventory(inventory(None), None));
    assert_eq!(header(&state), off);
    // The person's own name comes first.
    state.preferences.set_input_name(id, "Living room box");
    assert_eq!(header(&state).1, "Living room box · HDMI 4");
    state.preferences.set_input_name(id, "");
    // Another device on that port replaces the name.
    assert!(state.set_inventory(inventory(Some("PlayStation 5")), None));
    assert!(!state.set_inventory(inventory(None), None));
    assert_eq!(
        header(&state),
        (
            "input-playstation".to_owned(),
            "PlayStation 5 · HDMI 4".to_owned()
        )
    );
}

#[test]
fn removing_an_app_from_its_menu_asks_twice() {
    let mut state = ready();
    state.open(1);
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(2);
    assert!(state.activate().is_empty());
    assert!(state.overlay.is_some());
    assert_eq!(state.activate(), vec![Effect::Uninstall("netflix".into())]);
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn remote_renames_and_resets_an_input_from_its_settings_page() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    let id = "com.webos.app.hdmi2".to_string();
    state.focus = Target::InputMode(id.clone());
    state.activate();
    assert_eq!(state.focus, Target::Choice(2));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::InputRename);
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::InputNameReset)
    );
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::Keyboard)));
    state.text("DENONX");
    state.delete();
    assert_eq!(state.back(), vec![Effect::Save]);
    assert_eq!(state.focus, Target::InputRename);
    assert_eq!(state.preferences.input_names[&id], "DENON");
    assert_eq!(
        state.preferences.input_title(&state.inventory.inputs[1]),
        "DENON"
    );
    // Dismissing an empty keyboard keeps the saved name.
    state.activate();
    assert!(state.finish_text_input().is_empty());
    assert_eq!(state.preferences.input_names[&id], "DENON");
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::InputNameReset);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.input_names.is_empty());
    assert_eq!(state.focus, Target::InputRename);
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::Choice(2));
    state.focus = Target::InputRename;
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::InputMode(id));
    assert!(state.subpage.is_none());
}

#[test]
fn keyboard_done_saves_a_typed_input_name() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::INPUTS_SECTION;
    state.focus = Target::InputMode("com.webos.app.hdmi1".into());
    state.activate();
    state.focus = Target::InputRename;
    state.activate();
    state.text("PS5");
    state.focus = Target::Key(
        crate::state::KEYS
            .iter()
            .position(|k| *k == "Done")
            .unwrap(),
    );
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "PS5");
    assert!(state.overlay.is_none());
}

#[test]
fn video_wallpaper_mode_keeps_its_setting() {
    let mut preferences = crate::model::Preferences {
        background: "video".into(),
        video_index: 7,
        ..Default::default()
    };
    preferences.sanitize();
    assert_eq!(preferences.background, "video");
    assert_eq!(preferences.video_index, 7);
}

#[test]
fn video_gallery_filters_selection_and_hold_are_independent() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::WallpaperVideos
    );
    let groups = crate::video_catalog::groups(0);
    assert_eq!(
        controls(&state)
            .iter()
            .filter(|c| matches!(c.target, Target::VideoGroup(_)))
            .count(),
        groups.len()
    );
    let index = groups[0].2[0];
    state.focus = Target::VideoGroup(0);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::WallpaperCategory(0)
    );
    assert_eq!(state.focus, Target::VideoPick(index));
    // While videos play, OK takes the clip out of the rotation and leaves the wallpaper alone.
    state.preferences.background = "video".into();
    let playing = state.preferences.video_index;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(
        state
            .preferences
            .video_excluded
            .contains(&crate::video_catalog::all()[index].id)
    );
    assert_eq!(state.preferences.video_index, playing);
    // Hold plays it now, over a photo too.
    state.preferences.background = "forest".into();
    assert_eq!(state.hold(), vec![Effect::Save]);
    assert_eq!(state.preferences.background, "video");
    assert_eq!(state.preferences.video_index, index);
    assert!(
        !state
            .preferences
            .video_excluded
            .contains(&crate::video_catalog::all()[index].id)
    );
    state.back();
    assert_eq!(state.focus, Target::VideoGroup(0));
}
#[test]
fn video_grid_navigation_and_back_to_sources() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    state.focus = Target::VideoGroup(0);
    state.direction(Direction::Right, &controls(&state));
    let items = crate::video_catalog::groups(0)[0].2.clone();
    assert_eq!(state.focus, Target::VideoPick(items[0]));
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::VideoPick(items[1]));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::VideoPick(items[5]));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::VideoPick(items[1]));
    state.back();
    assert_eq!(state.focus, Target::VideoGroup(0));
    state.back();
    assert_eq!(state.focus, Target::WallpaperMenu(2));
    state.back();
    assert_eq!(state.focus, Target::Sidebar(1));
    state.back();
    assert_eq!(state.focus, Target::Nav(2));
}

#[test]
fn video_gallery_header_geometry_is_stable_across_source_filters() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Sidebar(1);
    state.activate();
    let layout = |state: &State| {
        controls(state)
            .into_iter()
            .filter(|c| {
                matches!(
                    c.target,
                    Target::WallpaperMenu(_) | Target::VideoToggle | Target::VideoShuffle
                )
            })
            .map(|c| (c.target, (c.rect.x, c.rect.y, c.rect.w, c.rect.h)))
            .collect::<Vec<_>>()
    };
    let baseline = layout(&state);
    state.preferences.video_shuffle = !state.preferences.video_shuffle;
    state
        .preferences
        .video_excluded
        .insert(crate::video_catalog::all()[0].id.clone());
    assert_eq!(
        baseline,
        layout(&state),
        "wallpaper layout must not jump with selection changes"
    );
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    assert!(
        controls(&state)
            .iter()
            .any(|c| c.target == Target::VideoGroup(0))
    );
    assert!(
        !controls(&state)
            .iter()
            .any(|c| matches!(c.target, Target::VideoFilter(_)))
    );
}

#[test]
fn video_storage_migrates_old_mask_without_touching_other_fields() {
    let mut prefs = serde_json::to_value(Preferences::default()).unwrap();
    let data = prefs.as_object_mut().unwrap();
    data.remove("video_excluded");
    data.remove("video_shuffle");
    data.remove("video_shuffle_seed");
    data.insert("video_sources_mask".into(), json!(4));
    data.insert("greeting_name".into(), json!("Tester"));
    data.insert(
        "input_names".into(),
        json!({"com.webos.app.hdmi1":"Desk PC"}),
    );
    let path = std::env::temp_dir().join(format!(
        "splendid-round03-migrate-{}.json",
        std::process::id()
    ));
    std::fs::write(&path, serde_json::to_vec(&prefs).unwrap()).unwrap();
    let migrated = storage::load(&path).unwrap();
    assert_eq!(
        crate::video_catalog::selected_count(&migrated.video_excluded),
        20
    );
    assert_eq!(migrated.greeting_name, "Tester");
    assert_eq!(
        migrated
            .input_names
            .get("com.webos.app.hdmi1")
            .map(String::as_str),
        Some("Desk PC")
    );
    assert!(migrated.video_shuffle);
    storage::save(&path, &migrated).unwrap();
    let roundtrip = storage::load(&path).unwrap();
    assert_eq!(roundtrip.video_excluded, migrated.video_excluded);
    let _ = std::fs::remove_file(&path);
}

/// The wallpaper's first draw: the clip's still and its opacity, if it is drawn.
fn video_still(state: &State) -> Option<(String, f32)> {
    match scene(state).draw.first() {
        Some(crate::renderer::Draw::TintedImage(path, _, _, _, tint)) => {
            Some((path.clone(), tint[3]))
        }
        _ => None,
    }
}

#[test]
fn video_still_stays_until_the_clip_plays_and_comes_back_when_it_stops() {
    let mut state = ready();
    state.preferences.background = "video".into();
    state.preferences.video_index = 271;
    // The decoder has no picture yet: the still, fully opaque.
    assert!(!state.video_plane(None));
    let (path, alpha) = video_still(&state).unwrap();
    assert!(path.ends_with("video-stills/271.jpg"));
    assert_eq!(alpha, 1.);
    // The clip plays: the still fades out over the hand-over, then is gone.
    assert!(state.video_plane(Some(271)));
    assert!(state.video_frame_ready && state.video_transition_started.is_some());
    assert!(!state.video_plane(Some(271)));
    state.video_transition_started = Some(std::time::Instant::now() - crate::state::VIDEO_HANDOFF);
    state.tick();
    assert!(state.video_transition_started.is_none());
    assert_eq!(video_still(&state), None);
    // It stalls or fails: the still is back at once, not fading in over black.
    state.dirty = false;
    assert!(state.video_plane(None));
    assert!(state.dirty);
    assert!(!state.video_frame_ready);
    let (path, alpha) = video_still(&state).unwrap();
    assert!(path.ends_with("video-stills/271.jpg"));
    assert_eq!(alpha, 1.);
}

#[test]
fn a_newly_chosen_clip_shows_its_still_while_the_old_one_still_plays() {
    let mut state = ready();
    state.preferences.background = "video".into();
    state.preferences.video_index = 271;
    state.video_plane(Some(271));
    state.video_transition_started = None;
    assert_eq!(video_still(&state), None);
    // Next clip: the plane still plays 271 until the swap, but it is not the wallpaper's clip.
    state.preferences.video_index = 12;
    assert!(state.video_plane(Some(271)));
    let (path, alpha) = video_still(&state).unwrap();
    assert!(path.ends_with("video-stills/12.jpg"));
    assert_eq!(alpha, 1.);
    // Only clip 12 itself playing hands over.
    assert!(state.video_plane(Some(12)));
    assert!(state.video_frame_ready);
}

#[test]
fn video_handoff_crossfades_selected_still_with_constant_scrim() {
    let mut state = ready();
    state.preferences.background = "video".into();
    state.preferences.video_index = 271;
    state.photo_background_backup = "northern-lights".into();
    state.video_frame_ready = false;
    state.video_transition_started = None;
    let pending = scene(&state);
    assert!(matches!(
        pending.draw.first(),
        Some(crate::renderer::Draw::TintedImage(path, _, _, _, tint))
            if path.ends_with("video-stills/271.jpg") && (tint[3] - 1.).abs() < f32::EPSILON
    ));
    assert!(matches!(
        pending.draw.get(1),
        Some(crate::renderer::Draw::Shape(_, _, _, color))
            if (color[3] - 0.23).abs() < 0.001
    ));

    state.video_frame_ready = true;
    state.video_transition_started = Some(std::time::Instant::now());
    let fading = scene(&state);
    assert!(matches!(
        fading.draw.first(),
        Some(crate::renderer::Draw::TintedImage(path, _, _, _, tint))
            if path.ends_with("video-stills/271.jpg") && tint[3] > 0.9
    ));
    assert!(matches!(
        fading.draw.get(1),
        Some(crate::renderer::Draw::Shape(_, _, _, color))
            if (color[3] - 0.23).abs() < 0.001
    ));

    state.video_transition_started = None;
    let playing = scene(&state);
    assert!(matches!(
        playing.draw.first(),
        Some(crate::renderer::Draw::Shape(_, _, _, color))
            if (color[3] - 0.23).abs() < 0.001
    ));
}

#[test]
fn motion_tabs_preserve_two_layers_on_first_frame_and_retarget_without_stacking() {
    let mut state = ready();
    let assets = view::Assets {
        root: PathBuf::new(),
        version: "test".into(),
        metrics: Default::default(),
        catalog_metrics: Default::default(),
        active_heading: std::cell::Cell::new(crate::typography::HeadingFont::default()),
        active_text: std::cell::Cell::new(crate::typography::TextFont::default()),
        heading_pct: std::cell::Cell::new(100),
        text_pct: std::cell::Cell::new(100),
        artwork: crate::app_artwork::Service::new(false),
    };
    let now = time::OffsetDateTime::UNIX_EPOCH;
    let nav = view::navigation_for(&assets, state.preferences.language, false);
    let render = |state: &mut State| {
        let index = state.page_index();
        crate::compose(state, &assets, nav.items[index].x, nav.items[index].w, now)
    };
    let home = render(&mut state);
    let n_home = home.body_range.len();
    assert!(n_home > 0);
    state.open(1);
    let apps = render(&mut state);
    assert_eq!(state.rendered_page, Page::Apps);
    assert!(state.previous_page_layer.is_some());
    assert!(
        apps.body_range.len() > state.previous_page_layer.as_ref().unwrap().0.len(),
        "first page-switch frame contains both outgoing and incoming draws"
    );
    state.open(2);
    let settings = render(&mut state);
    assert_eq!(state.rendered_page, Page::Settings);
    assert!(!settings.body_range.is_empty());
    assert_eq!(
        state.previous_page_layer.as_ref().unwrap().0.len(),
        apps.body_range.len(),
        "fast double-navigation targets the last composited visible frame"
    );
}

#[test]
fn remote_scroll_animates_and_pointer_control_follows_visible_card() {
    let mut state = ready();
    state.open(1);
    let last = state.apps().last().unwrap().id.clone();
    state.focus(Target::App(last.clone()), &controls(&state));
    let desired = state.scroll_goal;
    assert!(desired > 0.);
    let previous = controls(&state)
        .into_iter()
        .find(|c| c.target == Target::App(last.clone()))
        .unwrap()
        .rect
        .y;
    state.scroll_last = std::time::Instant::now() - std::time::Duration::from_millis(16);
    state.tick();
    assert!(state.scroll > 0. && state.scroll < desired);
    let current = controls(&state)
        .into_iter()
        .find(|c| c.target == Target::App(last.clone()))
        .unwrap()
        .rect
        .y;
    assert!(
        current < previous,
        "pointer hit rectangle tracks native drawn scroll position"
    );
}

#[test]
fn focus_retarget_resumes_from_current_intensity_without_reset() {
    let mut state = ready();
    let a = Target::Sidebar(0);
    let b = Target::Sidebar(1);
    state.change_focus(a.clone());
    state.focus_tweens.get_mut(&a).unwrap().start -= std::time::Duration::from_millis(70);
    let before = state.focus_level(&a);
    assert!(before > 0. && before < 1.);
    state.change_focus(b.clone());
    assert!((state.focus_tweens[&a].from - before).abs() < 0.01);
    assert_eq!(state.focus_tweens[&b].to, 1.);
}

#[test]
fn classic_greeting_is_default_and_choice_persists_without_touching_other_preferences() {
    let mut state = ready();
    assert_eq!(
        state.preferences.greeting_style,
        crate::weather_phrases::GreetingStyle::Classic
    );
    open_menu_row(&mut state, 6);
    state.activate();
    assert_eq!(state.focus, Target::GreetingStyle);
    state.activate();
    assert_eq!(state.subpage, Some(crate::state::Subpage::GreetingStyle));
    assert_eq!(state.focus, Target::Choice(0));
    state.focus = Target::Choice(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.greeting_style,
        crate::weather_phrases::GreetingStyle::Rude
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::Greeting));
    assert_eq!(state.focus, Target::GreetingStyle);
    let prefs = serde_json::to_string(&state.preferences).unwrap();
    let roundtrip: crate::model::Preferences = serde_json::from_str(&prefs).unwrap();
    assert_eq!(
        roundtrip.greeting_style,
        crate::weather_phrases::GreetingStyle::Rude
    );
    state.back();
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::Setting(6));
    let fresh: crate::model::Preferences = serde_json::from_str("{}").unwrap();
    assert_eq!(
        fresh.greeting_style,
        crate::weather_phrases::GreetingStyle::Classic
    );
}

#[test]
fn smart_home_preferences_backward_compatible() {
    let old = serde_json::json!({"background":"dunes","favorites":["spotify-beehive"]});
    let settings: crate::model::Preferences = serde_json::from_value(old).unwrap();
    assert!(!settings.smart_home.show_tab);
    assert!(settings.smart_home.server_url.is_empty());
    let value = serde_json::to_value(&settings).unwrap();
    let reread: crate::model::Preferences = serde_json::from_value(value).unwrap();
    assert!(!reread.smart_home.show_tab);
    assert_eq!(reread.favorites.as_ref().unwrap()[0], "spotify-beehive");
}
#[test]
fn smart_home_tab_visibility_and_settings_index() {
    let mut state = crate::state::State::new(crate::model::Preferences::default());
    assert_eq!(state.settings_nav_index(), 2);
    state.open(2);
    assert_eq!(state.page, crate::state::Page::Settings);
    state.preferences.smart_home.server_url = "http://homeassistant.local:8123".into();
    state.preferences.smart_home.show_tab = true;
    assert_eq!(state.settings_nav_index(), 3);
    state.open(2);
    assert_eq!(state.page, crate::state::Page::SmartHome);
    state.open(3);
    assert_eq!(state.page, crate::state::Page::Settings);
}

#[test]
fn smart_home_tvos_push_pop_and_selection() {
    use crate::state::{Page, SMARTHOME_SECTION, Subpage, Target};
    let mut state = crate::state::State::new(crate::model::Preferences::default());
    state.preferences.smart_home.server_url = "http://homeassistant.local:8123".into();
    state.preferences.smart_home.show_tab = true;
    state.ha_entities = vec![
        crate::smart_home::Entity {
            id: "light.office".into(),
            name: "Office".into(),
            state: "on".into(),
            domain: "light".into(),
            area: "Office".into(),
            brightness: Some(50),
            unit: String::new(),
            hidden: false,
            device_class: String::new(),
            ..Default::default()
        },
        crate::smart_home::Entity {
            id: "light.living".into(),
            name: "Living".into(),
            state: "off".into(),
            domain: "light".into(),
            area: "Living Room".into(),
            brightness: None,
            unit: String::new(),
            hidden: false,
            device_class: String::new(),
            ..Default::default()
        },
    ];
    state.open_settings();
    state.section = SMARTHOME_SECTION;
    state.focus = Target::SmartSection(0);
    state.activate();
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.subpage, Some(Subpage::SmartSelect(0)));
    assert_eq!(state.focus, Target::SmartBulk(0, 0));
    state.focus = Target::SmartPick(0, "light.living".into());
    state.activate();
    assert_eq!(
        state.preferences.smart_home.selected_entities,
        vec!["light.office"]
    );
    state.back();
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::SmartSection(0));
}

#[test]
fn smart_home_selection_explicitly_none_is_not_default_all() {
    use crate::state::Target;
    let mut state = crate::state::State::new(crate::model::Preferences::default());
    state.ha_entities = vec![crate::smart_home::Entity {
        id: "camera.front".into(),
        name: "Front".into(),
        state: "idle".into(),
        domain: "camera".into(),
        area: "".into(),
        brightness: None,
        unit: String::new(),
        hidden: false,
        device_class: String::new(),
        ..Default::default()
    }];
    state.focus = Target::SmartPick(1, "camera.front".into());
    state.activate();
    assert_eq!(
        state.preferences.smart_home.selected_cameras,
        vec!["__none__"]
    );
    state.activate();
    assert_eq!(
        state.preferences.smart_home.selected_cameras,
        vec!["camera.front"]
    );
}

#[test]
fn tvos_settings_push_pop_reveals_parent_focus_without_traps() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open_settings();
    assert_eq!(state.settings_level, SettingsLevel::Root);
    assert_eq!(state.focus, Target::Nav(2));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(0));
    state.focus = Target::Sidebar(1);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::WallpaperMenu(0));
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::WallpaperVideos);
    state.focus = Target::VideoGroup(0);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.settings_level, SettingsLevel::WallpaperCategory(0));
    assert!(matches!(state.focus, Target::VideoPick(_)));
    state.back();
    assert_eq!(state.focus, Target::VideoGroup(0));
    state.back();
    assert_eq!(state.focus, Target::WallpaperMenu(2));
    state.back();
    assert_eq!(state.focus, Target::Sidebar(1));
    state.back();
    assert_eq!(state.focus, Target::Nav(2));
    state.back();
    assert_eq!(state.page, Page::Home);
}

#[test]
fn tvos_settings_scene_never_uses_small_body_text() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open_settings();
    let sections = [0, 1, 2, 3, 4, 5];
    for section in sections {
        state.section = section;
        state.settings_level = SettingsLevel::Section;
        let rendered = scene(&state);
        for draw in &rendered.draw[rendered.settings_panel_range.clone()] {
            if let crate::renderer::Draw::Text(label, _, style, _, _) = draw {
                assert!(
                    style.size >= 25.,
                    "too small for TV: {label} @ {}",
                    style.size
                );
            }
        }
    }
    for level in [
        SettingsLevel::Root,
        SettingsLevel::WallpaperType,
        SettingsLevel::WallpaperPhotos,
        SettingsLevel::WallpaperVideos,
        SettingsLevel::WallpaperCategory(0),
    ] {
        state.section = 1;
        state.settings_level = level;
        let rendered = scene(&state);
        for draw in &rendered.draw[rendered.settings_panel_range.clone()] {
            if let crate::renderer::Draw::Text(label, _, style, _, _) = draw {
                assert!(
                    style.size >= 25.,
                    "too small for TV: {label} @ {}",
                    style.size
                );
            }
        }
    }
}

#[test]
fn tvos_category_toggle_keeps_prefs_and_source_selection() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    let favorite = "spotify-beehive".to_owned();
    state.preferences.favorites = Some(vec![favorite.clone()]);
    state.preferences.greeting_name = "Living room".into();
    state
        .preferences
        .input_names
        .insert("hdmi1".into(), "BEAST".into());
    state.open_settings();
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::WallpaperVideos);
    let count = state.video_selected_count();
    state.focus = Target::VideoSource(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.video_selected_count() < count);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.video_selected_count(), count);
    state.focus = Target::VideoGroup(0);
    let before = state.preferences.video_excluded.clone();
    assert!(state.activate().is_empty());
    assert_eq!(state.settings_level, SettingsLevel::WallpaperCategory(0));
    assert_eq!(state.preferences.video_excluded, before);
    let serialized = serde_json::to_string(&state.preferences).unwrap();
    let restored: Preferences = serde_json::from_str(&serialized).unwrap();
    assert_eq!(restored.favorites.unwrap(), vec![favorite]);
    assert_eq!(restored.greeting_name, "Living room");
    assert_eq!(
        restored.input_names.get("hdmi1").map(String::as_str),
        Some("BEAST")
    );
}

#[test]
fn tvos_legacy_section_body_clears_page_heading() {
    use crate::state::{INPUTS_SECTION, SettingsLevel, WEATHER_SECTION};
    let mut state = ready();
    state.open_settings();
    state.settings_level = SettingsLevel::Section;
    for (section, target) in [
        (0, Target::Setting(0)),
        (WEATHER_SECTION, Target::WeatherToggle),
        (
            INPUTS_SECTION,
            Target::InputMode("com.webos.app.hdmi1".into()),
        ),
        (5, Target::Setting(3)),
    ] {
        state.section = section;
        let screen = scene(&state);
        let first = screen
            .controls
            .iter()
            .find(|c| c.target == target)
            .expect("first setting should be rendered");
        assert!(
            first.rect.y >= 184.,
            "row overlaps title in section {section}: {}",
            first.rect.y
        );
    }
}

#[test]
fn tvos_magic_remote_chevron_opens_category_without_mutating_selection() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open_settings();
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    let before = state.preferences.video_excluded.clone();
    let screen = scene(&state);
    assert!(
        screen
            .controls
            .iter()
            .any(|c| c.target == Target::VideoGroup(0))
    );
    state.pointer_focus(Target::VideoGroup(0));
    assert!(state.activate().is_empty());
    assert_eq!(state.settings_level, SettingsLevel::WallpaperCategory(0));
    assert_eq!(state.preferences.video_excluded, before);
}

#[test]
fn settings_v2_pointer_back_at_each_depth_returns_to_parent() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open_settings();
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    state.focus = Target::VideoGroup(0);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.settings_level, SettingsLevel::WallpaperCategory(0));
    for (expected, focus) in [
        (SettingsLevel::WallpaperVideos, Target::VideoGroup(0)),
        (SettingsLevel::Section, Target::WallpaperMenu(2)),
        (SettingsLevel::Root, Target::Sidebar(1)),
    ] {
        let scene = scene(&state);
        let arrow = scene
            .controls
            .iter()
            .find(|c| c.target == Target::SettingsBack)
            .expect("pointer back arrow has clickable control");
        assert_eq!(arrow.rect.w, 56.);
        assert_eq!(arrow.rect.h, 56.);
        assert_eq!(arrow.rect.x, 108.);
        assert_eq!(arrow.rect.y, 208.);
        state.pointer_focus(Target::SettingsBack);
        state.activate();
        assert_eq!(state.settings_level, expected);
        assert_eq!(state.focus, focus);
    }
    assert!(
        scene(&state)
            .controls
            .iter()
            .all(|c| c.target != Target::SettingsBack)
    );
}
#[test]
fn settings_v2_glass_rows_are_exactly_80px_with_no_left_row_icons() {
    let mut state = ready();
    state.open_settings();
    state.preferences.reduced_motion = true;
    let layout = scene(&state);
    let rows: Vec<_> = layout
        .controls
        .iter()
        .filter(|c| matches!(c.target, Target::Sidebar(_)))
        .collect();
    assert_eq!(rows.len(), crate::state::SECTION_COUNT);
    assert!(
        rows.iter()
            .all(|r| r.rect.h == 80. && r.rect.x == 864. && r.rect.w == 940.)
    );
    assert!(layout.draw.iter().any(
        |d| matches!(d,crate::renderer::Draw::Shape(r, radius, _,color)
      if r.x==832. && *radius==28. && color[3] > 0.3)
    ));
}

#[test]
fn settings_v2_category_poster_pitch_keeps_captions_clear() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open_settings();
    state.settings_level = SettingsLevel::WallpaperCategory(0);
    let scene = scene(&state);
    let cards: Vec<_> = scene
        .controls
        .iter()
        .filter(|c| matches!(c.target, Target::VideoPick(_)))
        .collect();
    assert!(cards.len() >= 8);
    assert!((cards[4].rect.y - cards[0].rect.y - 278.).abs() < 0.01);
    assert_eq!(cards[0].rect.y, cards[1].rect.y);
}

#[test]
fn settings_v2_smart_connect_preserves_parent_and_has_no_token_control() {
    use crate::state::{SettingsLevel, Subpage};
    let mut state = ready();
    state.open_settings();
    state.focus = Target::Sidebar(crate::state::SMARTHOME_SECTION);
    state.activate();
    state.focus = Target::SmartConnect;
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.subpage, Some(Subpage::SmartConnect));
    let screen = scene(&state);
    assert!(
        screen
            .controls
            .iter()
            .any(|c| c.target == Target::SmartRetry)
    );
    assert!(
        screen
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(label,_,_,_,_)
        if label == "SIGN IN WITH YOUR PHONE"))
    );
    // The token path is a second phone QR, never remote typing.
    assert!(
        screen
            .controls
            .iter()
            .any(|c| c.target == Target::SmartFallback)
    );
    state.pointer_focus(Target::SettingsBack);
    state.activate();
    assert_eq!(state.subpage, None);
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::SmartConnect);
}

#[test]
fn settings_v2_up_navigation_reaches_back_without_leaving_page() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open_settings();
    state.focus = Target::Sidebar(1);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::SettingsBack);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Root);
    assert_eq!(state.focus, Target::Sidebar(1));
}

#[test]
fn settings_revision_back_reaches_home_and_nav_home_click_works_at_any_depth() {
    use crate::state::{Page, SettingsLevel};
    for level in [
        SettingsLevel::Root,
        SettingsLevel::Section,
        SettingsLevel::WallpaperVideos,
        SettingsLevel::WallpaperCategory(0),
    ] {
        let mut state = ready();
        state.open_settings();
        state.section = 1;
        state.settings_level = level;
        state.focus = match level {
            SettingsLevel::Root => Target::Sidebar(1),
            SettingsLevel::Section => Target::WallpaperMenu(2),
            SettingsLevel::WallpaperVideos => Target::VideoGroup(0),
            SettingsLevel::WallpaperCategory(_) => Target::VideoPick(0),
            _ => unreachable!(),
        };
        let mut steps = 0;
        while state.page == Page::Settings && steps < 9 {
            state.back();
            steps += 1;
        }
        assert_eq!(
            state.page,
            Page::Home,
            "Back from {level:?} must reach Home"
        );
        assert!(steps <= 5);
        let mut state = ready();
        state.open_settings();
        state.section = 1;
        state.settings_level = level;
        state.pointer_focus(Target::Nav(0));
        state.activate();
        assert_eq!(
            state.page,
            Page::Home,
            "Home pointer navigation from {level:?}"
        );
    }
}

#[test]
fn settings_revision_panels_share_top_height_and_no_extra_headings() {
    use crate::state::SettingsLevel;
    for (level, section) in [
        (SettingsLevel::Root, 0),
        (SettingsLevel::Section, 0),
        (SettingsLevel::Section, 1),
        (SettingsLevel::WallpaperVideos, 1),
    ] {
        let mut state = ready();
        state.open_settings();
        state.settings_level = level;
        state.section = section;
        state.preferences.reduced_motion = true;
        let rendered = scene(&state);
        let panels: Vec<_> = rendered
            .draw
            .iter()
            .filter_map(|d| {
                if let crate::renderer::Draw::Shape(r, rad, _, col) = d
                    && *rad == 28.
                    && r.y == 184.
                    && col[3] > 0.3
                {
                    return Some(r);
                }
                None
            })
            .collect();
        assert_eq!(panels.len(), 2, "{level:?}/{section} glass panels");
        assert_eq!(panels[0].h, panels[1].h);
        assert_eq!(panels[0].x, crate::state::HOME_STRIP_LEFT);
        assert_eq!(panels[1].x, 832.);
        assert_eq!(panels[1].x + panels[1].w, crate::state::HOME_STRIP_RIGHT);
        assert!(
            rendered.draw[rendered.settings_panel_range.clone()]
                .iter()
                .all(|d| !matches!(d,crate::renderer::Draw::Text(t,_,_,_,_)
            if (t=="Wallpaper"||t=="Settings") && level != SettingsLevel::Root))
        );
    }
}

#[test]
fn settings_preview_illustrations_stay_in_panel_with_centered_copy() {
    use crate::renderer::Draw;
    let mut state = ready();
    state.open_settings();
    state.preferences.reduced_motion = true;
    let mut keys = Vec::new();
    for (section, name, summary) in [
        (0, "Home screen", "Clock, greeting, widgets and app names"),
        (1, "Wallpaper", "Photo or video behind Home"),
        (3, "Inputs", "Connected HDMI devices"),
        (4, "Smart Home", "Home Assistant devices"),
        (5, "System", "Language, add-ons and Splendid as Home"),
        (6, "Appearance", "Accent, fonts, motion and screensaver"),
        (8, "TV", "Picture, sound, power, game and privacy"),
        (9, "Media", "Rows on Home, continue watching and playback"),
    ] {
        assert!(crate::state::SECTION_ORDER.contains(&section));
        state.focus = Target::Sidebar(section);
        let layout = scene(&state);
        // Illustrations replaced the line icons.
        assert!(!layout.draw.iter().any(|d| matches!(
            d,
            Draw::TintedImage(path, rect, _, _, _) if path.contains("ui-icons/") && rect.w == 144.
        )));
        // The same preview keeps one identity between frames, so moving
        // focus within it never crossfades a scene onto itself.
        assert_ne!(layout.settings_sidebar_key, 0);
        assert_eq!(
            layout.settings_sidebar_key,
            scene(&state).settings_sidebar_key
        );
        keys.push(layout.settings_sidebar_key);
        let center_x = 84. + 700. / 2.;
        for label in [name, summary] {
            let (rect, centered) = layout
                .draw
                .iter()
                .find_map(|d| match d {
                    Draw::Text(text, rect, _, _, centered) if text == label => {
                        Some((rect, centered))
                    }
                    _ => None,
                })
                .expect("preview copy");
            assert!(*centered);
            assert!((rect.x + rect.w / 2. - center_x).abs() < 0.01);
        }
        // Every visible shape of the scene stays inside the preview glass.
        let mut clip: Option<crate::state::Rect> = None;
        for d in &layout.draw[layout.settings_sidebar_range.clone()] {
            if let Draw::Clip(c) = d {
                clip = *c;
            }
            if let Draw::Shape(r, ..)
            | Draw::DiagonalGradient(r, ..)
            | Draw::RoundedGradient(r, ..) = d
            {
                let (left, right) = clip.map_or((r.x, r.x + r.w), |c| {
                    (r.x.max(c.x), (r.x + r.w).min(c.x + c.w))
                });
                if right <= left {
                    continue;
                }
                assert!(left >= 84. && right <= 784., "{name}: {r:?}");
                assert!(r.y >= 184. && r.y + r.h <= 184. + 788., "{name}: {r:?}");
            }
        }
    }
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), crate::state::SECTION_COUNT);
}

#[test]
fn settings_v2_back_is_within_left_glass_panel() {
    let mut state = ready();
    state.open_settings();
    state.focus = Target::Sidebar(0);
    state.activate();
    state.preferences.reduced_motion = true;
    let layout = scene(&state);
    let button = layout
        .controls
        .iter()
        .find(|c| c.target == Target::SettingsBack)
        .unwrap();
    assert_eq!(
        (button.rect.x, button.rect.y, button.rect.w, button.rect.h),
        (108., 208., 56., 56.)
    );
    assert!(button.rect.x >= 84. + 24. && button.rect.y >= 184. + 24.);
    assert!(button.rect.x + button.rect.w <= 84. + 700. - 24.);
    assert!(button.rect.y + button.rect.h <= 184. + 568. - 24.);
}

#[test]
fn settings_v2_back_does_not_cover_wallpaper_thumbnails_or_category_count() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open_settings();
    state.section = 1;
    state.settings_level = SettingsLevel::Section;
    let frame = scene(&state);
    let back = frame
        .controls
        .iter()
        .find(|c| c.target == Target::SettingsBack)
        .unwrap()
        .rect;
    let images: Vec<_> = frame
        .draw
        .iter()
        .filter_map(|d| match d {
            crate::renderer::Draw::Image(path, rect, _, _)
                if path.contains("video-thumbnails/") =>
            {
                Some(rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 6);
    assert!(images.iter().all(|r| r.y >= back.y + back.h + 8.));
    state.settings_level = SettingsLevel::WallpaperCategory(0);
    let frame = scene(&state);
    let back = frame
        .controls
        .iter()
        .find(|c| c.target == Target::SettingsBack)
        .unwrap()
        .rect;
    let count = frame
        .draw
        .iter()
        .find_map(|d| match d {
            crate::renderer::Draw::Text(label, rect, _, _, _) if label == "23 of 23 selected" => {
                Some(rect)
            }
            _ => None,
        })
        .unwrap();
    assert!(count.x >= back.x + back.w + 8.);
}

#[test]
fn settings_revision_select_all_is_56px_centered_and_inside_panel() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open_settings();
    state.settings_level = SettingsLevel::WallpaperCategory(0);
    let frame = scene(&state);
    let select = frame
        .controls
        .iter()
        .find(|c| c.target == Target::VideoSelectAll(0))
        .expect("Select All button")
        .rect;
    assert_eq!(select.y, 208.);
    assert_eq!(select.h, 56.);
    assert!(select.y + select.h <= 992.);
    let text = frame
        .draw
        .iter()
        .find_map(|d| match d {
            crate::renderer::Draw::Text(s, r, _, _, center)
                if s == "Deselect All" || s == "Select All" =>
            {
                assert!(*center);
                Some(r)
            }
            _ => None,
        })
        .expect("Select All label");
    assert!((text.y + text.h / 2. - (select.y + select.h / 2.)).abs() <= 2.);
}

#[test]
fn settings_inputs_group_connected_first_without_phantom_gap() {
    let mut state = ready();
    state.open_settings();
    state.section = crate::state::INPUTS_SECTION;
    state.settings_level = crate::state::SettingsLevel::Section;
    state.preferences.reduced_motion = true;
    let layout = scene(&state);
    let mut rows = layout
        .controls
        .iter()
        .filter(|c| matches!(c.target, Target::InputMode(_)))
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
    assert_eq!(rows.len(), state.inventory.inputs.len());
    assert!(
        rows.iter()
            .all(|r| r.rect.h == 104. && r.rect.x == 864. && r.rect.w == 940.)
    );
    assert!(layout.draw.iter().any(|d| matches!(d,
        crate::renderer::Draw::Text(text,_,_,_,_) if text=="CONNECTED")));
}

#[test]
fn settings_shared_horizontal_edges_match_home_and_apps() {
    let mut state = ready();
    state.open_settings();
    state.preferences.reduced_motion = true;
    let rendered = scene(&state);
    let glass = rendered
        .draw
        .iter()
        .filter_map(|d| {
            if let crate::renderer::Draw::Shape(r, rad, _, color) = d
                && *rad == 28.
                && r.y == 184.
                && color[3] > 0.3
            {
                return Some(*r);
            }
            None
        })
        .collect::<Vec<_>>();
    assert_eq!(glass.len(), 2);
    assert_eq!(glass[0].x, crate::state::HOME_STRIP_LEFT);
    assert_eq!(glass[1].x + glass[1].w, crate::state::HOME_STRIP_RIGHT);
}
#[test]
fn video_sources_and_categories_have_distinct_pointer_hitboxes() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open_settings();
    state.focus = Target::Sidebar(1);
    state.activate();
    state.focus = Target::WallpaperMenu(2);
    state.activate();
    let controls = scene(&state).controls;
    assert!(controls.iter().any(|r| r.target == Target::VideoSource(1)));
    assert!(controls.iter().any(|r| r.target == Target::VideoGroup(0)));
    let before = state.video_selected_count();
    state.pointer_focus(Target::VideoSource(1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.video_selected_count() < before);
    state.pointer_focus(Target::VideoGroup(0));
    assert!(state.activate().is_empty());
    assert_eq!(state.settings_level, SettingsLevel::WallpaperCategory(0));
    let clip = crate::video_catalog::groups(0)[0].2[0];
    // With the video wallpaper on, OK chooses the clips that play.
    state.preferences.background = "video".into();
    state.focus = Target::VideoPick(clip);
    let before_clip = state
        .preferences
        .video_excluded
        .contains(&crate::video_catalog::all()[clip].id);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_ne!(
        before_clip,
        state
            .preferences
            .video_excluded
            .contains(&crate::video_catalog::all()[clip].id)
    );
}

#[test]
fn settings_root_six_rows_have_symmetric_32px_inner_padding() {
    let mut state = ready();
    state.open_settings();
    state.preferences.reduced_motion = true;
    let layout = scene(&state);
    let panels = layout
        .draw
        .iter()
        .filter_map(crate::view::tvos_settings_view::backdrop_rect)
        .collect::<Vec<_>>();
    assert_eq!(panels.len(), 6);
    // 32 px above the first row and under the last, 80 px rows, 12 px between them.
    let rows = crate::state::SECTION_COUNT as f32;
    let height = 2. * 32. + rows * 80. + (rows - 1.) * 12.;
    assert!(panels.iter().all(|r| (r.h - height).abs() < 0.01));
    let last = layout
        .controls
        .iter()
        .find(|c| c.target == Target::Sidebar(5))
        .unwrap();
    assert!((last.rect.y + last.rect.h + 32. - (184. + height)).abs() < 0.01);
}
#[test]
fn settings_backdrops_stay_in_place_during_content_cascade_and_height_change() {
    use crate::state::SettingsLevel;
    use std::time::{Duration, Instant};
    let mut state = ready();
    state.open_settings();
    state.preferences.reduced_motion = false;
    let old_scene = scene(&state);
    state.last_body = old_scene.draw[old_scene.body_range.clone()].to_vec();
    state.settings_level = SettingsLevel::Section;
    state.section = 0;
    let old = old_scene.draw[old_scene.settings_panel_range.clone()].to_vec();
    state.previous_panel_layer = Some((old, Instant::now() - Duration::from_millis(100), true));
    state.panel_started = Some(Instant::now() - Duration::from_millis(100));
    let changed = scene(&state);
    let panels = changed.draw[changed.settings_panel_range.clone()]
        .iter()
        .filter_map(crate::view::tvos_settings_view::backdrop_rect)
        .collect::<Vec<_>>();
    assert_eq!(panels.len(), 6);
    for r in panels {
        assert!(r.y == 184. || r.y == 192.);
        assert!(r.x == crate::state::HOME_STRIP_LEFT || r.x == 832.);
        assert!(
            r.h < 696. && r.h > 568.,
            "height should ease between pages: {}",
            r.h
        );
    }
    let background_count = changed
        .draw
        .iter()
        .filter_map(crate::view::tvos_settings_view::backdrop_rect)
        .count();
    assert_eq!(background_count, 6);
}
#[test]
fn focused_connected_input_keeps_prefix_readable_and_green_status() {
    let mut state = ready();
    state.open_settings();
    state.section = crate::state::INPUTS_SECTION;
    state.settings_level = crate::state::SettingsLevel::Section;
    state.preferences.reduced_motion = true;
    state.inventory.inputs[0].title = "PC".into();
    state.focus = Target::InputMode(state.inventory.inputs[0].id.clone());
    let layout = scene(&state);
    let mut found_prefix = false;
    let mut found_green = false;
    for d in &layout.draw {
        if let crate::renderer::Draw::Text(value, rect, _, color, _) = d {
            if value == "HDMI 1 · " {
                found_prefix = true;
                assert_eq!(rect.x, 896.);
                assert!(color[0] < 0.4 && color[1] < 0.4 && color[2] < 0.4);
            }
            if value == "Connected" {
                found_green = true;
                assert!(
                    (color[0] - 48. / 255.).abs() < 0.01 && (color[1] - 209. / 255.).abs() < 0.01
                );
            }
        }
    }
    assert!(found_prefix && found_green);
}

#[test]
fn accent_preferences_default_is_backwards_compatible_and_persists() {
    let mut prefs = Preferences::default();
    // The default look is the default: Citrus gradient everywhere.
    assert_eq!(prefs.accent.id, "Citrus");
    assert_eq!(prefs.accent.kind, "gradient");
    assert!(prefs.accent.use_focus && prefs.accent.use_nav && prefs.accent.use_headline);
    prefs.accent.choose(8);
    assert_eq!(prefs.accent.id, "Aurora");
    prefs.accent.use_focus = true;
    prefs.accent.use_nav = true;
    prefs.accent.use_headline = true;
    let stored = serde_json::to_string(&prefs).unwrap();
    assert!(stored.contains("\"accent\""));
    let loaded: Preferences = serde_json::from_str(&stored).unwrap();
    assert_eq!(loaded.accent.id, "Aurora");
    assert_eq!(loaded.accent.colors(), (0xA978FF, 0x3FA2FF));
    assert!(loaded.accent.use_focus && loaded.accent.use_nav && loaded.accent.use_headline);
    let mut old = serde_json::to_value(prefs).unwrap();
    old.as_object_mut().unwrap().remove("accent");
    let migrated: Preferences = serde_json::from_value(old).unwrap();
    assert_eq!(migrated.accent.id, "Citrus");
    assert!(migrated.accent.use_focus);
}
#[test]
fn appearance_has_four_eight_color_rows_and_three_toggles() {
    let mut state = ready();
    legacy_look(&mut state.preferences);
    state.open_settings();
    state.section = crate::state::APPEARANCE_SECTION;
    state.settings_level = crate::state::SettingsLevel::Section;
    state.focus = Target::AccentChoice(7);
    state.preferences.reduced_motion = true;
    let rendered = scene(&state);
    assert_eq!(
        rendered
            .controls
            .iter()
            .filter(|r| matches!(r.target, Target::AccentChoice(_)))
            .count(),
        16
    );
    assert_eq!(
        rendered
            .controls
            .iter()
            .filter(|r| matches!(r.target, Target::AccentOption(_)))
            .count(),
        3
    );
    assert_eq!(
        rendered
            .draw
            .iter()
            .filter(|d| matches!(d, crate::renderer::Draw::DiagonalGradient(_, _, _, _)))
            .count(),
        8
    );
    state.focus = Target::AccentChoice(8);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.accent.id, "Aurora");
    state.focus = Target::AccentOption(0);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.accent.use_focus);
}
#[test]
fn appearance_navigation_preserves_root_position_and_back() {
    let mut state = ready();
    state.open_settings();
    state.preferences.reduced_motion = true;
    state.focus = Target::Sidebar(1);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(
        state.focus,
        Target::Sidebar(crate::state::APPEARANCE_SECTION)
    );
    state.activate();
    assert_eq!(state.focus, Target::AccentChoice(7));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::AccentChoice(15));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::AccentOption(0));
    state.back();
    assert_eq!(
        state.focus,
        Target::Sidebar(crate::state::APPEARANCE_SECTION)
    );
}

#[test]
fn appearance_left_direction_never_navigates_back() {
    use crate::state::{APPEARANCE_SECTION, SettingsLevel};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open_settings();
    state.section = APPEARANCE_SECTION;
    state.settings_level = SettingsLevel::Section;
    state.focus = Target::AccentChoice(7);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::AccentChoice(6));
    state.focus = Target::AccentChoice(0);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::SettingsBack);
    state.focus = Target::AccentChoice(8);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::SettingsBack);
    state.focus = Target::AccentOption(0);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::SettingsBack);
    state.focus = Target::SettingsBack;
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Root);
    assert_eq!(state.focus, Target::Sidebar(APPEARANCE_SECTION));
}
#[test]
fn bright_accent_navigation_uses_dark_ink() {
    let dark = crate::view::contrast_text_for_accent(0xC6FF00, 0x00D5FF);
    assert!(dark[0] < 0.15 && dark[1] < 0.15 && dark[2] < 0.15);
    let bright = crate::view::contrast_text_for_accent(0xFFFFFF, 0xFFFFFF);
    assert!(bright[0] < 0.15);
    let pale_blue = crate::view::contrast_text_for_accent(0x64D2FF, 0x0A84FF);
    assert!(pale_blue[0] < 0.15);
}
#[test]
fn gradient_focus_ring_uses_two_color_native_border() {
    use crate::state::{APPEARANCE_SECTION, SettingsLevel};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.preferences.accent.choose(12); // 8 solids + Citrus gradient index 4
    state.preferences.accent.use_focus = true;
    state.open_settings();
    state.focus = Target::Sidebar(APPEARANCE_SECTION);
    let rendered = scene(&state);
    // The focused Settings row is one solid accent gradient fill (no outline).
    assert!(
        rendered
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::DiagonalGradient(_, _, _, _)))
    );
    assert_eq!(state.preferences.accent.colors(), (0xFFE94A, 0x3FD3FF));
    state.settings_level = SettingsLevel::Section;
    state.section = APPEARANCE_SECTION;
    let scene = scene(&state);
    let swatches = scene
        .controls
        .iter()
        .filter(|r| matches!(r.target, Target::AccentChoice(_)))
        .count();
    assert_eq!(swatches, 16);
}

#[test]
fn typography_all_pages_use_semantic_tv_scale() {
    use crate::renderer::Draw;
    let scale = [25., 29., 31., 38., 52., 108.];
    let mut state = ready();
    legacy_look(&mut state.preferences);
    for page in 0..3 {
        state.open(page);
        let scene = scene(&state);
        let mut seen = 0;
        // Settings illustrations scale their own fixed-size type with the scene.
        let art = if scene.settings_sidebar_key != 0 {
            scene.settings_sidebar_range.clone()
        } else {
            0..0
        };
        for (index, command) in scene.draw.into_iter().enumerate() {
            if art.contains(&index) {
                continue;
            }
            if let Draw::Text(_, rect, style, _, _) = command {
                // Home widgets are deliberately denser TV type: their 18–84px
                // hierarchy keeps six hourly columns and price rows whole.
                // The zone is grid columns 4–6 with the text line above it.
                let weather = page == 0
                    && rect.x >= crate::state::HOME_STRIP_LEFT + 3. * crate::state::HOME_TILE_PITCH
                    && rect.y >= 168. - state.scroll
                    && rect.y <= 640. - state.scroll;
                // The caption under a focused header circle is deliberately small.
                let circle_caption = rect.y >= 112. && rect.y < 160. && rect.x > 1200.;
                if circle_caption {
                    assert!(style.size >= 19.);
                    continue;
                }
                // The Home headline (Classic greeting or weather phrase) is a display
                // element sized by the phrase engine to fit two lines beside the widgets.
                if page == 0 && style.display == Some(true) {
                    continue;
                }
                // Header clock (as tall as the navigation pill) and the date
                // beside it, which steps down to fit before the navigation.
                if rect.y < 112. && rect.x < 760. {
                    assert!(style.size >= 21.);
                    continue;
                }
                if weather {
                    assert!(
                        (18. ..=84.).contains(&style.size),
                        "weather text must stay legible: {}",
                        style.size
                    );
                } else {
                    // Small labels keep their own size from the 18 px floor.
                    assert!(
                        scale.contains(&style.size) || (18. ..27.).contains(&style.size),
                        "page {page}: {}",
                        style.size
                    );
                }
                assert!(style.weight >= 500, "page {page}: {}", style.weight);
                seen += 1;
            }
        }
        assert!(seen > 0, "page {page} contains no text");
    }
}

#[test]
fn independent_fonts_roundtrip_preserves_preferences_and_limits() {
    use crate::typography::{HeadingFont, TextFont};
    let mut original = serde_json::to_value(Preferences::default()).unwrap();
    original["heading_font"] = json!("unbounded");
    original["text_font"] = json!("golostext");
    original["heading_size_pct"] = json!(110);
    original["text_size_pct"] = json!(90);
    original["hidden"] = json!(["com.example.hidden"]);
    original["input_names"] = json!({"hdmi1":"BEAST","hdmi2":"Apple TV"});
    let p: Preferences = serde_json::from_value(original.clone()).unwrap();
    assert_eq!(p.heading_font, HeadingFont::Unbounded);
    assert_eq!(p.text_font, TextFont::Golostext);
    assert_eq!(p.heading_size_pct, 110);
    let saved = serde_json::to_value(p).unwrap();
    assert_eq!(saved["hidden"], original["hidden"]);
    assert_eq!(saved["input_names"], original["input_names"]);
    assert_eq!(saved["heading_font"], "unbounded");
    assert_eq!(saved["text_font"], "golostext");
}
#[test]
fn appearance_has_independent_font_lists_and_clipped_scroll() {
    use crate::state::{APPEARANCE_SECTION, SettingsLevel};
    use crate::typography::{HeadingFont, TextFont};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open_settings();
    state.focus = Target::Sidebar(APPEARANCE_SECTION);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    let rendered = scene(&state);
    assert!(
        rendered
            .controls
            .iter()
            .any(|c| c.target == Target::HeadingFontOpen)
    );
    assert!(
        rendered
            .controls
            .iter()
            .any(|c| c.target == Target::TextFontOpen)
    );
    assert!(
        rendered
            .controls
            .iter()
            .any(|c| c.target == Target::HeadingSize)
    );
    assert!(
        rendered
            .controls
            .iter()
            .any(|c| c.target == Target::TextSize)
    );
    assert_eq!(
        rendered
            .controls
            .iter()
            .filter(|c| matches!(c.target, Target::AccentChoice(_)))
            .count(),
        16
    );
    state.focus = Target::HeadingFontOpen;
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::HeadingFonts);
    let rendered = scene(&state);
    assert_eq!(
        rendered
            .controls
            .iter()
            .filter(|c| matches!(c.target, Target::HeadingFontPick(_)))
            .count(),
        HeadingFont::ALL.len()
    );
    state.focus = Target::HeadingFontPick(2);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.heading_font, HeadingFont::Unbounded);
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::HeadingFontOpen);
    state.focus = Target::TextFontOpen;
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::TextFonts);
    assert_eq!(
        scene(&state)
            .controls
            .iter()
            .filter(|c| matches!(c.target, Target::TextFontPick(_)))
            .count(),
        TextFont::ALL.len()
    );
    state.focus = Target::TextFontPick(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.text_font, TextFont::Manrope);
    state.back();
    assert_eq!(state.focus, Target::TextFontOpen);
    state.focus = Target::HeadingSize;
    state.preferences.heading_size_pct = 170;
    state.activate();
    assert_eq!(state.preferences.heading_size_pct, 85);
    state.focus = Target::TextSize;
    state.preferences.text_size_pct = 150;
    state.activate();
    assert_eq!(state.preferences.text_size_pct, 90);
}
#[test]
fn appearance_approved_2240_palette_and_spacing() {
    use crate::model::{ACCENT_GRADIENTS, ACCENT_SOLIDS};
    let reference_solids = [
        0x4D9DF7, 0x7F7DE8, 0xC77FEA, 0xF2677F, 0xF5B04A, 0x5CCB79, 0x7FCDEB, 0xF2F2F5,
    ];
    let reference_gradients = [
        (0xA978FF, 0x3FA2FF),
        (0xF95B7D, 0xFAB942),
        (0x46E5AF, 0x42ADF1),
        (0xF760A8, 0xFCBB97),
        (0xFFE94A, 0x3FD3FF),
        (0xEC447B, 0x8E54DC),
        (0xFAD750, 0xF79445),
        (0xF7F8FA, 0x9EABBA),
    ];
    assert_eq!(ACCENT_SOLIDS.map(|(_, color)| color), reference_solids);
    assert_eq!(
        ACCENT_GRADIENTS.map(|(_, a, b)| (a, b)),
        reference_gradients
    );
    let mut state = ready();
    state.open_settings();
    state.section = crate::state::APPEARANCE_SECTION;
    state.settings_level = crate::state::SettingsLevel::Section;
    let scene = scene(&state);
    let right = 832.;
    let top = 184.;
    let safe = 808.;
    assert!(scene.draw.iter().any(
        |d| matches!(d,crate::renderer::Draw::Clip(Some(r)) if r.x>=right && r.y>=top && r.h<=safe)
    ));
}
#[test]
fn nav_labels_do_not_use_heading_font_by_size() {
    let mut state = ready();
    state.open(0);
    let scene = scene(&state);
    for draw in &scene.draw {
        if let crate::renderer::Draw::Text(label, _, style, _, _) = draw
            && [
                "Home",
                "Apps",
                "Settings",
                "Next video",
                "Video gallery",
                "Netflix",
            ]
            .contains(&label.as_str())
        {
            assert_eq!(
                style.display,
                Some(false),
                "interactive label {label} is display"
            );
        }
    }
}

#[test]
fn upgraded_2240_preserves_original_approved_palette() {
    let mut state = ready();
    state.preferences.accent.kind = "gradient".into();
    state.preferences.accent.id = "Citrus".into();
    state.preferences.accent.normalized();
    assert_eq!(state.preferences.accent.colors(), (0xFFE94A, 0x3FD3FF));
    assert_eq!(crate::model::ACCENT_SOLIDS.len(), 8);
    assert_eq!(crate::model::ACCENT_GRADIENTS.len(), 8);
}

#[test]
fn ui_resolution_modes_are_bounded_and_persisted() {
    use crate::model::{Preferences, UiResolution};
    assert_eq!(
        UiResolution::OFFERED,
        [UiResolution::Auto, UiResolution::Uhd, UiResolution::Hd]
    );
    assert_eq!(UiResolution::Auto.pixels(), crate::raster::Size::UHD);
    assert_eq!(
        UiResolution::Qhd.pixels(),
        crate::raster::Size::new(2560, 1440)
    );
    assert_eq!(UiResolution::Hd.pixels(), crate::raster::Size::HD);
    assert_eq!(UiResolution::Uhd.lower(), UiResolution::Qhd);
    assert_eq!(UiResolution::Qhd.lower(), UiResolution::Hd);
    assert_eq!(UiResolution::Hd.lower(), UiResolution::Hd);
    let mut prefs = Preferences::default();
    assert_eq!(prefs.ui_resolution, UiResolution::Hd);
    assert_eq!(prefs.auto_ui_cap, UiResolution::Uhd);
    assert_eq!(prefs.resolved_ui_size(), crate::raster::Size::HD);
    // Auto still steps down through 1440p.
    prefs.ui_resolution = UiResolution::Auto;
    assert_eq!(prefs.ui_resolution_value(), "Auto · 4K");
    prefs.auto_ui_cap = UiResolution::Qhd;
    assert_eq!(prefs.ui_resolution_value(), "Auto · 1440p");
    assert_eq!(prefs.resolved_ui_size(), UiResolution::Qhd.pixels());
    prefs.ui_resolution = UiResolution::Hd;
    assert_eq!(prefs.resolved_ui_size(), crate::raster::Size::HD);
    let encoded = serde_json::to_string(&prefs).unwrap();
    let restored: Preferences = serde_json::from_str(&encoded).unwrap();
    assert_eq!(restored.ui_resolution, UiResolution::Hd);
    assert_eq!(restored.auto_ui_cap, UiResolution::Qhd);
    let legacy: Preferences = serde_json::from_str("{}").unwrap();
    assert_eq!(legacy.resolved_ui_size(), crate::raster::Size::HD);
}

#[test]
fn a_saved_1440p_choice_becomes_1080p_and_autos_step_stays() {
    use crate::model::UiResolution;
    let directory =
        std::env::temp_dir().join(format!("splendid-ui-resolution-{}", std::process::id()));
    let path = directory.join("preferences.json");
    std::fs::create_dir_all(&directory).unwrap();
    let write = |choice: &str, broken: bool| {
        let mut saved = serde_json::to_value(Preferences::default()).unwrap();
        saved["ui_resolution"] = json!(choice);
        saved["auto_ui_cap"] = json!("1440p");
        if broken {
            saved["heading_font"] = json!("a-font-from-a-newer-build");
        }
        let bytes = serde_json::to_vec(&saved).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        bytes
    };
    let file =
        || -> serde_json::Value { serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap() };

    // Chosen by hand in an older build, in a file this build reads whole or only in part.
    for broken in [false, true] {
        let bytes = write("1440p", broken);
        let (mut preferences, note) = storage::load_or_recover(&path);
        assert_eq!(note.is_some(), broken);
        assert_eq!(preferences.ui_resolution, UiResolution::Hd);
        assert_eq!(preferences.ui_resolution_value(), "1080p");
        assert_eq!(preferences.resolved_ui_size(), crate::raster::Size::HD);
        assert_eq!(preferences.auto_ui_cap, UiResolution::Qhd);
        // Reading writes nothing; the next save, for whatever reason, says 1080p.
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        preferences.show_seconds = !preferences.show_seconds;
        storage::save(&path, &preferences).unwrap();
        assert_eq!(file()["ui_resolution"], json!("1080p"));
        assert_eq!(file()["auto_ui_cap"], json!("1440p"));
        let (again, _) = storage::load_or_recover(&path);
        assert_eq!(again.ui_resolution, UiResolution::Hd);
        assert_eq!(again.auto_ui_cap, UiResolution::Qhd);
    }

    // Auto that had stepped down to 1440p, and 4K, stay as they were.
    for (choice, value, size) in [
        ("auto", "Auto · 1440p", UiResolution::Qhd.pixels()),
        ("4k", "4K", crate::raster::Size::UHD),
    ] {
        write(choice, false);
        let preferences = storage::load(&path).unwrap();
        assert_eq!(preferences.ui_resolution_value(), value);
        assert_eq!(preferences.resolved_ui_size(), size);
        storage::save(&path, &preferences).unwrap();
        assert_eq!(file()["ui_resolution"], json!(choice));
        assert_eq!(file()["auto_ui_cap"], json!("1440p"));
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn ui_resolution_selection_back_restores_appearance_and_remote_navigation() {
    use crate::model::UiResolution;
    use crate::state::{APPEARANCE_SECTION, SettingsLevel};
    let mut state = ready();
    legacy_look(&mut state.preferences);
    state.preferences.reduced_motion = true;
    state.open_settings();
    state.focus = Target::Sidebar(APPEARANCE_SECTION);
    state.activate();
    let appearance = scene(&state);
    assert!(
        appearance
            .controls
            .iter()
            .any(|c| c.target == Target::UiResolutionOpen)
    );
    state.focus = Target::UiResolutionOpen;
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::UiResolution);
    assert_eq!(state.focus, Target::UiResolutionPick(0));
    let choices = scene(&state);
    assert_eq!(
        choices
            .controls
            .iter()
            .filter(|c| matches!(c.target, Target::UiResolutionPick(_)))
            .count(),
        3
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::UiResolutionPick(1));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::UiResolutionPick(2));
    // Down stops on the last choice.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::UiResolutionPick(2));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.ui_resolution, UiResolution::Hd);
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::UiResolutionOpen);
    // Opened again, the list starts on the choice made.
    state.activate();
    assert_eq!(state.focus, Target::UiResolutionPick(2));
    state.back();
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Root);
    assert_eq!(state.focus, Target::Sidebar(APPEARANCE_SECTION));
}

#[test]
fn ui_resolution_list_names_the_auto_row() {
    use crate::model::UiResolution;
    use crate::renderer::Draw;
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open_settings();
    state.focus = Target::UiResolutionOpen;
    state.activate();
    for (chosen, step, auto_row, now) in [
        (UiResolution::Hd, UiResolution::Uhd, "Auto", "Now 1080p"),
        (UiResolution::Uhd, UiResolution::Qhd, "Auto", "Now 4K"),
        (
            UiResolution::Auto,
            UiResolution::Uhd,
            "Auto · 4K",
            "Now Auto · 4K",
        ),
        (
            UiResolution::Auto,
            UiResolution::Qhd,
            "Auto · 1440p",
            "Now Auto · 1440p",
        ),
    ] {
        state.preferences.ui_resolution = chosen;
        state.preferences.auto_ui_cap = step;
        let list = scene(&state);
        // Each row's texts: its name, then the check mark on the choice made.
        let rows: Vec<Vec<&str>> = list
            .controls
            .iter()
            .filter(|c| matches!(c.target, Target::UiResolutionPick(_)))
            .map(|c| {
                list.draw
                    .iter()
                    .filter_map(|d| match d {
                        Draw::Text(text, rect, ..) if c.rect.contains(rect.x, rect.y) => {
                            Some(text.as_str())
                        }
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        let names: Vec<&str> = rows.iter().map(|row| row[0]).collect();
        assert_eq!(names, [auto_row, "4K (3840×2160)", "1080p (1920×1080)"]);
        for (row, choice) in rows.iter().zip(UiResolution::OFFERED) {
            assert_eq!(row.contains(&"✓"), choice == chosen, "{row:?}");
        }
        assert!(texts(&state).iter().any(|text| text == now), "{now}");
    }
}

#[test]
fn nunito_heading_and_body_are_independent_and_live() {
    use crate::typography::{HeadingFont, TextFont};
    let mut state = ready();
    state.preferences.heading_font = HeadingFont::Nunito;
    state.preferences.text_font = TextFont::Inter;
    assert_eq!(state.preferences.heading_font.name(), "Nunito");
    assert!(HeadingFont::ALL.contains(&HeadingFont::Nunito));
    assert!(TextFont::ALL.contains(&TextFont::Nunito));
    assert!(HeadingFont::Nunito.scale() >= 0.9 && HeadingFont::Nunito.scale() <= 1.14);
    let prefs = serde_json::to_string(&state.preferences).unwrap();
    assert!(prefs.contains("\"heading_font\":\"nunito\""));
    state.preferences.text_font = TextFont::Nunito;
    assert_eq!(state.preferences.text_font.id(), "nunito");
}

#[test]
fn large_weather_heading_wraps_at_most_twice_and_pushes_favorites_below_subtitle() {
    use crate::renderer::Draw;
    use crate::weather_phrases::{Category, Phrase};
    let mut state = ready();
    state.preferences.greeting_style = crate::weather_phrases::GreetingStyle::Rude;
    state.preferences.reduced_motion = true;
    state.preferences.heading_size_pct = 170;
    state.preferences.text_size_pct = 150;
    state.rude_weather.current = Some(Phrase {
        category: Category::Cloudy,
        title: "Another ridiculous grey weather headline with several words".into(),
        subtitle: "Nothing is cooperating today".into(),
    });
    let rendered = scene(&state);
    let mut heading_lines: Vec<f32> = Vec::new();
    let mut subtitle_bottom = 0.0f32;
    let mut favorites_y = None;
    for draw in rendered.draw {
        if let Draw::Text(ref label, rect, style, _, _) = draw {
            if label == "Another "
                || label == "ridiculous "
                || label == "grey "
                || label == "weather "
                || label == "headline "
                || label == "with "
                || label == "several "
                || label == "words"
            {
                if !heading_lines.iter().any(|&y| (y - rect.y).abs() < 0.5) {
                    heading_lines.push(rect.y);
                }
                assert!(style.display == Some(true));
            }
            if label == "today" {
                subtitle_bottom = rect.y + rect.h;
            }
            if label == "Favorite apps" {
                favorites_y = Some(rect.y);
            }
        }
    }
    assert!(!heading_lines.is_empty(), "Rude headline is visible");
    assert!(
        heading_lines.len() <= 2,
        "Rude headline must fit two lines: {heading_lines:?}"
    );
    assert!(subtitle_bottom > heading_lines.iter().copied().fold(0.0f32, f32::max));
    assert!(favorites_y.expect("Favorites") >= subtitle_bottom + 2.);
}
#[test]
fn heading_text_size_bounds_keep_new_upper_limits_after_prefs_roundtrip() {
    let mut prefs = Preferences {
        heading_size_pct: 255,
        text_size_pct: 255,
        ..Default::default()
    };
    prefs.sanitize();
    assert_eq!(prefs.heading_size_pct, 170);
    assert_eq!(prefs.text_size_pct, 150);
    let stored = serde_json::to_string(&prefs).unwrap();
    let loaded: Preferences = serde_json::from_str(&stored).unwrap();
    assert_eq!(loaded.heading_size_pct, 170);
    assert_eq!(loaded.text_size_pct, 150);
}

/// The pre-25.10 defaults that many layout tests were written against.
fn legacy_look(prefs: &mut Preferences) {
    prefs.accent = crate::model::Accent {
        kind: "solid".into(),
        id: "White".into(),
        use_focus: false,
        use_nav: false,
        use_headline: false,
    };
    prefs.heading_font = crate::typography::HeadingFont::Archivo;
    prefs.text_font = crate::typography::TextFont::Inter;
    prefs.heading_size_pct = 100;
    prefs.text_size_pct = 100;
    prefs.phrase_subtitle_pct = 100;
    prefs.ui_resolution = crate::model::UiResolution::Auto;
}

#[test]
fn leaving_a_scrolled_stack_row_glides_home_with_one_small_swing() {
    use crate::state::{STACK_RETURN_DELAY, STACK_RETURN_TIME, stack_return_curve};
    for offset in [300., 1200., 5000.] {
        assert_eq!(stack_return_curve(offset, STACK_RETURN_DELAY * 0.5), offset);
        let mid = stack_return_curve(offset, STACK_RETURN_DELAY + 0.15);
        assert!(mid > 0. && mid < offset);
        let lowest = (0..400)
            .map(|i| stack_return_curve(offset, i as f32 * STACK_RETURN_TIME / 400.))
            .fold(f32::MAX, f32::min);
        assert!(
            lowest < 0. && lowest > -41. && lowest > -offset * 0.05,
            "overshoot {lowest}"
        );
        let end = stack_return_curve(offset, STACK_RETURN_TIME - 0.01);
        assert!(end.abs() < 4., "settled {end}");
        const { assert!(STACK_RETURN_TIME <= 0.45) };
        // One swing only: once it starts coming back it never turns again.
        let samples: Vec<f32> = (0..=400)
            .map(|i| stack_return_curve(offset, i as f32 * STACK_RETURN_TIME / 400.))
            .collect();
        let turns = samples
            .windows(3)
            .filter(|w| (w[1] - w[0]) * (w[2] - w[1]) < 0.)
            .count();
        assert_eq!(turns, 1, "wobble");
        assert_eq!(stack_return_curve(offset, STACK_RETURN_TIME + 0.01), 0.);
    }
}

#[test]
fn stack_card_opens_title_card_and_back_returns_to_the_card() {
    use crate::media::{Detail, PlayRequest};
    use crate::stacks::{StackConfig, StackItem};
    let mut state = ready();
    state.preferences.stacks = vec![StackConfig {
        source: "jellyfin".into(),
        ..Default::default()
    }];
    state.stack_items = vec![
        (1..=3)
            .map(|id| StackItem {
                title: format!("Film {id}"),
                poster: None,
                id,
            })
            .collect(),
    ];
    state.focus = Target::StackCard(0, 1);
    assert_eq!(state.activate(), vec![Effect::MediaDetails(2)]);
    assert!(state.movie.is_some());
    assert_eq!(state.focus, Target::MoviePlay);
    state.movie_details(Detail {
        id: 2,
        title: "Film 2".into(),
        subtitles: vec![("English".into(), "http://x/en.srt".into())],
        qualities: vec!["1080p".into(), "720p".into()],
        ..Default::default()
    });
    // The card is drawn on top and takes every control.
    let targets: Vec<Target> = controls(&state).into_iter().map(|c| c.target).collect();
    assert!(targets.contains(&Target::MovieClose));
    assert!(!targets.iter().any(|t| matches!(t, Target::StackCard(..))));
    // The pickers sit in Play's row; OK opens the subtitles panel.
    state.direction(Direction::Right, &[]);
    assert_eq!(state.focus, Target::MoviePill(1));
    state.activate();
    assert_eq!(state.focus, Target::MovieOption(0));
    state.direction(Direction::Down, &[]);
    state.activate();
    assert_eq!(state.focus, Target::MoviePill(1));
    state.direction(Direction::Down, &[]);
    assert_eq!(
        state.activate(),
        vec![Effect::MediaPlay(PlayRequest {
            id: 2,
            episode: None,
            quality: None,
            subtitle: Some("English".into()),
        })]
    );
    // More like this lists the other cards of the row.
    state.direction(Direction::Down, &[]);
    assert_eq!(state.focus, Target::MovieSimilar(0));
    state.back();
    assert!(state.movie.is_none());
    assert_eq!(state.focus, Target::StackCard(0, 1));
}

#[test]
fn title_card_waits_for_details_then_comes_in_without_the_stand_in_title() {
    use crate::media::Detail;
    use crate::renderer::Draw;
    use crate::stacks::{StackConfig, StackItem};
    let mut state = ready();
    state.preferences.stacks = vec![StackConfig {
        source: "jellyfin".into(),
        ..Default::default()
    }];
    state.stack_items = vec![vec![StackItem {
        title: "Фильм / Film".into(),
        poster: None,
        id: 7,
    }]];
    state.focus = Target::StackCard(0, 0);
    state.activate();
    let visible = |state: &State, text: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, Draw::Text(t, _, _, color, _) if t == text && color[3] > 0.01))
    };
    // While the details travel, the stack title ("RU / EN") never shows.
    assert!(!visible(&state, "Фильм / Film"));
    state.movie_details(Detail {
        id: 7,
        title: "Фильм".into(),
        ..Default::default()
    });
    // The details start the entrance; it ends with everything in place.
    let m = state.movie.as_mut().unwrap();
    assert!(m.shown.is_some());
    m.opened = std::time::Instant::now() - std::time::Duration::from_secs(2);
    m.shown = Some(m.opened);
    assert!(visible(&state, "Фильм"));
    assert!(!visible(&state, "Фильм / Film"));
}

#[test]
fn root_status_reads_the_homebrew_exec_reply() {
    use crate::platform::parse_root_status;
    assert_eq!(parse_root_status("noroot\n"), None);
    assert_eq!(parse_root_status(""), None);
    let status = parse_root_status(
        "root\nwake\n{\n  \"settings\": { \"homeAutoLaunch\": \"off\" },\n  \"returnValue\": true\n}\n",
    )
    .unwrap();
    assert!(status.wake);
    assert_eq!(status.home_auto_launch, Some(false));
    let status = parse_root_status("root\n").unwrap();
    assert!(!status.wake);
    assert_eq!(status.home_auto_launch, None);
}

#[test]
fn auto_input_follows_the_hdmi_picture_not_only_the_cable() {
    let reply = json!({"returnValue": true,
        "HDMI1": {"5v": "TRUE", "signal": "TRUE"},
        "HDMI2": {"5v": "TRUE", "signal": "FALSE"},
        "HDMI3": {"5v": "FALSE", "signal": "FALSE"}});
    let signals = crate::platform::parse_signals(&reply);
    assert_eq!(signals, vec![(1, true), (2, false), (3, false)]);
    let mut inputs = demo_inventory().inputs;
    assert!(crate::model::apply_signals(&mut inputs, &signals));
    let preferences = Preferences::default();
    // Both cables are plugged in; only the device sending a picture shows.
    assert!(preferences.input_visible(&inputs[0]));
    assert!(!preferences.input_visible(&inputs[1]));
    assert!(!crate::model::apply_signals(&mut inputs, &signals));
}

fn ha_entity(id: &str, name: &str, state: &str) -> crate::smart_home::Entity {
    crate::smart_home::Entity {
        id: id.into(),
        name: name.into(),
        state: state.into(),
        domain: id.split_once('.').unwrap().0.into(),
        ..Default::default()
    }
}

#[test]
fn smart_home_recommends_controls_not_maintenance_entities() {
    let mut hidden = ha_entity("switch.porch", "Porch", "on");
    hidden.hidden = true;
    let mut door = ha_entity("binary_sensor.front", "Front door", "off");
    door.device_class = "door".into();
    let useful = [
        ha_entity("light.desk", "Desk", "on"),
        ha_entity("switch.soundbar", "Sony Soundbar", "off"),
        ha_entity("camera.yard", "Yard", "idle"),
        door,
    ];
    let noise = [
        hidden,
        ha_entity("switch.led_indicator", "Mini Switch Indicator", "on"),
        ha_entity("sensor.mini_battery", "Mini Switch Battery", "88"),
        ha_entity("binary_sensor.config_dirty", "Config Dirty", "off"),
        ha_entity("light.garden", "Garden", "unavailable"),
        ha_entity("sensor.power", "Power", "12"),
    ];
    assert!(useful.iter().all(|e| e.useful()));
    assert!(noise.iter().all(|e| !e.useful()));
}

#[test]
fn smart_home_shows_one_stream_per_camera() {
    use crate::smart_home::stream_twin;
    assert_eq!(
        stream_twin("camera.garden_sd_stream").as_deref(),
        Some("camera.garden_hd_stream")
    );
    assert_eq!(stream_twin("camera.garden_hd_stream"), None);
    assert!(ha_entity("camera.garden_hd_stream", "Garden HD", "idle").useful());
    assert!(!ha_entity("camera.garden_sd_stream", "Garden SD", "idle").useful());
    let mut state = crate::state::State::new(crate::model::Preferences::default());
    state.ha_entities = vec![
        ha_entity(
            "camera.outdoor_camera_hd_stream",
            "Outdoor Camera HD Stream",
            "idle",
        ),
        ha_entity(
            "camera.outdoor_camera_sd_stream",
            "Outdoor Camera SD Stream",
            "idle",
        ),
        ha_entity(
            "camera.living_room_cam_hd_stream",
            "Living Room Cam HD Stream",
            "idle",
        ),
        ha_entity(
            "camera.living_room_cam_sd_stream",
            "Living Room Cam SD Stream",
            "idle",
        ),
    ];
    let shown: Vec<_> = state.ha_tab(1).iter().map(|e| e.id.clone()).collect();
    assert_eq!(
        shown,
        [
            "camera.living_room_cam_hd_stream",
            "camera.outdoor_camera_hd_stream"
        ]
    );
}

#[test]
fn smart_home_tab_defaults_to_recommended_and_bulk_choices() {
    use crate::state::Target;
    let mut state = crate::state::State::new(crate::model::Preferences::default());
    let mut diagnostic = ha_entity("switch.reboot", "Reboot", "off");
    diagnostic.hidden = true;
    state.ha_entities = vec![
        ha_entity("light.desk", "Desk", "on"),
        ha_entity("sensor.mini_battery", "Mini Switch Battery", "88"),
        diagnostic,
    ];
    let ids = |state: &crate::state::State| -> Vec<String> {
        state.ha_tab(0).iter().map(|e| e.id.clone()).collect()
    };
    // Hidden/diagnostic entities are not even listed; noise is listed but off.
    assert_eq!(state.ha_selection_entries(0).len(), 2);
    assert_eq!(ids(&state), vec!["light.desk"]);
    state.focus = Target::SmartBulk(0, 1);
    state.activate();
    assert_eq!(ids(&state).len(), 2);
    state.focus = Target::SmartBulk(0, 2);
    state.activate();
    assert!(ids(&state).is_empty());
    state.focus = Target::SmartBulk(0, 0);
    state.activate();
    assert_eq!(ids(&state), vec!["light.desk"]);
}

#[test]
fn smart_home_old_everything_selection_is_reset_once() {
    let mut preferences = crate::model::Preferences::default();
    preferences.smart_home.selected_entities = vec!["sensor.noise".into()];
    let state = crate::state::State::new(preferences);
    assert!(state.preferences.smart_home.selected_entities.is_empty());
    assert_eq!(state.preferences.smart_home.selection_version, 1);
    let kept = crate::state::State::new(state.preferences.clone());
    assert_eq!(kept.preferences.smart_home.selection_version, 1);
}

#[test]
fn hidden_camera_snapshot_is_blurred_small() {
    let sharp = image::RgbImage::from_fn(640, 360, |x, y| {
        if (x / 8 + y / 8) % 2 == 0 {
            image::Rgb([255, 255, 255])
        } else {
            image::Rgb([0, 0, 0])
        }
    });
    let mut jpeg = Vec::new();
    sharp
        .write_to(
            &mut std::io::Cursor::new(&mut jpeg),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    let soft = crate::smart_home::blur_snapshot(&jpeg).unwrap();
    let soft = image::load_from_memory(&soft).unwrap().to_luma8();
    assert_eq!((soft.width(), soft.height()), (480, 270));
    // The checkerboard is gone: every pixel sits near the mid grey.
    assert!(soft.pixels().all(|p| (80..=176).contains(&p.0[0])));
}

#[test]
fn unsupported_saved_media_source_is_ignored_without_losing_other_settings() {
    let saved = serde_json::json!({
        "stacks": [
            {"source": "obsolete", "collection": "popular", "name": "Old row"},
            {"source": "jellyfin", "collection": "recent", "name": "Recent media"}
        ],
        "former_account": {"unexpected": "value"},
        "luma_player": true
    });
    let mut prefs: crate::model::Preferences = serde_json::from_value(saved).unwrap();
    prefs.sanitize();
    assert_eq!(prefs.stacks.len(), 1);
    assert_eq!(prefs.stacks[0].source, "jellyfin");
    assert_eq!(prefs.stacks[0].collection, "recent");
    assert!(prefs.luma_player);
}

#[test]
fn playback_settings_cycle_and_save() {
    let mut state = ready();
    open_menu_row(&mut state, 14);
    assert_eq!(state.section, crate::state::MEDIA_SECTION);
    assert!(state.activate().is_empty());
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Playback);
    assert_eq!(state.focus, Target::PlaybackRow(0));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.playback.player,
        crate::playback::PlayerChoice::Native
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::PlaybackRow(1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.playback.intro,
        crate::playback::SkipAction::Auto
    );
    state.back();
    assert_eq!(state.focus, Target::Setting(14));
}

#[test]
fn only_jellyfin_video_goes_to_the_native_player() {
    let mut state = ready();
    let mut request = crate::player::OpenRequest::preview(crate::player::Source::Series);
    assert!(
        super::native_player_params(&state, &request).is_none(),
        "no server"
    );
    request.report = Some(crate::player::Report {
        service: "jellyfin".into(),
        base: "http://192.0.2.10:8096".into(),
        token: "token".into(),
        device_id: "device".into(),
        user_id: "user".into(),
        item: "episode".into(),
        source: "source".into(),
        session: "session".into(),
        episodes: vec![],
    });
    state.preferences.playback.recap = crate::playback::SkipAction::Auto;
    let params = super::native_player_params(&state, &request).unwrap();
    assert_eq!(params["itemId"], "episode");
    assert_eq!(params["userId"], "user");
    assert_eq!(params["positionMs"], request.resume_ms);
    assert_eq!(params["skip"]["Recap"], "Skip");
    assert_eq!(params["returnTo"], "uk.scoty.splendid");
    assert!(params["accent"]["a"].as_str().unwrap().starts_with('#'));
    let web = super::web_player_params(&state, &request);
    assert_eq!(web["skip"]["Recap"], "Skip");
    assert_eq!(web["report"]["userId"], "user");
    // Plex stays with the web player.
    request.report.as_mut().unwrap().service = "plex".into();
    assert!(super::native_player_params(&state, &request).is_none());
}

#[test]
fn the_smoothing_test_switch_only_narrows_the_sample_order() {
    use super::smoothing_order;
    // Nothing asked: 4x first, then the fallbacks, as in every normal run.
    assert_eq!(smoothing_order(false, None), [4, 2, 0]);
    assert_eq!(smoothing_order(false, Some(4)), [4, 2, 0]);
    assert_eq!(smoothing_order(false, Some(2)), [2, 0]);
    assert_eq!(smoothing_order(false, Some(0)), [0]);
    // Any other level is ignored.
    assert_eq!(smoothing_order(false, Some(3)), [4, 2, 0]);
    assert_eq!(smoothing_order(false, Some(8)), [4, 2, 0]);
    // A 4K window on the TV never multisamples, whatever is asked.
    for asked in [None, Some(4), Some(2), Some(0), Some(8)] {
        assert_eq!(smoothing_order(true, asked), [0], "{asked:?}");
    }
}

#[test]
fn a_missing_player_is_offered_in_add_ons_and_ok_installs_it() {
    use crate::packages::{PLAYER, Package, Packages, WEB_PLAYER};
    use crate::platform::PackageAction;
    let mut state = ready();
    state.packages = Packages {
        catalog: vec![
            Package {
                id: PLAYER.into(),
                title: "Splendid Player".into(),
                version: "0.12.0".into(),
                size: 14_000_000,
            },
            Package {
                id: WEB_PLAYER.into(),
                title: "Web player".into(),
                version: "0.1.0".into(),
                size: 400_000,
            },
        ],
        ..Default::default()
    };
    // Playing a Jellyfin title without the player opens its row in Settings › System › Add-ons.
    state.show_package(PLAYER);
    let row = crate::addons::Addon::ALL.len();
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.focus, Target::AddonRow(row));
    // Without root it says where to get it and never asks the helper.
    assert!(state.activate().is_empty());
    state.root = Some(Default::default());
    assert_eq!(
        state.activate(),
        vec![Effect::Package(PackageAction::Install, PLAYER.into())]
    );
    assert!(state.packages.busy());
    assert!(
        state.activate().is_empty(),
        "nothing more while it downloads"
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::AddonRow(row + 1));
    assert!(
        state.activate().is_empty(),
        "one download at a time, even for the other player"
    );
    // An installed player is removed with OK twice.
    state.packages.progress.clear();
    state
        .packages
        .installed
        .insert(WEB_PLAYER.into(), "0.1.0".into());
    assert!(state.activate().is_empty());
    assert_eq!(
        state.activate(),
        vec![Effect::Package(PackageAction::Remove, WEB_PLAYER.into())]
    );
    // The list ends at the last player.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::AddonRow(row + 1));
}

fn ha_calls(effects: &[Effect]) -> Vec<(String, String, serde_json::Value)> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::HomeAssistant(crate::smart_home::Command::Call {
                entity_id,
                service,
                data,
            }) => Some((entity_id.clone(), service.clone(), data.clone())),
            _ => None,
        })
        .collect()
}

fn house() -> State {
    let mut state = ready();
    state.preferences.smart_home.server_url = "http://homeassistant.local:8123".into();
    state.preferences.smart_home.show_tab = true;
    state.accept_ha(crate::smart_home::Update::States(
        crate::smart_panels::demo_house(),
    ));
    state.ha_online = true;
    state.open(2);
    state
}

#[test]
fn heating_rooms_open_their_detail_and_set_the_target_in_steps() {
    let mut state = house();
    // The tab starts on the heating actions, then the rooms.
    let targets = state.ha_panel_targets();
    assert_eq!(
        targets[0],
        Target::SmartScene("button.tado_home_boost_all".into())
    );
    assert!(targets.contains(&Target::SmartEntity("climate.livingroom".into())));
    state.focus = Target::SmartEntity("climate.livingroom".into());
    assert!(state.activate().is_empty());
    assert_eq!(state.ha_detail.as_deref(), Some("climate.livingroom"));
    let up = ha_calls(&state.direction(Direction::Up, &controls(&state)));
    assert_eq!(up.len(), 1);
    assert_eq!(up[0].1, "set_temperature");
    assert_eq!(up[0].2["temperature"], 22.0);
    // Set by hand now: OK goes back to the schedule.
    let ok = ha_calls(&state.activate());
    assert_eq!(ok[0].1, "set_hvac_mode");
    assert_eq!(ok[0].2["hvac_mode"], "auto");
    // On the schedule, OK turns the room off; it never goes past the room's limits.
    let off = ha_calls(&state.activate());
    assert_eq!(off[0].2["hvac_mode"], "off");
    assert!(
        ha_calls(&state.direction(Direction::Up, &controls(&state))).is_empty(),
        "an off room has no target to change"
    );
    let room = state
        .ha_entities
        .iter_mut()
        .find(|e| e.id == "climate.livingroom")
        .unwrap();
    room.state = "heat".into();
    room.attrs.target = Some(29.8);
    let top = ha_calls(&state.direction(Direction::Up, &controls(&state)));
    assert_eq!(top[0].2["temperature"], 30.0);
    // Limits the wrong way round (min above max) are taken as a range, not a crash.
    let room = state
        .ha_entities
        .iter_mut()
        .find(|e| e.id == "climate.livingroom")
        .unwrap();
    room.attrs.min = Some(25.);
    room.attrs.max = Some(18.);
    room.attrs.target = Some(24.9);
    let up = ha_calls(&state.direction(Direction::Up, &controls(&state)));
    assert_eq!(up[0].2["temperature"], 25.0);
}

#[test]
fn heating_buttons_are_pressed_and_vacuums_and_purifiers_answer_ok() {
    let mut state = house();
    state.focus = Target::SmartScene("button.tado_home_boost_all".into());
    let press = ha_calls(&state.activate());
    assert_eq!(press[0].1, "press");
    state.focus = Target::SmartEntity("vacuum.roborock_s5_max".into());
    assert_eq!(ha_calls(&state.activate())[0].1, "start");
    assert_eq!(ha_calls(&state.activate())[0].1, "return_to_base");
    state.focus = Target::SmartEntity("fan.air_2in1".into());
    assert_eq!(ha_calls(&state.activate())[0].1, "turn_off");
    // Hold opens the purifier; Up and Down change its mode.
    state.ha_detail = Some("fan.air_2in1".into());
    state.focus = Target::SmartBrightness(0);
    let mode = ha_calls(&state.direction(Direction::Up, &controls(&state)));
    assert_eq!(mode[0].1, "set_preset_mode");
    assert_eq!(mode[0].2["preset_mode"], "sleep");
    // What the panels show is not repeated in the Devices grid.
    let devices: Vec<_> = state.ha_tab(0).iter().map(|e| e.id.clone()).collect();
    assert!(!devices.iter().any(|id| id.starts_with("climate.")
        || id.starts_with("sensor.air_2in1")
        || id.starts_with("vacuum.")));
}

#[test]
fn only_known_home_assistant_services_are_called() {
    use crate::smart_home::callable;
    assert!(callable("climate", "set_temperature"));
    assert!(callable("button", "press"));
    assert!(callable("vacuum", "return_to_base"));
    assert!(!callable("climate", "turn_off"));
    assert!(!callable("lock", "unlock"));
    assert!(!callable("alarm_control_panel", "alarm_disarm"));
    assert!(!callable("vacuum", "send_command"));
    assert!(!callable("button", "turn_on"));
}

#[test]
fn home_assistant_states_keep_the_attributes_the_panels_need() {
    let parsed = crate::smart_home::parse_states(
        r#"[
        {"entity_id":"climate.living","state":"auto","attributes":{"hvac_modes":["heat","off","auto"],
         "min_temp":5,"max_temp":30,"target_temp_step":0.5,"current_temperature":23.9,"temperature":24,
         "current_humidity":50,"hvac_action":"heating","friendly_name":"Living"}},
        {"entity_id":"fan.air","state":"on","attributes":{"preset_modes":["auto","sleep"],"preset_mode":"auto"}},
        {"entity_id":"humidifier.air","state":"on","attributes":{"current_humidity":57,"humidity":70,"action":"idle"}},
        {"entity_id":"vacuum.robot","state":"docked","attributes":{"battery_level":88}},
        {"entity_id":"button.tado_boost","state":"unknown","attributes":{}},
        {"entity_id":"weather.home","state":"sunny","attributes":{"temperature":3}}
    ]"#,
    )
    .unwrap();
    let get = |id: &str| parsed.iter().find(|e| e.id == id).unwrap();
    let c = &get("climate.living").attrs;
    assert_eq!(
        (c.current_temperature, c.target, c.step, c.current_humidity),
        (Some(23.9), Some(24.), Some(0.5), Some(50.))
    );
    assert_eq!(c.action.as_deref(), Some("heating"));
    assert_eq!(c.modes, ["heat", "off", "auto"]);
    assert_eq!(get("fan.air").attrs.presets, ["auto", "sleep"]);
    assert_eq!(get("humidifier.air").attrs.current_humidity, Some(57.));
    assert_eq!(get("vacuum.robot").attrs.battery, Some(88));
    assert!(parsed.iter().any(|e| e.id == "button.tado_boost"));
    assert!(!parsed.iter().any(|e| e.id == "weather.home"));
}

#[test]
fn moving_a_server_row_before_its_cards_arrive_does_not_crash() {
    use crate::stacks::StackConfig;
    use crate::state::SettingsLevel;
    let preferences = Preferences {
        stacks: ["resume", "latest", "nextup"]
            .map(|collection| StackConfig {
                source: "jellyfin".into(),
                collection: collection.into(),
                ..Default::default()
            })
            .to_vec(),
        ..Preferences::default()
    };
    let mut state = State::new(preferences);
    state.set_inventory(demo_inventory(), None);
    // One (empty) list of cards per row from the start, before any fetch has answered.
    assert_eq!(state.stack_items.len(), 3);
    // Even a list left short (a row added while replies were missing) moves without a panic.
    state.stack_items.truncate(1);
    state.settings_level = SettingsLevel::StackConfig(1);
    state.focus = Target::StackOpt(3);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.stacks[0].collection, "latest");
    assert_eq!(state.settings_level, SettingsLevel::StackConfig(0));
    state.focus = Target::StackOpt(4);
    state.activate();
    state.focus = Target::StackOpt(4);
    state.activate();
    let order: Vec<&str> = state
        .preferences
        .stacks
        .iter()
        .map(|s| s.collection.as_str())
        .collect();
    assert_eq!(order, ["resume", "nextup", "latest"]);
    assert_eq!(state.stack_items.len(), 3);
    state.focus = Target::StackOpt(6);
    state.activate();
    assert_eq!(state.preferences.stacks.len(), 2);
    assert_eq!(state.stack_items.len(), 2);
}

#[test]
fn the_staged_home_marker_is_recognised() {
    // What helper/src/home.rs writes into the staged Home.
    assert!(crate::platform::is_home_marker("splendid\n"));
    assert!(crate::platform::is_home_marker("uk.scoty.splendid"));
    assert!(!crate::platform::is_home_marker(""));
    assert!(!crate::platform::is_home_marker("com.webos.app.home"));
}

#[test]
fn tv_keyboard_deletes_edit_the_home_assistant_address_and_the_youtube_code() {
    use crate::state::TextField;
    let mut state = ready();
    state.query = "netflix".into();
    for (field, typed, kept) in [
        (
            TextField::HomeAddress,
            "http://ha.locall",
            "http://ha.local",
        ),
        (TextField::YouTubeCode, "1234567890", "123456789"),
    ] {
        state.open_keyboard(field);
        state.overlay = Some(Overlay::SystemKeyboard);
        state.text(typed);
        state.delete_surrounding_text(-1, 1);
        assert_eq!(state.editing_text(), kept);
    }
    // The Apps search is untouched.
    assert_eq!(state.query, "netflix");
    // Closing the address keyboard without typing keeps the saved address and starts nothing.
    state.preferences.smart_home.server_url = "http://192.0.2.5:8123".into();
    state.open_keyboard(TextField::HomeAddress);
    state.overlay = Some(Overlay::SystemKeyboard);
    state.ha_address_draft.clear();
    assert!(state.finish_text_input().is_empty());
    assert_eq!(state.ha_address_draft, "http://192.0.2.5:8123");
}

#[test]
fn home_redraws_for_the_weather_sky_only_while_one_is_shown() {
    use crate::widgets::{Block, Kind, Size};
    let mut state = ready();
    let weather = crate::addons::Addon::Weather;
    state.preferences.addons.insert(weather.id().into(), true);
    state.preferences.show_weather = true;
    state
        .preferences
        .widgets
        .blocks
        .retain(|b| b.kind != Kind::Weather);
    assert!(
        !state.weather_sky_shown(),
        "no weather block: an idle Home sleeps"
    );
    state.preferences.widgets.blocks.push(Block {
        kind: Kind::Weather,
        size: Size::M,
    });
    assert!(state.weather_sky_shown());
    // Splendid's own screen saver moves the blocks off screen.
    state.ambient = Some((true, std::time::Instant::now()));
    assert!(!state.weather_sky_shown());
    state.ambient = None;
    state.preferences.addons.insert(weather.id().into(), false);
    assert!(!state.weather_sky_shown(), "Weather add-on off");
}

#[test]
fn the_weather_sky_rests_a_minute_after_the_last_key() {
    use crate::widgets::{Block, Kind, Size};
    use std::time::{Duration, Instant};
    let mut state = ready();
    state
        .preferences
        .addons
        .insert(crate::addons::Addon::Weather.id().into(), true);
    state.preferences.show_weather = true;
    state.preferences.widgets.blocks.push(Block {
        kind: Kind::Weather,
        size: Size::M,
    });
    state.input_seen();
    assert!(state.weather_sky_moving());
    // A minute without a key: still shown, no longer moving, so an idle Home redraws nothing.
    state.last_input = Instant::now() - crate::weather_sky::AWAKE;
    assert!(state.weather_sky_shown() && !state.weather_sky_moving());
    state.input_seen();
    assert!(state.weather_sky_moving());
    // Under LG's screen saver, or with the video handed over to it, it rests too.
    state.tv_power(Some("Screen Saver"));
    assert!(!state.weather_sky_moving());
    state.input_seen();
    state.rested = true;
    assert!(!state.weather_sky_moving());
    state.input_seen();
    assert!(state.weather_sky_moving());
    assert!(state.last_input.elapsed() < Duration::from_secs(5));
}

#[test]
fn home_assistant_states_are_live_only_where_something_shows_them() {
    use crate::widgets::{Block, Kind, Size};
    let mut state = ready();
    // Home without Smart Home in its text line or blocks, and Apps: nothing shows the states.
    state
        .preferences
        .widgets
        .text
        .retain(|kind| *kind != Kind::Smart);
    state
        .preferences
        .widgets
        .blocks
        .retain(|block| block.kind != Kind::Smart);
    assert!(!state.ha_states_shown(true));
    state.page = Page::Apps;
    assert!(!state.ha_states_shown(true));
    // Its tab, and Settings (its pages list the entities).
    state.page = Page::SmartHome;
    assert!(state.ha_states_shown(true));
    state.page = Page::Settings;
    assert!(state.ha_states_shown(true));
    // Another app in front: never.
    assert!(!state.ha_states_shown(false));
    // A camera opened over any page, and Home with a Smart Home block.
    state.page = Page::Apps;
    state.ha_camera = Some("camera.door".into());
    assert!(state.ha_states_shown(true));
    state.ha_camera = None;
    state.page = Page::Home;
    assert!(!state.ha_states_shown(true));
    state.preferences.widgets.blocks.push(Block {
        kind: Kind::Smart,
        size: Size::M,
    });
    assert!(state.ha_states_shown(true));
    // The text line's room temperature counts too (it is on by default).
    state.preferences.widgets.blocks.pop();
    state.preferences.widgets.text.push(Kind::Smart);
    assert!(state.ha_states_shown(true));
}

#[test]
fn hdmi_signals_are_asked_for_often_only_while_home_is_in_use() {
    use crate::state::{SIGNALS_AWAKE, SIGNALS_IDLE, SIGNALS_IN_USE};
    use std::time::Instant;
    let mut state = ready();
    state.input_seen();
    assert_eq!(state.signals_every(), Some(SIGNALS_IN_USE));
    // A minute without a key: still asked, a box switched on from its own remote shows up, but
    // only every 30 s (each ask is a root shell and a luna-send).
    state.last_input = Instant::now() - SIGNALS_AWAKE;
    assert_eq!(state.signals_every(), Some(SIGNALS_IDLE));
    // The next key asks at once: the pace is back to 4 s, which has long gone by.
    state.input_seen();
    assert_eq!(state.signals_every(), Some(SIGNALS_IN_USE));
    // Nobody sees Home: LG's saver, the video handed over to it, Splendid's own saver.
    state.tv_power(Some("Screen Saver"));
    assert_eq!(state.signals_every(), None);
    state.input_seen();
    state.rested = true;
    assert_eq!(state.signals_every(), None);
    state.input_seen();
    state.ambient = Some((true, Instant::now()));
    assert_eq!(state.signals_every(), None);
    state.ambient = None;
    // Only Home shows the inputs.
    state.page = Page::Settings;
    assert_eq!(state.signals_every(), None);
    state.page = Page::Home;
    // No HDMI input left on Auto: nothing depends on the answer.
    let ids: Vec<String> = state
        .inventory
        .inputs
        .iter()
        .map(|i| i.id.clone())
        .collect();
    for id in ids {
        state.preferences.input_modes.insert(id, InputMode::On);
    }
    assert_eq!(state.signals_every(), None);
}

#[test]
fn lg_screen_saver_over_splendid_stops_its_drawing_until_the_next_key() {
    use std::time::{Duration, Instant};
    let mut state = ready();
    state.preferences.saver.style = "starfield".into();
    state.saver_minutes = Some(5);
    // Splendid's starfield at 2 minutes, before LG's time: nothing to ask the TV yet.
    state.last_input = Instant::now() - Duration::from_secs(2 * 60);
    state.tick();
    assert!(state.saver_showing());
    assert!(!state.past_tv_saver_time());
    // LG's time has gone by with the starfield still drawn: Splendid asks the TV.
    state.last_input = Instant::now() - Duration::from_secs(5 * 60);
    assert!(state.past_tv_saver_time());
    // The TV still shows Splendid (LG's saver off, or held back): nothing changes.
    state.tv_power(Some("Active"));
    state.tv_power(None);
    assert!(state.saver_showing() && !state.tv_covered);
    // LG's saver is over it (its window is not hidden): Splendid's saver ends, Home is back as
    // it was for when LG's goes, and none starts again under it.
    state.tv_power(Some("Screen Saver"));
    assert!(state.tv_covered && state.saver.is_none() && !state.ambient_on());
    assert!(!state.past_tv_saver_time(), "no more questions to the TV");
    state.tick();
    assert!(state.saver.is_none() && !state.ambient_on());
    // The next key: Home as usual, and the idle time counts from now.
    state.input_seen();
    assert!(!state.tv_covered);
    state.last_input = Instant::now() - Duration::from_secs(2 * 60);
    state.tick();
    assert!(state.saver_showing());
    // The screen switched off counts the same.
    state.tv_power(Some("Screen Off"));
    assert!(state.tv_covered && state.saver.is_none());
    // LG's saver off on the TV: Splendid never asks.
    state.input_seen();
    state.saver_minutes = None;
    state.last_input = Instant::now() - Duration::from_secs(60 * 60);
    assert!(!state.past_tv_saver_time());
}

#[cfg(unix)]
#[test]
fn files_root_writes_in_shared_folders_are_never_reached_through_links() {
    let dir = std::env::temp_dir().join(format!("splendid-open-for-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let precious = dir.join("precious");
    std::fs::write(&precious, "keep me").unwrap();

    // A hard link to another file is refused before anything is written.
    let beat = dir.join("beat");
    std::fs::hard_link(&precious, &beat).unwrap();
    assert!(crate::storage::write_file(&beat, "1 2 3").is_err());
    assert_eq!(std::fs::read_to_string(&precious).unwrap(), "keep me");
    std::fs::remove_file(&beat).unwrap();

    // On the TV a planted link is not followed either.
    #[cfg(feature = "webos")]
    {
        std::os::unix::fs::symlink(&precious, &beat).unwrap();
        assert!(crate::storage::write_file(&beat, "1 2 3").is_err());
        assert_eq!(std::fs::read_to_string(&precious).unwrap(), "keep me");
        std::fs::remove_file(&beat).unwrap();
    }

    crate::storage::write_file(&beat, "a longer first line").unwrap();
    crate::storage::write_file(&beat, "short").unwrap();
    assert_eq!(std::fs::read_to_string(&beat).unwrap(), "short");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn still_timers_do_not_spin_the_loop_and_moving_ones_are_drawn() {
    let mut state = ready();
    let earlier = std::time::Instant::now() - std::time::Duration::from_secs(10);
    (state.page_started, state.focus_started) = (earlier, earlier);
    state.tick();
    assert!(!state.animating(), "Home has settled");
    // A scene's check mark stays for two seconds: a still picture, not an animation.
    state.ha_scene_fired = Some(("scene.movie_night".into(), std::time::Instant::now()));
    assert!(!state.animating());
    // An edge bounce moves: every frame is drawn while it runs.
    state.bounce(crate::state::BounceAxis::Page, 60.);
    state.dirty = false;
    state.tick();
    assert!(state.animating());
    assert!(state.dirty);
}

#[test]
fn episode_stills_are_named_by_their_picture_not_their_place() {
    let a = crate::media::still_name(7, "http://192.0.2.20:8096/Items/41/Images/Primary?tag=x");
    let b = crate::media::still_name(7, "http://192.0.2.20:8096/Items/42/Images/Primary?tag=y");
    assert_ne!(a, b);
    assert_eq!(
        a,
        crate::media::still_name(7, "http://192.0.2.20:8096/Items/41/Images/Primary?tag=x")
    );
    assert!(a.starts_with("7-e"));
}

#[test]
fn downloads_are_saved_whole_or_not_at_all() {
    let dir = std::env::temp_dir().join(format!("splendid-download-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // A server that stops after half the picture.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        use std::io::{Read, Write};
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 1024];
        let _ = stream.read(&mut request);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
        let _ = stream.write_all(&[0xff; 500]);
    });
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(5)))
        .build()
        .into();
    let got = crate::media::download_as(&agent, &dir, "poster", &format!("http://{address}/p"));
    server.join().unwrap();
    assert!(got.is_none());
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "nothing left behind"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_a_first_start_without_settings_asks_for_the_setup() {
    let directory =
        std::env::temp_dir().join(format!("splendid-setup-test-{}", std::process::id()));
    let path = directory.join("preferences.json");
    let _ = std::fs::remove_dir_all(&directory);
    // No settings file: a fresh install.
    assert!(storage::load(&path).unwrap().setup_pending);
    // A file saved before the setup existed has no such key: an update, never asked.
    let mut saved = serde_json::to_value(Preferences::default()).unwrap();
    saved.as_object_mut().unwrap().remove("setup_pending");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(!storage::load(&path).unwrap().setup_pending);
    // A setup still to finish stays pending across a restart.
    let pending = Preferences {
        setup_pending: true,
        ..Preferences::default()
    };
    storage::save(&path, &pending).unwrap();
    assert!(storage::load(&path).unwrap().setup_pending);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_old_default_input_names_go_once_and_detected_names_show() {
    let directory =
        std::env::temp_dir().join(format!("splendid-input-names-{}", std::process::id()));
    let path = directory.join("preferences.json");
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    // A file from a build that saved "BEAST" and "Apple TV" at every start, beside a name the
    // user typed for HDMI 3.
    let mut saved = serde_json::to_value(Preferences::default()).unwrap();
    saved
        .as_object_mut()
        .unwrap()
        .remove("old_input_names_dropped");
    saved["input_names"] = json!({
        "com.webos.app.hdmi1": "BEAST",
        "com.webos.app.hdmi2": "Apple TV",
        "com.webos.app.hdmi3": "Sky Q",
    });
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let loaded = storage::load(&path).unwrap();
    assert_eq!(
        loaded.input_names,
        BTreeMap::from([("com.webos.app.hdmi3".into(), "Sky Q".into())])
    );
    // Until renamed, an input shows what the TV detects: its HDMI-CEC device, else LG's label.
    let inputs = normalize_inputs(&json!([
        {"appId": "com.webos.app.hdmi1", "id": "HDMI_1", "port": 1, "label": "HDMI 1",
         "subList": [{"id": "SIMPLINK", "osdName": "Fire TV Stick", "depth": 1}]},
        {"appId": "com.webos.app.hdmi2", "id": "HDMI_2", "port": 2, "label": "HDMI 2"},
    ]))
    .unwrap();
    assert_eq!(loaded.input_title(&inputs[0]), "Fire TV Stick");
    assert_eq!(loaded.input_title(&inputs[1]), "HDMI 2");
    // Saved, they stay out; the same name typed in afterwards is kept.
    storage::save(&path, &loaded).unwrap();
    let mut loaded = storage::load(&path).unwrap();
    assert!(!loaded.input_names.contains_key("com.webos.app.hdmi1"));
    assert!(loaded.set_input_name("com.webos.app.hdmi1", "BEAST"));
    storage::save(&path, &loaded).unwrap();
    assert_eq!(
        storage::load(&path)
            .unwrap()
            .input_names
            .get("com.webos.app.hdmi1")
            .map(String::as_str),
        Some("BEAST")
    );
    // A first start has nothing to take out.
    let _ = std::fs::remove_file(&path);
    assert!(storage::load(&path).unwrap().old_input_names_dropped);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn setup_steps_save_each_choice_and_finish_on_home() {
    let mut state = State::new(Preferences {
        setup_pending: true,
        ..Preferences::default()
    });
    state.set_inventory(demo_inventory(), None);
    state.open_setup(false);
    let step = |state: &State| state.setup.as_ref().map(|s| s.step.index());
    assert_eq!(step(&state), Some(0));
    assert_eq!(state.focus, Target::SetupNext);
    // Welcome: the language, then Get started.
    state.focus = Target::SetupChoice(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.language, crate::i18n::Language::ALL[1]);
    state.focus = Target::SetupChoice(0);
    state.activate();
    // Continue: the step it is at is saved too, so the setup carries on there.
    state.focus = Target::SetupNext;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.setup_at.as_deref(), Some("sounds"));
    // Navigation sounds: focus starts on the current choice (On); Off is saved.
    assert_eq!(step(&state), Some(1));
    assert_eq!(state.focus, Target::SetupChoice(0));
    state.focus = Target::SetupChoice(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.ui_sounds);
    state.focus = Target::SetupNext;
    assert_eq!(state.activate(), vec![Effect::Save]);
    // Greeting: focus starts on the current style; Down reaches Continue.
    assert_eq!(step(&state), Some(2));
    assert_eq!(state.focus, Target::SetupChoice(0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::SetupChoice(1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.greeting_style,
        crate::weather_phrases::GreetingStyle::Rude
    );
    // The name, typed on the keyboard, comes back to its row.
    state.focus = Target::SetupName;
    assert!(state.activate().is_empty());
    assert!(state.text_input_active());
    state.text("Ana");
    assert_eq!(state.finish_text_input(), vec![Effect::Save]);
    assert_eq!(state.preferences.greeting_name, "Ana");
    assert_eq!(state.focus, Target::SetupName);
    assert!(state.setup.is_some());
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::SetupNext);
    state.activate();
    // Clock: 24-hour is the default, so focus starts there; 12-hour is saved.
    assert_eq!(step(&state), Some(3));
    assert_eq!(state.focus, Target::SetupChoice(1));
    state.focus = Target::SetupChoice(0);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.hour_24);
    state.focus = Target::SetupNext;
    state.activate();
    // Weather: the search field first, then the unit.
    assert_eq!(step(&state), Some(4));
    assert_eq!(state.focus, Target::SetupQuery);
    state.focus = Target::SetupUnit(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.temperature_unit,
        crate::weather::Unit::Fahrenheit
    );
    state.focus = Target::SetupNext;
    state.activate();
    // Home Assistant: nothing found yet, so the address field; Continue goes on unsigned.
    assert_eq!(step(&state), Some(5));
    assert_eq!(state.focus, Target::SetupHaAddress);
    state.focus = Target::SetupNext;
    state.activate();
    // Favorites (no unwanted apps check without the root helper): Home's six are chosen; a
    // seventh is added at the end.
    assert_eq!(step(&state), Some(crate::setup::Step::Favorites.index()));
    assert_eq!(state.focus, Target::SetupApp(0));
    let before = state.setup_chosen();
    assert_eq!(before.len(), 6);
    let extra = state
        .setup_apps()
        .iter()
        .position(|app| !before.contains(&app.id))
        .unwrap();
    let extra_id = state.setup_apps()[extra].id.clone();
    state.preferences.hidden.push(extra_id.clone());
    state.focus = Target::SetupApp(extra);
    assert_eq!(state.activate(), vec![Effect::Save]);
    let chosen = state.setup_chosen();
    assert_eq!(chosen.len(), 7);
    assert_eq!(chosen.last(), Some(&extra_id));
    assert!(!state.preferences.hidden.contains(&extra_id));
    // Chosen again: taken off.
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.setup_chosen(), before);
    state.activate();
    // Done: saved, not asked again, back on Home.
    state.focus = Target::SetupNext;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.setup.is_none());
    assert!(state.setup_closing.is_some());
    assert!(!state.preferences.setup_pending);
    assert_eq!(state.preferences.setup_at, None);
    assert_eq!(state.page, Page::Home);
    assert!(matches!(state.focus, Target::App(_)));
}

#[test]
fn a_new_install_has_a_24_hour_clock_with_seconds_and_the_schema_agrees() {
    let defaults = Preferences::default();
    assert!(defaults.hour_24);
    assert!(defaults.show_seconds);
    // Every preference the settings schema knows has the launcher's own default, so the
    // server and the web page show what a new install does.
    let written = serde_json::to_value(&defaults).unwrap();
    for setting in splendid_protocol::settings::SETTINGS {
        let splendid_protocol::settings::Store::Pref { pointer, .. } = setting.store else {
            continue;
        };
        let Some(own) = written.pointer(pointer) else {
            continue;
        };
        assert_eq!(
            splendid_protocol::settings::pref_value(&json!({}), setting),
            *own,
            "{}",
            setting.id
        );
    }
}

#[test]
fn default_favorites_take_max_and_skyshowtime_and_leave_out_disney_and_live_tv() {
    let apps: Vec<App> = [
        ("com.webos.app.livetv", "Live TV"),
        ("com.disney.disneyplus-prod", "Disney+"),
        ("netflix", "Netflix"),
        ("youtube.leanback.v4", "YouTube"),
        ("com.wbd.stream", "HBO Max"),
        ("amazon", "Prime Video"),
        ("com.skyshowtime.tv", "SkyShowtime"),
        ("plex", "Plex"),
    ]
    .into_iter()
    .map(|(id, title)| App::new(id, title))
    .collect();
    let defaults = Preferences::default();
    assert_eq!(
        defaults.favorites(&apps),
        [
            "netflix",
            "youtube.leanback.v4",
            "com.wbd.stream",
            "amazon",
            "com.skyshowtime.tv",
            "plex"
        ]
    );
    // Without Max and SkyShowtime, other apps fill the row; Disney+ and Live TV still don't.
    let fewer: Vec<App> = apps
        .iter()
        .filter(|app| !matches!(app.id.as_str(), "com.wbd.stream" | "com.skyshowtime.tv"))
        .cloned()
        .collect();
    assert_eq!(
        defaults.favorites(&fewer),
        ["netflix", "youtube.leanback.v4", "amazon", "plex"]
    );
    // Chosen favorites are kept as they are.
    let chosen = Preferences {
        favorites: Some(vec!["com.disney.disneyplus-prod".into()]),
        ..Preferences::default()
    };
    assert_eq!(chosen.favorites(&apps), ["com.disney.disneyplus-prod"]);
}

#[test]
fn the_privacy_step_lists_lg_data_and_ad_servers_after_unwanted_apps() {
    let mut state = ready();
    state.safety = Some(Default::default());
    state.unwanted = Some(splendid_protocol::unwanted::Board {
        checked: 12,
        block: true,
        ..Default::default()
    });
    state.open_setup(false);
    while state.setup.as_ref().unwrap().step != crate::setup::Step::Unwanted {
        state.focus = Target::SetupNext;
        state.activate();
    }
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    assert!(shows(&state, "Privacy"));
    // Block unwanted apps first, then what LG collects and LG's ad servers.
    assert_eq!(state.focus, Target::SetupBlock);
    assert_eq!(
        state.setup_privacy_list(),
        [
            Target::SetupBlock,
            Target::SetupPrivacy(0),
            Target::SetupPrivacy(1),
            Target::SetupPrivacy(2),
            Target::SetupPrivacy(3),
            Target::SetupPrivacy(4),
        ]
    );
    // Down walks the list, keeping the row in focus in view, then reaches the buttons.
    for index in 0..crate::setup::PRIVACY.len() {
        state.direction(Direction::Down, &controls(&state));
        assert_eq!(state.focus, Target::SetupPrivacy(index));
        assert!(
            controls(&state)
                .iter()
                .any(|c| c.target == Target::SetupPrivacy(index))
        );
    }
    assert!(shows(&state, "Block LG's ad servers"));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::SetupNext);
    // Up from the buttons comes back to the row it left.
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::SetupPrivacy(4));
    // OK changes the setting, as Settings › TV › Privacy does.
    for (index, setting) in crate::setup::PRIVACY.iter().enumerate() {
        let setting = splendid_protocol::settings::find(setting).unwrap();
        let before = crate::shared_settings::value(&state, setting);
        state.focus = Target::SetupPrivacy(index);
        state.activate();
        assert_ne!(
            crate::shared_settings::value(&state, setting),
            before,
            "{}",
            setting.id
        );
    }
    // Opened alone (from the unwanted apps notice), the step stays about the apps.
    let mut alone = ready();
    alone.safety = Some(Default::default());
    alone.unwanted = state.unwanted.clone();
    alone.open_setup_step(crate::setup::Step::Unwanted, Target::Setting(0));
    assert!(!alone.setup_privacy_full());
    assert!(
        !controls(&alone)
            .iter()
            .any(|c| matches!(c.target, Target::SetupPrivacy(_)))
    );
}

#[test]
fn splendid_as_home_follows_the_favorites_and_takes_over_on_ok() {
    use crate::setup::Step;
    let mut state = ready();
    state.preferences.setup_pending = true;
    // Not offered without the root helper, nor where the takeover isn't supported.
    assert!(!state.setup_steps().contains(&Step::Home));
    state.safety = Some(crate::safety_link::SafetyStatus {
        release: Some("webOS TV release 9.2.0".into()),
        ..Default::default()
    });
    assert!(!state.setup_steps().contains(&Step::Home));
    // Root without the helper yet (Splendid opened as an app before its first takeover): the
    // last step, as privacy needs the helper.
    state.safety = None;
    state.root = Some(Default::default());
    assert_eq!(state.setup_steps().last(), Some(&Step::Home));
    // With the helper: after the favorites, and privacy after it.
    state.root = None;
    state.safety = Some(crate::safety_link::SafetyStatus {
        release: Some("webOS TV release 11.2.0".into()),
        ..Default::default()
    });
    let steps = state.setup_steps();
    assert_eq!(
        steps[steps.len() - 3..],
        [Step::Favorites, Step::Home, Step::Unwanted]
    );
    state.open_setup(false);
    while state.setup.as_ref().unwrap().step != crate::setup::Step::Favorites {
        state.focus = Target::SetupNext;
        state.activate();
    }
    // Favorites is no longer the end: Continue, not Done.
    state.focus = Target::SetupNext;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.setup.as_ref().map(|s| s.step), Some(Step::Home));
    // Not Home yet: focus on LG's Home, the current choice, and the preview says so.
    assert_eq!(state.focus, Target::SetupChoice(1));
    assert!(!state.setup_shown_home());
    state.focus = Target::SetupChoice(0);
    assert!(state.setup_shown_home());
    assert!(state.setup_preview_pending());
    // Saved first (as still to finish, at this step), then handed over to Home as it is
    // taken over: Home carries the setup on.
    assert_eq!(state.activate(), vec![Effect::Save, Effect::HomeHandOver]);
    assert_eq!(state.preferences.setup_at.as_deref(), Some("home"));
    // The helper says it took over: nothing is pending, Continue reaches privacy, and Done
    // there ends the setup.
    state.safety.as_mut().unwrap().enabled = true;
    assert!(!state.setup_preview_pending());
    assert!(state.activate().is_empty());
    state.focus = Target::SetupNext;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.setup.as_ref().map(|s| s.step), Some(Step::Unwanted));
    state.focus = Target::SetupNext;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.setup.is_none());
    assert!(!state.preferences.setup_pending);
}

#[test]
fn splendid_as_home_from_settings_hands_this_copys_settings_over() {
    let mut state = ready();
    state.safety = Some(crate::safety_link::SafetyStatus {
        release: Some("webOS TV release 11.2.0".into()),
        ..Default::default()
    });
    // Opened as an app: what it saved goes to Home with the takeover.
    state.focus = Target::HomeRow(0);
    assert_eq!(state.activate(), vec![Effect::HomeHandOver]);
    // Already Home: nothing to hand over.
    state.as_home = true;
    assert_eq!(state.activate(), vec![Effect::Safety("enable")]);
}

#[test]
fn giving_home_back_to_lg_in_the_setup_asks_twice() {
    let mut state = ready();
    state.safety = Some(crate::safety_link::SafetyStatus {
        enabled: true,
        release: Some("webOS TV release 10.1.0".into()),
        ..Default::default()
    });
    state.open_setup_step(crate::setup::Step::Home, Target::Setting(0));
    assert_eq!(state.focus, Target::SetupChoice(0));
    state.focus = Target::SetupChoice(1);
    assert!(state.activate().is_empty());
    assert_eq!(state.activate(), vec![Effect::Safety("disable")]);
}

#[test]
fn first_setup_cannot_be_backed_out_of_but_can_be_skipped() {
    let mut state = ready();
    state.preferences.setup_pending = true;
    state.open_setup(false);
    // Back on the first step stays: the setup is the only thing on screen.
    assert!(state.back().is_empty());
    assert!(state.setup.is_some());
    state.focus = Target::SetupNext;
    state.activate();
    // Back to the first step (saved as where the setup is).
    assert_eq!(state.back(), vec![Effect::Save]);
    assert_eq!(state.setup.as_ref().unwrap().step.index(), 0);
    assert!(state.back().is_empty());
    // Skip ends it for good.
    state.focus = Target::SetupSkip;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.setup.is_none());
    assert!(!state.preferences.setup_pending);
}

#[test]
fn an_unfinished_setup_carries_on_at_the_step_it_was_left_at() {
    let directory =
        std::env::temp_dir().join(format!("splendid-setup-resume-{}", std::process::id()));
    let path = directory.join("preferences.json");
    let _ = std::fs::remove_dir_all(&directory);
    // A first start: through the welcome and sounds steps, with an answer on each.
    let mut state = State::new(storage::load(&path).unwrap());
    state.set_inventory(demo_inventory(), None);
    assert!(state.resume_setup().is_empty());
    assert_eq!(
        state.setup.as_ref().unwrap().step,
        crate::setup::Step::Welcome
    );
    state.focus = Target::SetupChoice(2);
    state.activate();
    state.focus = Target::SetupNext;
    state.activate();
    state.focus = Target::SetupChoice(1);
    state.activate();
    state.focus = Target::SetupNext;
    assert_eq!(state.activate(), vec![Effect::Save]);
    storage::save(&path, &state.preferences).unwrap();
    // Splendid starts again (the TV went off): the answers, and the setup at the greeting.
    let mut again = State::new(storage::load(&path).unwrap());
    again.set_inventory(demo_inventory(), None);
    assert!(again.preferences.setup_pending);
    assert_eq!(again.preferences.language, crate::i18n::Language::ALL[2]);
    assert!(!again.preferences.ui_sounds);
    assert!(again.resume_setup().is_empty(), "already saved there");
    assert_eq!(
        again.setup.as_ref().unwrap().step,
        crate::setup::Step::Greeting
    );
    assert_eq!(again.focus, again.setup_entry());
    // A step this start doesn't offer (Home Assistant, its add-on off): the next one that is.
    let mut off = ready();
    off.preferences.setup_pending = true;
    off.preferences.setup_at = Some("home-assistant".into());
    off.preferences
        .addons
        .insert(crate::addons::Addon::SmartHome.id().into(), false);
    off.resume_setup();
    let step = off.setup.as_ref().unwrap().step;
    assert!(step.index() > crate::setup::Step::HomeAssistant.index());
    assert_eq!(off.setup_steps().iter().position(|s| *s == step), Some(5));
    // A name from a newer build: from the start.
    let mut newer = ready();
    newer.preferences.setup_pending = true;
    newer.preferences.setup_at = Some("a-later-step".into());
    newer.resume_setup();
    assert_eq!(
        newer.setup.as_ref().unwrap().step,
        crate::setup::Step::Welcome
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn answers_survive_choosing_splendid_as_home_and_home_carries_the_setup_on() {
    let directory =
        std::env::temp_dir().join(format!("splendid-setup-home-{}", std::process::id()));
    let path = directory.join("preferences.json");
    let _ = std::fs::remove_dir_all(&directory);
    // Splendid opened as an app on a rooted webOS 11 TV whose helper does not run yet: the
    // first-run setup, saved as main.rs saves it on Effect::Save.
    let mut app = State::new(storage::load(&path).unwrap());
    app.set_inventory(demo_inventory(), None);
    app.root = Some(Default::default());
    app.resume_setup();
    let save = |state: &mut State, effects: Vec<Effect>| {
        if effects.contains(&Effect::Save) {
            storage::save(&path, &state.preferences).unwrap();
        }
    };
    let answer = |state: &mut State, target: Target| {
        state.focus = target;
        let effects = state.activate();
        save(state, effects);
    };
    answer(&mut app, Target::SetupChoice(1));
    answer(&mut app, Target::SetupNext);
    answer(&mut app, Target::SetupChoice(1));
    answer(&mut app, Target::SetupNext);
    answer(&mut app, Target::SetupChoice(1));
    while app.setup.as_ref().unwrap().step != crate::setup::Step::Favorites {
        answer(&mut app, Target::SetupNext);
    }
    let first = app.setup_apps()[0].id.clone();
    let was_favorite = app.setup_chosen().contains(&first);
    answer(&mut app, Target::SetupApp(0));
    answer(&mut app, Target::SetupNext);
    assert_eq!(app.setup.as_ref().unwrap().step, crate::setup::Step::Home);
    // Splendid as Home: saved as a setup still to finish, after this step, then handed over
    // and taken over.
    app.focus = Target::SetupChoice(0);
    let effects = app.activate();
    assert_eq!(effects, vec![Effect::Save, Effect::HomeHandOver]);
    save(&mut app, effects);
    // The launcher that is Home now starts on the same settings file: every answer is there and
    // the setup does not start again from the language.
    let mut home = State::new(storage::load(&path).unwrap());
    home.as_home = true;
    home.set_inventory(demo_inventory(), None);
    assert_eq!(home.preferences.language, crate::i18n::Language::ALL[1]);
    assert!(!home.preferences.ui_sounds);
    assert_eq!(
        home.preferences.greeting_style,
        crate::weather_phrases::GreetingStyle::Rude
    );
    assert_eq!(home.setup_chosen().contains(&first), !was_favorite);
    assert!(home.preferences.setup_pending);
    assert_eq!(home.preferences.setup_at.as_deref(), Some("home"));
    // Home carries on after Splendid as Home: at the privacy step, which the root helper that
    // made Splendid Home backs, though it has not said anything yet.
    assert!(home.safety.is_none());
    assert_eq!(home.resume_setup(), vec![Effect::Save]);
    assert_eq!(
        home.setup.as_ref().map(|s| s.step),
        Some(crate::setup::Step::Unwanted)
    );
    assert!(home.setup_privacy_full());
    assert_eq!(home.preferences.setup_at.as_deref(), Some("privacy"));
    // Back reaches Splendid as Home, on now, and every step before it.
    let steps = home.setup_steps();
    assert_eq!(steps.len(), crate::setup::Step::ALL.len());
    assert_eq!(steps[steps.len() - 2], crate::setup::Step::Home);
    assert!(home.setup_home_on());
    // Done there ends the setup for good.
    home.focus = Target::SetupNext;
    assert_eq!(home.activate(), vec![Effect::Save]);
    assert!(home.setup.is_none());
    assert!(!home.preferences.setup_pending);
    assert_eq!(home.preferences.setup_at, None);
    // Opened again in the copy opened as an app (the takeover failed there, say), the setup
    // shows Splendid as Home again once the TV's root answers.
    let mut retry = State::new(storage::load(&path).unwrap());
    retry.set_inventory(demo_inventory(), None);
    retry.root = Some(Default::default());
    retry.resume_setup();
    assert_eq!(retry.setup.as_ref().unwrap().step, crate::setup::Step::Home);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn home_takes_the_settings_a_copy_opened_as_an_app_handed_over() {
    let base = std::env::temp_dir().join(format!("splendid-hand-over-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let folder = base.join("settings");
    let handed = base.join("hand-over");
    let path = folder.join("preferences.json");
    let auth = folder.join("ha-auth.json");
    std::fs::create_dir_all(&folder).unwrap();
    // What the copy opened as an app saved (in its jail): answers, and the setup to carry on.
    let app = Preferences {
        language: crate::i18n::Language::ALL[1],
        ui_sounds: false,
        setup_pending: true,
        setup_at: Some("home".into()),
        ..Preferences::default()
    };
    let hand_over = || {
        std::fs::create_dir_all(&handed).unwrap();
        storage::save(&handed.join("preferences.json"), &app).unwrap();
        std::fs::write(handed.join("ha-auth.json"), r#"{"token":"x"}"#).unwrap();
    };
    let age = |path: &std::path::Path, seconds: u64| {
        let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(seconds))
            .unwrap();
    };
    // No hand-over: nothing to say.
    assert_eq!(storage::take_hand_over(&handed, &path), None);
    // Home has no settings of its own yet (its folder is not the jail's): it takes them, with
    // the Home Assistant sign-in, and the setup carries on after Splendid as Home.
    hand_over();
    let said = storage::take_hand_over(&handed, &path).unwrap();
    assert!(
        said.contains("took the settings the app saved (Home had none yet)"),
        "{said}"
    );
    let loaded = storage::load(&path).unwrap();
    assert_eq!(loaded.language, crate::i18n::Language::ALL[1]);
    assert!(!loaded.ui_sounds);
    assert_eq!(loaded.setup_at.as_deref(), Some("home"));
    assert_eq!(std::fs::read_to_string(&auth).unwrap(), r#"{"token":"x"}"#);
    assert!(!handed.exists(), "taken once");
    // The same file (no jail between them): nothing to take.
    hand_over();
    std::fs::copy(handed.join("preferences.json"), &path).unwrap();
    let said = storage::take_hand_over(&handed, &path).unwrap();
    assert!(said.contains("nothing to take"), "{said}");
    // Home saved after the hand-over: its own are kept.
    hand_over();
    age(&handed.join("preferences.json"), 30);
    storage::save(&path, &Preferences::default()).unwrap();
    let said = storage::take_hand_over(&handed, &path).unwrap();
    assert!(said.contains("newer: kept"), "{said}");
    assert_eq!(
        storage::load(&path).unwrap().language,
        crate::i18n::Language::En
    );
    // Older settings Home had of its own (a setup finished long ago): the app's are taken and
    // Home's are kept beside them, nothing lost.
    let older = Preferences {
        greeting_name: "Ana".into(),
        ..Preferences::default()
    };
    storage::save(&path, &older).unwrap();
    std::fs::write(&auth, r#"{"token":"old"}"#).unwrap();
    age(&path, 3600);
    hand_over();
    let said = storage::take_hand_over(&handed, &path).unwrap();
    assert!(said.contains("Home's own were older; kept as"), "{said}");
    assert_eq!(
        storage::load(&path).unwrap().language,
        crate::i18n::Language::ALL[1]
    );
    let kept = storage::load(&folder.join("preferences.json.before-hand-over")).unwrap();
    assert_eq!(kept.greeting_name, "Ana");
    assert_eq!(
        std::fs::read_to_string(folder.join("ha-auth.json.before-hand-over")).unwrap(),
        r#"{"token":"old"}"#
    );
    // A first setup Home never finished is not worth keeping.
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let unfinished = Preferences {
        setup_pending: true,
        ..Preferences::default()
    };
    storage::save(&path, &unfinished).unwrap();
    age(&path, 60);
    hand_over();
    let said = storage::take_hand_over(&handed, &path).unwrap();
    assert!(said.contains("an unfinished first setup"), "{said}");
    assert!(!folder.join("preferences.json.before-hand-over").exists());
    // One left over from long ago is not taken, and goes.
    hand_over();
    age(&handed.join("preferences.json"), 3600);
    storage::save(&path, &Preferences::default()).unwrap();
    age(&path, 7200);
    let said = storage::take_hand_over(&handed, &path).unwrap();
    assert!(said.contains("ignored"), "{said}");
    assert_eq!(
        storage::load(&path).unwrap().language,
        crate::i18n::Language::En
    );
    assert!(!handed.exists());
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn settings_runs_the_setup_again_and_back_returns_to_its_row() {
    let mut state = ready();
    open_menu_row(&mut state, crate::state::RUN_SETUP_ROW);
    assert_eq!(state.section, crate::state::SYSTEM_SECTION);
    state.reveal_focus(&controls(&state));
    state.scroll = state.scroll_goal;
    assert!(
        controls(&state)
            .iter()
            .any(|c| c.target == Target::Setting(crate::state::RUN_SETUP_ROW))
    );
    assert!(state.activate().is_empty());
    assert!(state.setup.is_some());
    assert!(!state.preferences.setup_pending);
    assert!(
        controls(&state)
            .iter()
            .all(|c| !matches!(c.target, Target::Setting(_) | Target::Nav(_)))
    );
    assert_eq!(state.back(), vec![Effect::Save]);
    assert!(state.setup.is_none());
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.focus, Target::Setting(crate::state::RUN_SETUP_ROW));
}

#[test]
fn the_tv_settings_circle_says_tv_settings() {
    let state = ready();
    let circles = view::header_circle_targets(&state);
    assert_eq!(circles[0].0, Target::TvSettings);
    assert_eq!(circles[0].2, "TV settings");
}

#[test]
fn setup_preview_follows_focus_and_says_when_ok_would_choose() {
    let mut state = ready();
    state.open_setup(false);
    // Welcome: the language in focus, before it is chosen.
    state.focus = Target::SetupChoice(3);
    assert_eq!(state.setup_shown_language(), crate::i18n::Language::ALL[3]);
    assert!(state.setup_preview_pending());
    state.focus = Target::SetupNext;
    assert_eq!(state.setup_shown_language(), state.preferences.language);
    assert!(!state.setup_preview_pending());
    state.activate();
    // Navigation sounds: Off in focus shows Off before it is chosen.
    state.focus = Target::SetupChoice(1);
    assert!(!state.setup_shown_sounds());
    assert!(state.setup_preview_pending());
    state.focus = Target::SetupNext;
    state.activate();
    // Greeting: Rude in focus shows Rude; once chosen, nothing is pending.
    state.focus = Target::SetupChoice(1);
    assert!(state.setup_shown_rude());
    assert!(state.setup_preview_pending());
    state.activate();
    assert!(!state.setup_preview_pending());
    // The preview fades to a new value within a step, not to a new step.
    state.tick();
    assert!(state.setup.as_ref().unwrap().preview_changed.is_none());
    state.focus = Target::SetupChoice(0);
    state.tick();
    assert!(state.setup.as_ref().unwrap().preview_changed.is_some());
    // Clock and weather: the format and unit in focus.
    state.focus = Target::SetupNext;
    state.activate();
    state.focus = Target::SetupChoice(0);
    assert!(!state.setup_shown_hour_24());
    assert!(state.setup_preview_pending());
    state.focus = Target::SetupNext;
    state.activate();
    state.focus = Target::SetupUnit(1);
    assert_eq!(state.setup_shown_unit(), crate::weather::Unit::Fahrenheit);
    assert!(state.setup_preview_pending());
    // Every step draws its preview without a control of its own.
    for step in 0..crate::setup::Step::ALL.len() {
        let mut state = ready();
        // The root helper's privacy step and Splendid as Home are steps too.
        state.unwanted = Some(Default::default());
        state.safety = Some(crate::safety_link::SafetyStatus {
            release: Some("webOS TV release 11.2.0".into()),
            ..Default::default()
        });
        state.open_setup(false);
        for _ in 0..step {
            state.focus = Target::SetupNext;
            state.activate();
        }
        let scene = scene(&state);
        assert!(
            scene
                .controls
                .iter()
                .all(|c| format!("{:?}", c.target).starts_with("Setup")),
            "step {step}"
        );
    }
}

#[test]
fn the_sounds_step_plays_a_sample_and_off_never_opens_the_sound_device() {
    let mut state = ready();
    state.preferences.ui_sounds = false;
    // Off: no click, and the device is not wanted, on Home or in the setup's other steps.
    assert!(!state.ui_sounds_heard());
    assert!(!state.ui_sounds_wanted());
    state.open_setup(false);
    assert!(!state.ui_sounds_wanted());
    state.focus = Target::SetupNext;
    state.activate();
    assert_eq!(
        state.setup.as_ref().map(|s| s.step),
        Some(crate::setup::Step::Sounds)
    );
    // The sounds step opens it for its sample; focus starts on Off, which stays silent.
    assert_eq!(state.focus, Target::SetupChoice(1));
    assert!(state.ui_sounds_wanted());
    assert!(!state.ui_sounds_heard());
    // Moving onto On clicks before On is chosen.
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::SetupChoice(0));
    assert!(state.ui_sounds_heard());
    assert!(!state.preferences.ui_sounds);
    // Leaving the step with Off kept: silent, and the device closes.
    state.focus = Target::SetupNext;
    state.activate();
    assert!(!state.ui_sounds_heard());
    assert!(!state.ui_sounds_wanted());
    // Chosen On, it clicks everywhere as before.
    state.back();
    state.focus = Target::SetupChoice(0);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.ui_sounds);
    state.focus = Target::SetupNext;
    state.activate();
    assert!(state.ui_sounds_heard());
    assert!(state.ui_sounds_wanted());
    // The preview's picture of the click: loud first, quiet at the end.
    let shape = crate::ui_sound::click_shape();
    assert_eq!(shape.len(), 24);
    assert!(shape[0] > 0.9 && shape[23] < 0.3);
}

#[test]
fn the_home_assistant_step_signs_in_as_settings_does_and_is_left_out_while_off() {
    use crate::setup::Step;
    use crate::smart_home::{Command, DiscoveredServer, Update};
    fn go_to(state: &mut State, step: Step) -> Vec<Effect> {
        let mut effects = vec![];
        while state.setup.as_ref().map(|s| s.step) != Some(step) {
            state.focus = Target::SetupNext;
            effects = state.activate();
        }
        effects
    }
    // The sign-in just started, with the QR code's session number.
    let pairing = |state: &State, server: &str| {
        Effect::HomeAssistant(Command::BeginPairing {
            server: server.into(),
            session: state.ha_pairing,
        })
    };
    let mut state = ready();
    state.preferences.smart_home.server_url.clear();
    state.open_setup(false);
    // After the weather: the phone sign-in starts, waiting for a server.
    let effects = go_to(&mut state, Step::HomeAssistant);
    assert_eq!(effects, vec![pairing(&state, "")]);
    assert_eq!(state.focus, Target::SetupHaAddress);
    assert_eq!(state.setup_position(Step::HomeAssistant), (5, 6));
    // An address typed on the keyboard; focus comes back to its row. on the keyboard, which comes back to its row.
    state.focus = Target::SetupHaAddress;
    assert!(state.activate().is_empty());
    assert!(state.text_input_active());
    state.text("http://192.0.2.20:8123");
    let effects = state.finish_text_input();
    assert_eq!(effects, vec![pairing(&state, "http://192.0.2.20:8123")]);
    assert_eq!(state.focus, Target::SetupHaAddress);
    // Or a server found on the network: OK on it signs in to that one.
    let url = "http://192.0.2.10:8123";
    state.accept_ha(Update::Discovered(DiscoveredServer {
        name: "Home".into(),
        url: url.into(),
        version: "2026.11.1".into(),
        ..Default::default()
    }));
    assert!(
        controls(&state)
            .iter()
            .any(|c| c.target == Target::SetupHaServer(0))
    );
    state.focus = Target::SetupHaServer(0);
    let effects = state.activate();
    assert_eq!(effects, vec![pairing(&state, url)]);
    assert_eq!(state.ha_address_draft, url);
    state.focus = Target::SetupHaToken;
    assert!(state.activate().is_empty());
    assert!(state.ha_token_qr);
    // Signed in on the phone: the setup stays, Continue is next, the Smart Home tab is on.
    state.accept_ha(Update::Authorized { server: url.into() });
    assert!(state.setup.is_some());
    assert_eq!(state.page, Page::Home);
    assert_eq!(state.focus, Target::SetupNext);
    assert_eq!(state.preferences.smart_home.server_url, url);
    assert!(state.show_smart_tab());
    state.focus = Target::SetupHaTab;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.smart_home.show_tab);
    // Leaving the step ends the sign-in listener.
    assert!(
        go_to(&mut state, Step::Favorites).contains(&Effect::HomeAssistant(Command::EndPairing))
    );
    // Signed in already, Run setup again shows the connection and starts no sign-in.
    state.focus = Target::SetupSkip;
    state.activate();
    state.open_setup(true);
    assert!(go_to(&mut state, Step::HomeAssistant).is_empty());
    assert_eq!(state.focus, Target::SetupNext);
    // With the Home Assistant add-on off there is no such step.
    let mut state = ready();
    state
        .preferences
        .addons
        .insert(crate::addons::Addon::SmartHome.id().into(), false);
    state.open_setup(false);
    assert!(!state.setup_steps().contains(&Step::HomeAssistant));
    go_to(&mut state, Step::Weather);
    state.focus = Target::SetupNext;
    state.activate();
    assert_eq!(state.setup.as_ref().map(|s| s.step), Some(Step::Favorites));
    assert_eq!(state.setup_position(Step::Favorites), (5, 5));
}

#[test]
fn home_assistant_is_looked_for_only_while_the_setup_or_the_connect_page_needs_it() {
    use crate::setup::Step;
    use crate::smart_home::{Command, Update};
    fn go_to(state: &mut State, step: Step) -> Vec<Effect> {
        let mut effects = vec![];
        assert!(state.setup_steps().contains(&step));
        while state.setup.as_ref().map(|s| s.step) != Some(step) {
            let forward = state.setup_steps().iter().position(|s| *s == step)
                > state
                    .setup
                    .as_ref()
                    .and_then(|setup| state.setup_steps().iter().position(|s| *s == setup.step));
            state.focus = if forward {
                Target::SetupNext
            } else {
                Target::SetupBack
            };
            effects = state.activate();
        }
        effects
    }
    let search_again = Effect::HomeAssistant(Command::Discover(true));
    let mut state = ready();
    state.preferences.smart_home.server_url.clear();
    // Home: no search, no mDNS daemon.
    assert!(!state.ha_discovery_wanted());
    assert_eq!(state.ha_discovery_change(), None);
    // The setup searches from its first step, so a server is usually listed by the time the
    // Home Assistant step shows.
    state.open_setup(false);
    assert_eq!(state.ha_discovery_change(), Some(true));
    assert_eq!(state.ha_searching, None);
    assert_eq!(state.ha_discovery_change(), None);
    state.accept_ha(Update::Searching(true));
    state.accept_ha(Update::Searching(false));
    // Nothing found by then: the step searches again, and shows it is searching.
    assert!(go_to(&mut state, Step::HomeAssistant).contains(&search_again));
    assert_eq!(state.ha_searching, None);
    assert_eq!(state.ha_discovery_change(), None);
    // Past the step the search stops; back on it, it starts again.
    go_to(&mut state, Step::Favorites);
    assert_eq!(state.ha_discovery_change(), Some(false));
    go_to(&mut state, Step::HomeAssistant);
    assert_eq!(state.ha_discovery_change(), Some(true));
    // A server found: the step doesn't search again when it opens.
    state.accept_ha(Update::Discovered(crate::smart_home::DiscoveredServer {
        name: "Home".into(),
        url: "http://192.0.2.10:8123".into(),
        version: "2026.12.0".into(),
        addresses: vec!["192.0.2.10:8123".into()],
    }));
    state.accept_ha(Update::Searching(false));
    go_to(&mut state, Step::Weather);
    assert!(!go_to(&mut state, Step::HomeAssistant).contains(&search_again));
    // Signed in: no search.
    state.accept_ha(Update::Authorized {
        server: "http://192.0.2.10:8123".into(),
    });
    assert_eq!(state.ha_discovery_change(), Some(false));
    // Closing the setup ends it too.
    state.preferences.smart_home.server_url.clear();
    assert_eq!(state.ha_discovery_change(), Some(true));
    state.focus = Target::SetupSkip;
    state.activate();
    assert_eq!(state.ha_discovery_change(), Some(false));
    // Settings › Smart Home › Connect searches while it is open.
    state.focus = Target::SmartConnect;
    state.activate();
    assert_eq!(state.ha_discovery_change(), Some(true));
    state.back();
    assert_eq!(state.ha_discovery_change(), Some(false));
    // With the add-on off, never.
    state
        .preferences
        .addons
        .insert(crate::addons::Addon::SmartHome.id().into(), false);
    state.open_setup(false);
    assert_eq!(state.ha_discovery_change(), None);
}

#[test]
fn the_home_assistant_step_says_it_is_searching_and_when_it_found_nothing() {
    use crate::renderer::Draw;
    use crate::setup::Step;
    use crate::smart_home::{DiscoveredServer, Update};
    let says = |state: &State, words: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, Draw::Text(t, ..) if t.as_str() == words))
    };
    let mut state = ready();
    state.preferences.smart_home.server_url.clear();
    state.open_setup(false);
    while state.setup.as_ref().map(|s| s.step) != Some(Step::HomeAssistant) {
        state.focus = Target::SetupNext;
        state.activate();
    }
    // Asked for, then running: it says so, and its spinner turns (redrawn by the idle loop).
    assert!(state.ha_search_shown());
    assert!(says(&state, "Searching for Home Assistant…"));
    assert!(says(&state, "Searching…"));
    assert!(state.ha_spinner().is_some());
    state.accept_ha(Update::Searching(true));
    assert!(state.ha_spinner().is_some());
    // Over with nothing found: it says so and points at the address; the spinner is gone.
    state.accept_ha(Update::Searching(false));
    assert!(says(
        &state,
        "No Home Assistant found. Enter its address below."
    ));
    assert!(says(&state, "Enter its address"));
    assert!(!says(&state, "Searching for Home Assistant…"));
    assert!(state.ha_spinner().is_none());
    // Found: the server's row, no search line.
    state.accept_ha(Update::Discovered(DiscoveredServer {
        name: "Home".into(),
        url: "http://192.0.2.10:8123".into(),
        version: "2026.12.0".into(),
        ..Default::default()
    }));
    assert!(!state.ha_search_shown());
    assert!(says(&state, "Home"));
    assert!(says(&state, "Choose a server"));
    // With reduced motion the spinner stands still: no redraws while searching.
    state.ha_servers.clear();
    state.accept_ha(Update::Searching(true));
    state.preferences.reduced_motion = true;
    assert!(says(&state, "Searching for Home Assistant…"));
    assert!(state.ha_spinner().is_none());
}

#[test]
fn only_the_qr_code_of_the_latest_sign_in_shows() {
    use crate::smart_home::{Command, Update};
    let qr = |session| Update::QrReady {
        session,
        authorize: Some("http://192.0.2.10:8123/auth/authorize?state=s".into()),
        fallback: "http://192.0.2.92:47821/token?n=x".into(),
    };
    let mut state = ready();
    state.preferences.smart_home.server_url.clear();
    state.focus = Target::SmartConnect;
    state.activate();
    let first = state.ha_pairing;
    state.accept_ha(qr(first));
    assert!(!state.ha_qr.is_empty());
    // A server chosen: the QR code shown goes at once, and the old sign-in's late QR code,
    // errors or end are not taken (its listener is gone).
    state.ha_servers.push(crate::smart_home::DiscoveredServer {
        name: "Home".into(),
        url: "http://192.0.2.10:8123".into(),
        ..Default::default()
    });
    state.focus = Target::SmartServer(0);
    assert_eq!(
        state.activate(),
        vec![Effect::HomeAssistant(Command::BeginPairing {
            server: "http://192.0.2.10:8123".into(),
            session: first + 1,
        })]
    );
    assert!(state.ha_qr.is_empty());
    state.accept_ha(qr(first));
    state.accept_ha(Update::PairingEnded {
        session: first,
        message: "QR code expired. Select New QR code.".into(),
    });
    assert!(state.ha_qr.is_empty());
    assert_eq!(state.ha_auth_status, "Starting phone sign-in…");
    // The new one's QR code shows; a failed attempt keeps it (it still answers)…
    state.accept_ha(qr(first + 1));
    assert!(!state.ha_qr.is_empty());
    assert_eq!(state.ha_auth_status, "Waiting for sign-in…");
    state.accept_ha(Update::PairingError {
        session: first + 1,
        message: "Home Assistant refused the sign-in".into(),
    });
    assert!(!state.ha_qr.is_empty());
    assert_eq!(state.ha_auth_status, "Home Assistant refused the sign-in");
    // …and its end takes it off the screen.
    state.accept_ha(Update::PairingEnded {
        session: first + 1,
        message: "QR code expired. Select New QR code.".into(),
    });
    assert!(state.ha_qr.is_empty() && state.ha_fallback_qr.is_empty());
    assert_eq!(state.ha_auth_status, "QR code expired. Select New QR code.");
    // New QR code: a new sign-in for the same server.
    state.focus = Target::SmartRetry;
    assert_eq!(
        state.activate(),
        vec![Effect::HomeAssistant(Command::BeginPairing {
            server: "http://192.0.2.10:8123".into(),
            session: first + 2,
        })]
    );
}

#[test]
fn the_home_assistant_step_says_why_a_sign_in_failed() {
    use crate::renderer::Draw;
    use crate::setup::Step;
    use crate::smart_home::Update;
    let shows = |state: &State, words: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, Draw::Text(t, ..) if t.contains(words)))
    };
    let mut state = ready();
    state.preferences.smart_home.server_url.clear();
    state.open_setup(false);
    while state.setup.as_ref().map(|s| s.step) != Some(Step::HomeAssistant) {
        state.focus = Target::SetupNext;
        state.activate();
    }
    state.ha_address_draft = "http://nas.local:8123".into();
    state.focus = Target::SetupHaRetry;
    state.activate();
    assert!(shows(&state, "Preparing…"));
    // The TV can't resolve the name: no sign-in QR code, and the step says why.
    state.accept_ha(Update::QrReady {
        session: state.ha_pairing,
        authorize: None,
        fallback: "http://192.0.2.92:47821/token?n=x".into(),
    });
    state.accept_ha(Update::PairingError {
        session: state.ha_pairing,
        message: "The TV can't find nas.local. Enter Home Assistant's IP address instead.".into(),
    });
    assert!(shows(&state, "No QR code"));
    assert!(shows(&state, "The TV can't find nas.local."));
    assert!(shows(&state, "address instead."));
    // An expired QR code leaves the screen, with what to do.
    state.focus = Target::SetupHaRetry;
    state.activate();
    state.accept_ha(Update::QrReady {
        session: state.ha_pairing,
        authorize: Some("http://192.0.2.10:8123/auth/authorize?state=s".into()),
        fallback: "http://192.0.2.92:47821/token?n=x".into(),
    });
    assert!(!state.ha_qr.is_empty());
    state.accept_ha(Update::PairingEnded {
        session: state.ha_pairing,
        message: "QR code expired. Select New QR code.".into(),
    });
    assert!(state.ha_qr.is_empty());
    assert!(shows(&state, "No QR code"));
    assert!(shows(&state, "QR code expired. Select New QR code."));
}

#[test]
fn back_on_the_home_assistant_step_the_chosen_server_gets_its_qr_code_again() {
    use crate::setup::Step;
    use crate::smart_home::Command;
    let mut state = ready();
    state.preferences.smart_home.server_url.clear();
    state.open_setup(false);
    while state.setup.as_ref().map(|s| s.step) != Some(Step::HomeAssistant) {
        state.focus = Target::SetupNext;
        state.activate();
    }
    state.ha_servers.push(crate::smart_home::DiscoveredServer {
        name: "Home".into(),
        url: "http://192.0.2.10:8123".into(),
        ..Default::default()
    });
    state.focus = Target::SetupHaServer(0);
    state.activate();
    state.focus = Target::SetupNext;
    assert!(
        state
            .activate()
            .contains(&Effect::HomeAssistant(Command::EndPairing))
    );
    state.focus = Target::SetupBack;
    let effects = state.activate();
    assert_eq!(
        effects,
        vec![Effect::HomeAssistant(Command::BeginPairing {
            server: "http://192.0.2.10:8123".into(),
            session: state.ha_pairing,
        })]
    );
}

#[test]
fn a_home_assistant_found_two_ways_is_listed_once() {
    use crate::smart_home::{DiscoveredServer, Update};
    let mut state = ready();
    let found = |name: &str, url: &str, version: &str, address: &str| {
        Update::Discovered(DiscoveredServer {
            name: name.into(),
            url: url.into(),
            version: version.into(),
            addresses: vec![address.into()],
        })
    };
    // By its usual name first, then by mDNS: one row, with the server's own name and version.
    state.accept_ha(found(
        "Home Assistant",
        "http://homeassistant.local:8123",
        "",
        "192.0.2.10:8123",
    ));
    state.accept_ha(found(
        "Home",
        "http://192.0.2.10:8123",
        "2026.12.0",
        "192.0.2.10:8123",
    ));
    state.accept_ha(found(
        "Home Assistant",
        "http://homeassistant:8123",
        "",
        "192.0.2.10:8123",
    ));
    assert_eq!(state.ha_servers.len(), 1);
    assert_eq!(state.ha_servers[0].name, "Home");
    assert_eq!(state.ha_servers[0].version, "2026.12.0");
    // Another server is another row.
    state.accept_ha(found(
        "Cabin",
        "http://192.0.2.11:8123",
        "2026.11.0",
        "192.0.2.11:8123",
    ));
    assert_eq!(state.ha_servers.len(), 2);
}

#[test]
fn the_picture_decoded_while_the_window_opens_is_the_one_the_first_frame_draws_and_frosts() {
    use crate::renderer::Draw;
    let assets = view::Assets {
        root: PathBuf::new(),
        version: "test".into(),
        metrics: Default::default(),
        catalog_metrics: Default::default(),
        active_heading: std::cell::Cell::new(crate::typography::HeadingFont::default()),
        active_text: std::cell::Cell::new(crate::typography::TextFont::default()),
        heading_pct: std::cell::Cell::new(100),
        text_pct: std::cell::Cell::new(100),
        artwork: crate::app_artwork::Service::new(false),
    };
    let video = crate::addons::Addon::VideoWallpaper.id();
    for (background, video_on) in [("forest", false), ("video", true), ("video", false)] {
        let mut preferences = Preferences {
            background: background.into(),
            ..Preferences::default()
        };
        preferences.addons.insert(video.into(), video_on);
        let state = State::new(preferences);
        let path = view::first_background(&state, &assets).unwrap();
        let draws = scene(&state).draw;
        let drawn = |wanted: &str| {
            draws.iter().any(
                |draw| matches!(draw, Draw::Image(p, ..) | Draw::TintedImage(p, ..) if p == wanted),
            )
        };
        assert!(drawn(&path), "{background}: {path} is not drawn");
        assert!(
            drawn(&format!("{path}#frost")),
            "{background}: {path} is not frosted"
        );
    }
}

#[test]
fn appearance_groups_its_rows_and_holds_reduced_motion() {
    use crate::renderer::Draw;
    use crate::state::{APPEARANCE_SECTION, REDUCED_MOTION_ROW};
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(APPEARANCE_SECTION);
    state.activate();
    // Under the accent's rows: text, motion and sound, screen, one after the other.
    state.focus = Target::AccentOption(2);
    for row in State::appearance_rows() {
        state.direction(Direction::Down, &controls(&state));
        state.scroll = state.scroll_goal;
        assert_eq!(state.focus, row);
    }
    for row in State::appearance_rows().into_iter().rev().skip(1) {
        state.direction(Direction::Up, &controls(&state));
        assert_eq!(state.focus, row);
    }
    let screen = scene(&state);
    for title in ["TEXT", "MOTION AND SOUND", "SCREEN"] {
        assert!(
            screen
                .draw
                .iter()
                .any(|d| matches!(d, Draw::Text(text, ..) if text == title)),
            "{title}"
        );
    }
    // Reduced motion is switched here, beside Navigation sounds.
    state.focus = Target::Setting(REDUCED_MOTION_ROW);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.reduced_motion);
    assert!(!crate::settings_hub::ids(0).contains(&REDUCED_MOTION_ROW));
    let setting = splendid_protocol::settings::find("general.reduced_motion").unwrap();
    assert_eq!(setting.page, splendid_protocol::settings::Page::Appearance);
}

#[test]
fn a_section_menu_scrolls_inside_its_panel_and_names_the_focused_row() {
    use crate::renderer::Draw;
    let mut state = ready();
    open_menu_row(&mut state, 11);
    let rows = crate::settings_hub::ids(crate::state::SYSTEM_SECTION);
    // The caption beside the list says what the focused row holds.
    let captions = |state: &State| -> Vec<String> {
        scene(state)
            .draw
            .iter()
            .filter_map(|d| match d {
                Draw::Text(text, ..) => Some(text.clone()),
                _ => None,
            })
            .collect()
    };
    assert!(
        captions(&state)
            .iter()
            .any(|t| t == "Features you can switch off entirely")
    );
    // Down to the last row: the list scrolls under a clip, never over the navigation.
    for _ in 0..rows.len() {
        state.direction(Direction::Down, &controls(&state));
        state.scroll = state.scroll_goal;
    }
    assert_eq!(state.focus, Target::Setting(*rows.last().unwrap()));
    assert!(state.scroll > 0.);
    let screen = scene(&state);
    let last = screen
        .controls
        .iter()
        .find(|c| c.target == state.focus)
        .unwrap();
    assert!(last.rect.y + last.rect.h <= 184. + 808. - 16.);
    let clip = screen
        .draw
        .iter()
        .find_map(|d| match d {
            Draw::Clip(Some(r)) if r.y >= 184. => Some(*r),
            _ => None,
        })
        .expect("the list is clipped to its panel");
    assert!(clip.y + clip.h <= 184. + 808.);
    // Right opens a page, and does nothing on a row that acts at once.
    assert_eq!(state.focus, Target::Setting(5));
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.focus, Target::Setting(5));
    // Left goes back to the section's row, as in every section; from the first row it and Up
    // reach the Back arrow.
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    state.activate();
    assert_eq!(state.focus, Target::Setting(rows[0]));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::SettingsBack);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(rows[0]));
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::SettingsBack);
}

#[test]
fn home_screen_gathers_what_home_shows_and_widgets_open_from_it() {
    use crate::home_care::RemoteBattery;
    use crate::state::{
        HOME_SCREEN_SECTION, REMOTE_BATTERY_ROW, SECTION_ORDER, SettingsLevel, WEATHER_SECTION,
        WIDGETS_ROW,
    };
    let mut state = ready();
    state.open(2);
    // Widgets is no longer a section of its own: it is with the clock and the greeting.
    assert!(!SECTION_ORDER.contains(&WEATHER_SECTION));
    state.focus = Target::Sidebar(HOME_SCREEN_SECTION);
    state.activate();
    assert_eq!(
        crate::settings_hub::ids(HOME_SCREEN_SECTION),
        vec![1, 6, WIDGETS_ROW, 0, REMOTE_BATTERY_ROW]
    );
    let on_screen = texts(&state);
    for name in [
        "Clock",
        "Greeting",
        "Widgets",
        "App names",
        "Remote battery",
    ] {
        assert!(on_screen.iter().any(|t| t == name), "{name}");
    }
    // The language and the setup are about all of Splendid: they are in System.
    assert!(!on_screen.iter().any(|t| t == "Language"));
    let system = crate::settings_hub::ids(crate::state::SYSTEM_SECTION);
    assert!(system.contains(&4) && system.contains(&crate::state::RUN_SETUP_ROW));

    // Widgets opens its page, and Back returns to its row, then to Home screen's.
    state.focus = Target::Setting(WIDGETS_ROW);
    state.activate();
    assert_eq!(
        state.settings_level,
        SettingsLevel::Widgets(crate::widgets::SettingsPage::Root)
    );
    assert_eq!(state.focus, Target::WidgetRow(0));
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.section, HOME_SCREEN_SECTION);
    assert_eq!(state.focus, Target::Setting(WIDGETS_ROW));
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Root);
    assert_eq!(state.focus, Target::Sidebar(HOME_SCREEN_SECTION));

    // The remote's battery after the date: OK goes through its choices and saves each.
    state.activate();
    state.focus = Target::Setting(REMOTE_BATTERY_ROW);
    assert_eq!(state.preferences.remote_battery, RemoteBattery::Low);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.remote_battery, RemoteBattery::Always);
    assert!(texts(&state).iter().any(|t| t == "Always"));
    // Right opens a page, never changes a value.
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.preferences.remote_battery, RemoteBattery::Always);
}

#[test]
fn media_gathers_stacks_continue_watching_and_playback() {
    use crate::state::{
        MEDIA_SECTION, SECTION_ORDER, STACKS_ROW, STACKS_SECTION, SYSTEM_SECTION, SettingsLevel,
    };
    let mut state = ready();
    state.open(2);
    // Stacks is no longer a section of its own: it is with the rest of what you watch.
    assert!(SECTION_ORDER.contains(&MEDIA_SECTION) && !SECTION_ORDER.contains(&STACKS_SECTION));
    state.focus = Target::Sidebar(MEDIA_SECTION);
    state.activate();
    assert_eq!(state.focus, Target::Setting(STACKS_ROW));
    assert_eq!(
        crate::settings_hub::ids(MEDIA_SECTION),
        vec![STACKS_ROW, 15, 14]
    );
    let on_screen = texts(&state);
    for name in ["Stacks", "Continue watching", "Playback"] {
        assert!(on_screen.iter().any(|t| t == name), "{name}");
    }
    let system = crate::settings_hub::ids(SYSTEM_SECTION);
    assert!(!system.contains(&14) && !system.contains(&15));

    // Stacks opens its list; a stack's page returns to the list, and the list to its row.
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.section, STACKS_SECTION);
    assert_eq!(state.focus, Target::StackRow(0));
    let add = Target::StackRow(state.preferences.stacks.len());
    state.focus = add.clone();
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::StackAdd);
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, add);
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.section, MEDIA_SECTION);
    assert_eq!(state.focus, Target::Setting(STACKS_ROW));
    // Left from the list goes back the same way.
    state.activate();
    state.direction(Direction::Down, &controls(&state));
    state.direction(Direction::Left, &controls(&state));
    if state.focus == Target::SettingsBack {
        state.activate();
    }
    assert_eq!(state.focus, Target::Setting(STACKS_ROW));

    // Continue watching and Playback open from here and return to their rows.
    for (row, level) in [(15, SettingsLevel::Watching), (14, SettingsLevel::Playback)] {
        state.focus = Target::Setting(row);
        state.activate();
        assert_eq!(state.settings_level, level);
        state.back();
        assert_eq!(state.settings_level, SettingsLevel::Section);
        assert_eq!(state.section, MEDIA_SECTION);
        assert_eq!(state.focus, Target::Setting(row));
    }
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Root);
    assert_eq!(state.focus, Target::Sidebar(MEDIA_SECTION));
}

#[test]
fn the_tv_section_holds_the_tvs_pages_and_each_returns_to_its_row() {
    use crate::home_care::TvPage;
    use crate::state::{
        APPS_ROW, PICTURE_ROW, POWER_ROW, SCREEN_CARE_ROW, SECTION_ORDER, SYSTEM_SECTION,
        SettingsLevel, TV_SECTION,
    };
    let mut state = ready();
    state.open(2);
    assert!(SECTION_ORDER.contains(&TV_SECTION));
    state.focus = Target::Sidebar(TV_SECTION);
    state.activate();
    // The TV's own settings come first; set-once care closes the list.
    assert_eq!(state.focus, Target::Setting(PICTURE_ROW));
    let on_screen = texts(&state);
    for name in [
        "Picture and sound",
        "Power",
        "Game",
        "Remote buttons",
        "Ambient light",
        "Screen time",
        "Privacy",
        "Screen care",
    ] {
        assert!(on_screen.iter().any(|t| t == name), "{name}");
    }
    // Nothing of the TV is left in System.
    let system = crate::settings_hub::ids(SYSTEM_SECTION);
    assert!(
        crate::settings_hub::ids(TV_SECTION)
            .iter()
            .all(|row| !system.contains(row))
    );

    // Picture and sound reads the TV when it opens, and Back returns to its row.
    assert_eq!(state.activate(), vec![Effect::Tv(None)]);
    assert_eq!(state.settings_level, SettingsLevel::Tv(TvPage::Picture));
    state.tv = Some(crate::tv_controls::demo());
    let on_screen = texts(&state);
    assert!(on_screen.iter().any(|t| t == "OLED light"));
    assert!(on_screen.iter().any(|t| t == "SOUND"));
    assert!(!on_screen.iter().any(|t| t == "Sleep timer"));
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::Setting(PICTURE_ROW));

    // Power holds the TV's timer and Splendid's idle power-off side by side, then what
    // happens now; restarting asks twice.
    state.focus = Target::Setting(POWER_ROW);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Tv(TvPage::Power));
    let on_screen = texts(&state);
    for name in [
        "Sleep timer",
        "Turn TV off when idle",
        "Quick Start+",
        "NOW",
    ] {
        assert!(on_screen.iter().any(|t| t == name), "{name}");
    }
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::TvRow(1));
    assert_eq!(state.preferences.idle_off_hours, 0);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.idle_off_hours, 1);
    state.focus = Target::TvRow(4);
    assert!(state.activate().is_empty());
    assert!(matches!(
        state.activate().as_slice(),
        [Effect::Tv(Some(change))] if change.id == "tv.restart"
    ));
    state.back();
    assert_eq!(state.focus, Target::Setting(POWER_ROW));

    state.focus = Target::Setting(SCREEN_CARE_ROW);
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::Tv(TvPage::ScreenCare));
    let on_screen = texts(&state);
    for name in ["Screen shift", "Pixel shift on Home", "Panel hours"] {
        assert!(on_screen.iter().any(|t| t == name), "{name}");
    }
    state.back();
    assert_eq!(state.focus, Target::Setting(SCREEN_CARE_ROW));

    // Apps is Splendid's own, in System: it asks the TV nothing, and opens on the apps in
    // memory.
    open_menu_row(&mut state, APPS_ROW);
    assert_eq!(state.section, SYSTEM_SECTION);
    assert!(state.activate().is_empty());
    assert_eq!(state.settings_level, SettingsLevel::Tv(TvPage::Apps));
    let on_screen = texts(&state);
    for name in ["Apps in memory", "Keep apps ready", "Memory for ready apps"] {
        assert!(on_screen.iter().any(|t| t == name), "{name}");
    }
    assert_eq!(state.activate(), vec![Effect::Running(None)]);
    state.back();
    assert_eq!(state.focus, Target::TvRow(0));
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::Setting(APPS_ROW));
}

#[test]
fn splendid_as_home_holds_the_power_on_rows_when_the_tv_has_root() {
    use crate::state::{
        HOME_AUTO_LAUNCH_ROW, HOME_BLOCK_UPDATES_ROW, HOME_WAKE_ROW, SettingsLevel,
    };
    let mut state = ready();
    open_menu_row(&mut state, 12);
    // The TV's updates are read each time the page opens.
    assert_eq!(state.activate(), vec![Effect::Tv(None)]);
    assert_eq!(state.settings_level, SettingsLevel::HomeTakeover);
    // Without root there is nothing to switch at power on.
    assert_eq!(
        state.home_rows(),
        vec![0, 1, 2, 3, HOME_BLOCK_UPDATES_ROW, 4]
    );
    let shown = |state: &State, row: usize| {
        controls(state)
            .iter()
            .any(|c| c.target == Target::HomeRow(row))
    };
    for _ in 0..8 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::HomeRow(4));
    assert!(!shown(&state, HOME_WAKE_ROW));

    // With root they sit above the server row, under their own heading, and no rows overlap.
    state.root = Some(Default::default());
    state.focus = Target::HomeRow(0);
    let mut order = vec![];
    for _ in 0..9 {
        if let Target::HomeRow(row) = state.focus {
            order.push(row);
        }
        let rows: Vec<_> = controls(&state)
            .into_iter()
            .filter(|c| matches!(c.target, Target::HomeRow(_)))
            .collect();
        for (i, a) in rows.iter().enumerate() {
            for b in &rows[i + 1..] {
                let apart = a.rect.y + a.rect.h <= b.rect.y || b.rect.y + b.rect.h <= a.rect.y;
                assert!(apart, "{:?} and {:?} overlap", a.target, b.target);
            }
        }
        state.direction(Direction::Down, &controls(&state));
        state.scroll = state.scroll_goal;
    }
    order.dedup();
    assert_eq!(
        order,
        vec![
            0,
            1,
            2,
            3,
            HOME_WAKE_ROW,
            HOME_AUTO_LAUNCH_ROW,
            HOME_BLOCK_UPDATES_ROW,
            4
        ]
    );
    let on_screen = texts(&state);
    assert!(on_screen.iter().any(|t| t == "AT POWER ON"));
    assert!(on_screen.iter().any(|t| t == "Open Splendid at power on"));

    // OK switches them through the root helper.
    state.focus = Target::HomeRow(HOME_WAKE_ROW);
    assert_eq!(
        state.activate(),
        vec![Effect::Root(Some(crate::platform::RootSet::Wake(true)))]
    );
    state.focus = Target::HomeRow(HOME_AUTO_LAUNCH_ROW);
    assert_eq!(
        state.activate(),
        vec![Effect::Root(Some(
            crate::platform::RootSet::HomeAutoLaunch(false)
        ))]
    );
    // Blocking the TV's updates keeps root, and Splendid as Home with it: it is here too.
    state.tv = Some(crate::tv_controls::demo());
    state.focus = Target::HomeRow(HOME_BLOCK_UPDATES_ROW);
    assert!(texts(&state).iter().any(|t| t == "Block TV updates"));
    assert!(matches!(
        state.activate().as_slice(),
        [Effect::Tv(Some(change))] if change.id == "tv.block_updates"
    ));
    // System no longer repeats them, nor a second way to LG's Home.
    let system = crate::settings_hub::ids(crate::state::SYSTEM_SECTION);
    assert!(!system.iter().any(|row| [7, 9, 10].contains(row)));
}

#[test]
fn open_lg_home_now_works_as_an_app_and_as_home() {
    let mut state = ready();
    // Opened as an app: LG's Home is an app like any other.
    state.focus = Target::HomeRow(3);
    assert_eq!(
        state.activate(),
        vec![Effect::Launch("com.webos.app.home".into())]
    );
    // As Home, LG's Home is under Splendid: the supervisor lets it through for now.
    state.safety = Some(crate::safety_link::SafetyStatus {
        mounted: true,
        ..Default::default()
    });
    assert_eq!(state.activate(), vec![Effect::Safety("lg-home")]);
}

#[test]
fn tv_status_page_lists_every_row_and_returns_to_its_row() {
    let mut state = ready();
    open_menu_row(&mut state, crate::state::TV_STATUS_ROW);
    state.telemetry = Some(splendid_protocol::Telemetry {
        cpu_percent: Some(28.),
        temperature_c: Some(60.),
        core_percent: Some(vec![Some(20.), None]),
        ..Default::default()
    });
    // The System row says how the TV is doing.
    let row_value = |state: &State| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == "CPU 28% · 60°C"))
    };
    assert!(row_value(&state));
    assert!(state.activate().is_empty());
    assert_eq!(state.settings_level, crate::state::SettingsLevel::TvStatus);
    assert_eq!(state.focus, Target::TvStatusRow(0));
    let rows = controls(&state)
        .iter()
        .filter(|c| matches!(c.target, Target::TvStatusRow(_)))
        .count();
    assert_eq!(rows, crate::tv_status::ROWS);
    // The remote walks the rows and stops at the last; OK changes nothing.
    for _ in 0..crate::tv_status::ROWS + 2 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::TvStatusRow(crate::tv_status::ROWS - 1));
    assert!(state.activate().is_empty());
    // Not animated: nothing asks for a redraw every frame.
    assert_eq!(scene(&state).settings_sidebar_key, 0);
    state.back();
    assert_eq!(state.focus, Target::Setting(crate::state::TV_STATUS_ROW));
    // With the add-on off, the page says where to turn it on.
    state
        .preferences
        .addons
        .insert(crate::addons::Addon::Telemetry.id().into(), false);
    assert!(state.activate().is_empty());
    assert!(scene(&state).draw.iter().any(|d| matches!(
        d,
        crate::renderer::Draw::Text(text, ..) if text.contains("Settings › System › Add-ons")
    )));
}

#[test]
fn remote_buttons_page_picks_what_a_button_opens() {
    let mut state = ready();
    open_menu_row(&mut state, crate::state::REMOTE_BUTTONS_ROW);
    state.inventory.apps = vec![
        crate::model::App::new("org.jellyfin.webos", "Jellyfin"),
        crate::model::App::new("com.webos.app.hdmi2", "HDMI 2"),
        crate::model::App::new(crate::platform::APP_ID, "Splendid"),
        crate::model::App::new("com.example.alpha", "alpha"),
    ];
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    // Nothing changed: LG's own, and the System row says so.
    assert!(shows(&state, "As LG has them"));
    assert!(state.activate().is_empty());
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::RemoteButtons
    );
    let rows = crate::remote_buttons::rows();
    assert_eq!(rows.len(), 10);
    let drawn = controls(&state)
        .iter()
        .filter(|c| matches!(c.target, Target::RemoteRow(_)))
        .count();
    assert_eq!(drawn, rows.len());
    assert!(shows(&state, "APP BUTTONS") && shows(&state, "OTHER BUTTONS"));

    // OK on Netflix lists LG's own first (checked), the fixed choices, then the apps by name:
    // no Splendid twice, no inputs twice.
    assert!(state.activate().is_empty());
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::Pick("remote.netflix")
    );
    assert_eq!(state.focus, Target::Pick(0));
    let choices = crate::shared_settings::choices(&state, rows[0]);
    let ids: Vec<_> = choices.iter().map(|(id, _)| id.as_str().unwrap()).collect();
    assert_eq!(&ids[..3], ["lg", "splendid", "nothing"]);
    assert_eq!(
        &ids[ids.len() - 2..],
        ["com.example.alpha", "org.jellyfin.webos"]
    );
    assert_eq!(
        ids.iter()
            .filter(|id| id.starts_with("com.webos.app.hdmi2"))
            .count(),
        1
    );
    assert!(!ids.contains(&crate::platform::APP_ID));
    // The remote reaches the last app; OK chooses it, saves, and goes back to the row.
    for _ in 0..choices.len() + 2 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::Pick(choices.len() - 1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.remote_keys.netflix, "org.jellyfin.webos");
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::RemoteButtons
    );
    assert_eq!(state.focus, Target::RemoteRow(0));
    assert!(shows(&state, "Jellyfin"));

    // The list opens on the current choice; Back leaves it unchanged.
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::Pick(choices.len() - 1));
    state.back();
    assert_eq!(state.focus, Target::RemoteRow(0));
    assert_eq!(state.preferences.remote_keys.netflix, "org.jellyfin.webos");

    // The ? button has no "Nothing": LG always opens something for it.
    let help = rows.iter().position(|s| s.id == "remote.help").unwrap();
    assert!(
        !crate::shared_settings::choices(&state, rows[help])
            .iter()
            .any(|(id, _)| id == "nothing")
    );

    // What the helper found: an older TV is left alone, a button the TV lacks says so.
    state.root = Some(Default::default());
    state.remote_status = Some(crate::remote_buttons::HelperStatus {
        mechanism: "filter".into(),
        ..Default::default()
    });
    assert!(shows(
        &state,
        "Needs webOS 11: this TV's buttons work the older way"
    ));
    state.remote_status = Some(crate::remote_buttons::HelperStatus {
        mechanism: "native".into(),
        buttons: vec!["netflix".into()],
        ..Default::default()
    });
    assert!(shows(&state, "Not on this TV's remote settings"));
    state.back();
    assert_eq!(
        state.focus,
        Target::Setting(crate::state::REMOTE_BUTTONS_ROW)
    );
    assert!(shows(&state, "1 changed"));
}

#[test]
fn remote_buttons_status_is_read_only_while_the_page_is_open() {
    let run = std::env::temp_dir().join(format!("splendid-remote-keys-{}", std::process::id()));
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(
        run.join("remote-keys.json"),
        r#"{"mechanism":"native","buttons":["netflix","guide"],"held":["guide"]}"#,
    )
    .unwrap();
    let mut state = ready();
    let mut at = None;
    crate::remote_buttons::tick(&mut state, Some(&run), &mut at);
    assert!(state.remote_status.is_none(), "closed: nothing read");
    state.open(2);
    state.section = crate::state::TV_SECTION;
    state.settings_level = crate::state::SettingsLevel::RemoteButtons;
    crate::remote_buttons::tick(&mut state, Some(&run), &mut at);
    let status = state.remote_status.clone().unwrap();
    assert_eq!(status.mechanism, "native");
    assert_eq!(status.held, ["guide"]);
    let _ = std::fs::remove_dir_all(run);
}

#[test]
fn privacy_status_reads_the_blocker_alone_too() {
    let run = std::env::temp_dir().join(format!("splendid-privacy-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&run);
    std::fs::create_dir_all(&run).unwrap();
    assert_eq!(crate::privacy::HelperStatus::read(&run), None);
    std::fs::write(run.join("adblock.json"), r#"{"on":true,"names":57}"#).unwrap();
    let status = crate::privacy::HelperStatus::read(&run).unwrap();
    assert!(status.held.is_empty());
    assert_eq!(status.blocker.unwrap().names, 57);
    std::fs::write(run.join("privacy.json"), r#"{"held":["ads"]}"#).unwrap();
    let status = crate::privacy::HelperStatus::read(&run).unwrap();
    assert_eq!(status.held, ["ads"]);
    assert!(status.blocker.unwrap().on);
    let _ = std::fs::remove_dir_all(run);
}

#[test]
fn privacy_page_keeps_kinds_off_and_reads_what_is_on() {
    let mut state = ready();
    open_menu_row(&mut state, crate::state::PRIVACY_ROW);
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    assert!(shows(&state, "As LG has it"));
    // Opening the page reads "On now" from the TV.
    assert_eq!(state.activate(), vec![Effect::Tv(None)]);
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Privacy);
    assert_eq!(crate::privacy::rows().len(), crate::privacy::ROWS);
    let drawn = controls(&state)
        .iter()
        .filter(|c| matches!(c.target, Target::PrivacyRow(_)))
        .count();
    assert_eq!(drawn, crate::privacy::ROWS);
    assert!(shows(&state, "WHAT LG COLLECTS") && shows(&state, "ON THIS TV"));
    // Not read yet, then what the TV said.
    assert!(shows(&state, "…"));
    state.tv = Some(crate::tv_controls::demo());
    assert!(shows(
        &state,
        "Viewing information, ad tracking · ACR running"
    ));

    // OK keeps viewing information off, and OK again gives it back to LG's menus.
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.privacy.viewing, "off");
    assert!(shows(&state, "Kept off"));
    // The helper's note for a kind kept off replaces its description.
    state.privacy_status = Some(crate::privacy::HelperStatus {
        held: vec!["viewing".into()],
        notes: [(
            "viewing".to_owned(),
            "The TV took the change but kept it on".to_owned(),
        )]
        .into(),
        blocker: None,
    });
    assert!(shows(&state, "The TV took the change but kept it on"));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.privacy.viewing, "lg");
    assert!(!shows(&state, "The TV took the change but kept it on"));

    // The remote reaches the last row, Found on this TV: without the root helper, OK does
    // nothing there. OK on "On now" reads it again.
    for _ in 0..crate::privacy::ROWS + 2 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::PrivacyRow(crate::privacy::ROWS - 1));
    assert!(state.activate().is_empty());
    assert!(state.setup.is_none());
    let row = |id: &str| {
        Target::PrivacyRow(
            crate::privacy::rows()
                .iter()
                .position(|s| s.id == id)
                .unwrap(),
        )
    };
    state.focus = row("privacy.status");
    assert_eq!(state.activate(), vec![Effect::Tv(None)]);

    // LG's own switches for its ads and tips sit with the ad blocker: they show what the TV
    // has, and OK changes it on the TV.
    assert!(shows(&state, "ADS AND TIPS"));
    assert!(shows(&state, "LG ads and promotions") && shows(&state, "Smart Tips"));
    state.focus = row("tv.promotions");
    assert_eq!(
        state.activate(),
        vec![Effect::Tv(Some(crate::tv_controls::Change {
            id: "tv.promotions",
            value: json!(true),
        }))]
    );
    // They are on no other page.
    assert!(crate::home_care::TvPage::ALL.into_iter().all(|page| {
        splendid_protocol::settings::on_page(page.schema())
            .all(|s| s.id != "tv.promotions" && s.id != "tv.smart_tips")
    }));

    // The ad blocker is off until asked for; its note follows the helper's status.
    state.focus = row("privacy.blocker");
    assert!(!state.preferences.privacy.blocker);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.privacy.blocker);
    assert_eq!(crate::privacy::row_value(&state), "Ad blocker on");
    state.privacy_status = Some(crate::privacy::HelperStatus {
        blocker: Some(crate::privacy::BlockerStatus {
            on: true,
            names: 57,
            error: None,
        }),
        ..Default::default()
    });
    assert!(shows(
        &state,
        "Blocking 57 names · apps already open may take a minute"
    ));
    state
        .privacy_status
        .as_mut()
        .unwrap()
        .blocker
        .as_mut()
        .unwrap()
        .error = Some("no mount".into());
    assert!(shows(&state, "Couldn't block: no mount"));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.privacy.blocker);
    assert!(!shows(&state, "Couldn't block: no mount"));

    state.focus = Target::PrivacyRow(3);
    assert_eq!(state.activate(), vec![Effect::Save]);
    state.back();
    assert_eq!(state.focus, Target::Setting(crate::state::PRIVACY_ROW));
    assert!(shows(&state, "1 kept off"));
    // A hand-edited value that is no choice is LG's.
    let mut p: crate::model::Preferences =
        serde_json::from_value(serde_json::json!({"privacy": {"ads": "maybe"}})).unwrap();
    p.sanitize();
    assert_eq!(p.privacy.ads, "lg");
}

#[test]
fn game_page_sets_moonlight_and_points_to_the_server_page() {
    let mut state = ready();
    open_menu_row(&mut state, crate::state::GAME_ROW);
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    assert!(shows(&state, "Game") && shows(&state, "As LG has it"));
    // Opening reads nothing from the TV: its game settings are the HDMI input's.
    assert_eq!(state.activate(), vec![]);
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Game);
    let drawn = controls(&state)
        .iter()
        .filter(|c| matches!(c.target, Target::GameRow(_)))
        .count();
    assert_eq!(drawn, crate::game::ROWS);
    assert!(shows(&state, "MOONLIGHT") && shows(&state, "GAME OPTIMIZER"));
    assert!(shows(&state, "Server page"));

    // OK switches Moonlight on; the helper's status shows under it.
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.game.moonlight);
    state.game_status = Some(crate::game::HelperStatus {
        on: true,
        was: Some("cinema".into()),
        error: None,
    });
    assert!(shows(
        &state,
        "In Game Optimizer now; Cinema comes back after"
    ));
    state.game_status = Some(crate::game::HelperStatus {
        error: Some("this TV has no Game Optimizer for apps".into()),
        ..Default::default()
    });
    assert!(shows(
        &state,
        "Couldn't: this TV has no Game Optimizer for apps"
    ));
    // The second row only points elsewhere.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::GameRow(1));
    assert_eq!(state.activate(), vec![]);
    state.back();
    assert_eq!(state.focus, Target::Setting(crate::state::GAME_ROW));
    assert!(shows(&state, "Moonlight: game mode"));
}

#[test]
fn the_launcher_never_reads_the_game_inputs_settings() {
    struct Count(std::cell::RefCell<Vec<String>>);
    impl crate::tv_controls::Luna for Count {
        fn call(&self, uri: &str, payload: serde_json::Value) -> Result<serde_json::Value, String> {
            self.0.borrow_mut().push(format!("{uri} {payload}"));
            Ok(serde_json::json!({"returnValue": true, "settings": {}}))
        }
        fn root_shell(&self, command: &str) -> Result<String, String> {
            self.0.borrow_mut().push(command.into());
            Ok("root\n".into())
        }
    }
    let luna = Count(std::cell::RefCell::default());
    crate::tv_controls::read(&luna);
    let calls = luna.0.borrow();
    assert!(!calls.is_empty());
    // Nor PicCap and Hue Sync, which start when asked: only their own page reads them.
    assert!(calls.iter().all(|c| !c.contains("gameGenre")
        && !c.contains("utp.extinputs")
        && !c.contains("piccap")
        && !c.contains("huesync")));
    drop(calls);
    crate::tv_controls::read_ambient(&luna);
    assert!(luna.0.borrow().last().unwrap().contains("huesync"));
}

#[test]
fn ambient_light_page_reads_when_opened_and_shows_hue_sync_once_it_answers() {
    use crate::tv_controls::{Change, TvState};
    let mut state = ready();
    open_menu_row(&mut state, crate::state::AMBIENT_ROW);
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    let rows = |state: &State| {
        controls(state)
            .iter()
            .filter(|c| matches!(c.target, Target::AmbientRow(_)))
            .count()
    };
    assert!(shows(&state, "Ambient light") && shows(&state, "PicCap, Hue Sync"));
    // Opening asks the TV; until it answers, only the two apps show.
    assert_eq!(state.activate(), vec![Effect::Ambient(None)]);
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Ambient);
    assert_eq!(rows(&state), 2);
    assert!(shows(&state, "…"));

    state.ambient_light = Some(crate::tv_controls::demo_ambient());
    assert_eq!(rows(&state), 10);
    assert!(shows(&state, "PHILIPS HUE") && shows(&state, "Connected · Living room"));
    assert!(shows(&state, "Hue Sync following the picture"));
    // OK on PicCap starts it; nothing else is sent until the TV answers.
    assert_eq!(
        state.activate(),
        vec![Effect::Ambient(Some(Change {
            id: "ambient.piccap",
            value: serde_json::json!(true),
        }))]
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::AmbientRow(1));
    assert_eq!(state.activate(), vec![]);
    state.ambient_light_busy = None;
    // Hue Sync takes its time: the row says so meanwhile.
    assert_eq!(
        state.activate(),
        vec![Effect::Ambient(Some(Change {
            id: "ambient.huesync",
            value: serde_json::json!(false),
        }))]
    );
    assert!(shows(&state, "Stopping…"));
    state.ambient_light_busy = None;

    // Neither app installed: the rows say how to get them, and OK reads again.
    state.ambient_light = Some(TvState {
        values: Default::default(),
        root: true,
    });
    assert_eq!(rows(&state), 2);
    assert!(shows(&state, "Not installed"));
    assert!(shows(
        &state,
        "Install PicCap from the Homebrew Channel; it feeds a Hyperion server"
    ));
    state.focus = Target::AmbientRow(0);
    assert_eq!(state.activate(), vec![Effect::Ambient(None)]);
    // Without root nothing can be read.
    state.ambient_light = Some(TvState::default());
    assert!(shows(&state, "Needs root"));

    state.ambient_light = Some(crate::tv_controls::demo_ambient());
    state.back();
    assert_eq!(state.focus, Target::Setting(crate::state::AMBIENT_ROW));
    assert!(shows(&state, "Hue Sync on"));
}

#[test]
fn screen_time_page_sets_limits_from_lists_and_shows_todays_time() {
    let mut state = ready();
    open_menu_row(&mut state, crate::state::SCREEN_TIME_ROW);
    state.inventory.apps = vec![
        crate::model::App::new("org.jellyfin.webos", "Jellyfin"),
        crate::model::App::new("com.webos.app.hdmi2", "HDMI 2"),
        crate::model::App::new(crate::platform::APP_ID, "Splendid"),
    ];
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    let rows = |state: &State| {
        controls(state)
            .iter()
            .filter(|c| matches!(c.target, Target::ScreenTimeRow(_)))
            .count()
    };
    let row = |state: &State, id: &str| {
        crate::screen_time::rows(state)
            .iter()
            .position(|s| s.id == id)
            .unwrap()
    };
    assert!(shows(&state, "Screen time") && shows(&state, "Off"));
    assert!(state.activate().is_empty());
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::ScreenTime
    );
    assert_eq!(state.focus, Target::ScreenTimeRow(0));
    // No bedtime, no apps: their follow-on rows stay away. Record watch time, which the limits
    // are counted with, closes the page.
    assert_eq!(rows(&state), 8);
    assert!(shows(&state, "SCREEN TIME") && shows(&state, "APPS"));
    assert!(shows(&state, "WATCH TIME") && shows(&state, "Record watch time"));
    assert_eq!(row(&state, "home.watch_time"), 7);
    assert!(!shows(&state, "Bedtime ends"));

    // The switch brings Record watch time with it, and says so.
    assert!(!state.preferences.watch_time);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.screen_time.on && state.preferences.watch_time);
    assert!(
        state
            .notice
            .as_ref()
            .is_some_and(|(text, _)| text.starts_with("Record watch time is on too"))
    );
    // Off again leaves watch time as it is.
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.screen_time.on && state.preferences.watch_time);
    assert_eq!(state.activate(), vec![Effect::Save]);

    // A day's limit is chosen from a list that opens on the current one.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::ScreenTimeRow(1));
    assert!(state.activate().is_empty());
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::Pick("screen_time.daily")
    );
    assert_eq!(state.focus, Target::Pick(0));
    assert!(shows(&state, "No limit") && shows(&state, "8 hours"));
    for _ in 0..4 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.screen_time.daily, 120);
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::ScreenTime
    );
    assert_eq!(state.focus, Target::ScreenTimeRow(1));
    assert!(shows(&state, "2 hours"));

    // A bedtime brings its end with it.
    state.focus = Target::ScreenTimeRow(row(&state, "screen_time.bedtime"));
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::Pick(0));
    for _ in 0..6 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.screen_time.bedtime, "21:30");
    assert_eq!(rows(&state), 9);
    assert!(shows(&state, "Bedtime ends") && shows(&state, "07:00"));

    // An app: the inputs, then the TV's apps by name, without Splendid.
    let app_row = row(&state, "screen_time.app_1");
    state.focus = Target::ScreenTimeRow(app_row);
    assert!(state.activate().is_empty());
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::Pick("screen_time.app_1")
    );
    assert!(shows(&state, "App 1") && shows(&state, "Live TV"));
    let setting = splendid_protocol::settings::find("screen_time.app_1").unwrap();
    let choices = crate::shared_settings::choices(&state, setting);
    let labels: Vec<_> = choices.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(
        labels,
        [
            "No app", "Live TV", "HDMI 1", "HDMI 2", "HDMI 3", "HDMI 4", "Jellyfin"
        ]
    );
    for _ in 0..choices.len() {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.screen_time.app_1, "org.jellyfin.webos");
    assert_eq!(state.focus, Target::ScreenTimeRow(app_row));
    // Its time and what happens at its limit come in.
    assert_eq!(rows(&state), 11);
    assert!(shows(&state, "Jellyfin") && shows(&state, "App 1 each day"));
    assert!(shows(&state, "Go to Home"));
    // "Then" lists carry their page's sense.
    state.focus = Target::ScreenTimeRow(row(&state, "screen_time.app_action"));
    assert!(state.activate().is_empty());
    assert!(shows(&state, "At an app's limit"));
    state.back();
    assert_eq!(
        state.focus,
        Target::ScreenTimeRow(row(&state, "screen_time.app_action"))
    );

    // Today's time, as the helper counts it.
    state.root = Some(Default::default());
    state.screen_time_status = Some(crate::screen_time::HelperStatus {
        watched: Some(3900),
        left: Some(1500),
        apps: [("org.jellyfin.webos".to_owned(), 1200)].into(),
        ..Default::default()
    });
    assert!(shows(&state, "Today: 1 h 05 min · 25 min left"));
    assert!(shows(&state, "Today: 20 min"));
    assert!(shows(&state, "25 min left today"));
    state.screen_time_status = Some(crate::screen_time::HelperStatus {
        paused: Some("Paused: Record watch time is off".into()),
        ..Default::default()
    });
    assert!(shows(&state, "Paused: Record watch time is off"));
    // Record watch time is switched on this page too.
    state.focus = Target::ScreenTimeRow(row(&state, "home.watch_time"));
    assert!(state.preferences.watch_time);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.watch_time);

    state.back();
    assert_eq!(state.focus, Target::Setting(crate::state::SCREEN_TIME_ROW));
    assert!(shows(&state, "2 h, bed 21:30, 1 app"));
    // Too many to name: how many.
    state.preferences.screen_time.daily = 90;
    state.preferences.screen_time.app_2 = "com.webos.app.livetv".into();
    assert!(shows(&state, "4 limits"));
}

#[test]
fn screen_time_status_is_read_only_while_its_page_is_open() {
    let run = std::env::temp_dir().join(format!("splendid-screen-time-{}", std::process::id()));
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(
        run.join("screen-time.json"),
        r#"{"watched":600,"apps":{"com.webos.app.livetv":60}}"#,
    )
    .unwrap();
    let mut state = ready();
    let mut at = None;
    crate::screen_time::tick(&mut state, Some(&run), &mut at);
    assert!(state.screen_time_status.is_none(), "closed: nothing read");
    state.open(2);
    state.section = crate::state::TV_SECTION;
    state.settings_level = crate::state::SettingsLevel::Pick("screen_time.app_2");
    crate::screen_time::tick(&mut state, Some(&run), &mut at);
    let status = state.screen_time_status.clone().unwrap();
    assert_eq!(status.watched, Some(600));
    assert_eq!(status.apps["com.webos.app.livetv"], 60);
    let _ = std::fs::remove_dir_all(run);
}

#[test]
fn service_menu_opens_only_once_allowed_and_confirmed() {
    use crate::tv_controls::Change;
    let mut state = ready();
    // Its row is in System, under ADVANCED.
    let entry = Target::Setting(crate::state::SERVICE_MENU_ROW);
    open_menu_row(&mut state, crate::state::SERVICE_MENU_ROW);
    assert_eq!(state.section, crate::state::SYSTEM_SECTION);
    state.tv = Some(crate::tv_controls::demo());
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    let notice = |state: &State| state.notice.as_ref().map(|(t, _)| t.clone());
    assert!(shows(&state, "Service menu") && shows(&state, "Closed"));
    // Opening the page reads what this TV has of LG's menus.
    assert_eq!(state.activate(), vec![Effect::Tv(None)]);
    assert_eq!(
        state.settings_level,
        crate::state::SettingsLevel::ServiceMenu
    );
    let rows = crate::service_menu::rows();
    assert_eq!(rows.len(), 4);
    let at = |id: &str| rows.iter().position(|s| s.id == id).unwrap();
    assert!(shows(&state, "Closed until Allow opening is on"));
    assert!(shows(&state, "Turn on Allow opening first"));

    // Closed: neither an open nor the lock reaches the TV.
    for id in ["service.in_start", "service.locked"] {
        state.focus = Target::ServiceRow(at(id));
        assert!(state.activate().is_empty());
        assert!(
            notice(&state)
                .unwrap()
                .ends_with("turn on Allow opening first")
        );
        assert!(
            state.activate().is_empty(),
            "a second OK doesn't get past it"
        );
    }

    // Allowed: each open asks for OK once more.
    state.focus = Target::ServiceRow(at("service.allowed"));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.service_menu);
    state.focus = Target::ServiceRow(at("service.ez_adjust"));
    assert!(state.activate().is_empty());
    assert_eq!(
        notice(&state).as_deref(),
        Some("Press OK again: Open EZ Adjust")
    );
    assert_eq!(
        state.activate(),
        vec![Effect::Tv(Some(Change {
            id: "service.ez_adjust",
            value: serde_json::Value::Null,
        }))]
    );
    // The first OK on another row doesn't count for this one.
    state.focus = Target::ServiceRow(at("service.in_start"));
    assert!(state.activate().is_empty());
    state.focus = Target::ServiceRow(at("service.ez_adjust"));
    assert!(state.activate().is_empty());

    // Showing the full menu asks once more; locking it again doesn't.
    state.focus = Target::ServiceRow(at("service.locked"));
    assert!(shows(&state, "On"));
    assert!(state.activate().is_empty());
    assert_eq!(
        state.activate(),
        vec![Effect::Tv(Some(Change {
            id: "service.locked",
            value: serde_json::json!(false),
        }))]
    );
    state
        .tv
        .as_mut()
        .unwrap()
        .values
        .insert("service.locked", serde_json::json!(false));
    assert_eq!(
        state.activate(),
        vec![Effect::Tv(Some(Change {
            id: "service.locked",
            value: serde_json::json!(true),
        }))]
    );
    // A TV without the lock says so, and OK does nothing there.
    state.tv.as_mut().unwrap().values.remove("service.locked");
    assert!(shows(&state, "Not on this TV"));
    assert!(shows(&state, "This TV doesn't lock its service menu"));
    assert!(state.activate().is_empty());

    state.back();
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Section);
    assert_eq!(state.focus, entry);
    assert!(shows(&state, "Allowed"));
}

#[test]
fn a_drawn_screensaver_starts_on_a_quiet_home_and_lgs_takes_over_at_the_tvs_time() {
    use crate::saver::Style;
    use crate::tv_controls::Change;
    use std::time::{Duration, Instant};
    let mut state = State::new(Preferences::default());
    state.preferences.background = "video".into();
    // Out of the box: Starfield after 2 minutes, before LG's own at the TV's 3.
    state.saver_minutes = Some(3);
    state.last_input = Instant::now() - Duration::from_secs(60);
    state.tick();
    assert!(state.saver.is_none());
    state.last_input = Instant::now() - Duration::from_secs(2 * 60);
    state.tick();
    assert!(state.ambient_on());
    assert_eq!(
        state.saver.as_ref().map(|s| s.style),
        Some(Style::Starfield)
    );
    assert!(state.saver_showing());
    assert!(state.idle_tick(true).is_empty(), "LG's time has not come");
    // At the TV's own time LG's saver takes over, drawn saver or not: the video wallpaper hands
    // over to it, and nothing holds it back.
    state.last_input = Instant::now() - Duration::from_secs(3 * 60);
    if state.effective_background() == "video" {
        assert_eq!(
            state.idle_tick(true),
            vec![Effect::Tv(Some(Change::screen_saver()))]
        );
    }
    // The Wallpaper style draws nothing.
    let mut state = State::new(Preferences::default());
    state.preferences.saver.style = "wallpaper".into();
    state.last_input = Instant::now() - Duration::from_secs(2 * 60);
    state.tick();
    assert!(state.ambient_on() && state.saver.is_none());
}

#[test]
fn no_screensaver_behind_an_app_or_on_the_way_back_from_one() {
    use std::time::{Duration, Instant};
    let mut state = State::new(Preferences::default());
    state.preferences.background = "video".into();
    state.saver_minutes = Some(30);
    // YouTube in front for ten minutes: Splendid's window is hidden, nobody presses its keys.
    state.on_screen = false;
    state.last_input = Instant::now() - Duration::from_secs(10 * 60);
    state.tick();
    assert!(
        !state.ambient_on() && state.saver.is_none(),
        "nothing starts behind an app"
    );
    // On webOS an app may only take the focus, not hide the window.
    state.on_screen = true;
    state.focused = false;
    state.tick();
    assert!(
        !state.ambient_on() && state.saver.is_none(),
        "nor behind an app with the remote"
    );
    // Back from it: Home as it was, and the idle time counts from now.
    state.back_in_front();
    assert!(state.focused);
    state.tick();
    assert!(!state.ambient_on() && state.saver.is_none());
    // A saver that was showing when an app came over (a streaming button) is gone on return.
    state.last_input = Instant::now() - Duration::from_secs(10 * 60);
    state.tick();
    assert!(state.ambient_on() && state.saver_showing());
    state.on_screen = false;
    state.saver = None;
    state.on_screen = true;
    state.back_in_front();
    assert!(state.ambient.is_none() && state.saver.is_none());
    assert!(state.last_input.elapsed() < Duration::from_secs(5));
}

#[test]
fn any_key_ends_a_drawn_screensaver_and_random_changes_each_time() {
    use std::time::{Duration, Instant};
    let mut state = ready();
    state.preferences.background = "video".into();
    state.preferences.saver.style = "random".into();
    let mut seen = vec![];
    for _ in 0..4 {
        state.last_input = Instant::now() - Duration::from_secs(10 * 60);
        state.tick();
        let style = state.saver.as_ref().unwrap().style;
        assert_ne!(seen.last(), Some(&style), "never the same twice in a row");
        seen.push(style);
        // Left (which flips the clip under the cleared Home) wakes from a drawn one.
        let focus = state.focus.clone();
        assert_eq!(state.direction(Direction::Left, &controls(&state)), vec![]);
        assert_eq!(state.focus, focus);
        assert!(!state.ambient_on() && !state.saver_showing());
        // It fades out, then goes.
        state.input_seen();
        state.saver.as_mut().unwrap().ended = Some(Instant::now() - Duration::from_secs(1));
        state.tick();
        assert!(state.saver.is_none());
    }
    // Drawn over everything on screen, black first.
    state.last_input = Instant::now() - Duration::from_secs(10 * 60);
    state.tick();
    let draw = scene(&state).draw;
    let black = draw.iter().rposition(|d| {
        matches!(d, crate::renderer::Draw::Shape(r, _, _, [0., 0., 0., _]) if r.w == 1920. && r.h == 1080.)
    });
    let black = black.expect("the saver's black");
    assert!(
        !draw[black..].iter().any(|d| matches!(
            d,
            crate::renderer::Draw::Image(..) | crate::renderer::Draw::AppImage(..)
        )),
        "nothing of Home over the saver"
    );
    assert!(black > 0, "over Home");
    assert!(!state.activate().contains(&Effect::Save));
    assert!(!state.saver_showing());
}

#[test]
fn screensaver_page_sets_style_and_brightness_and_previews() {
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open(2);
    state.section = crate::state::APPEARANCE_SECTION;
    state.settings_level = SettingsLevel::Section;
    state.focus = Target::Screensaver;
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    // Starfield out of the box.
    assert!(shows(&state, "Starfield, 2 min"));
    state.preferences.saver.style = "wallpaper".into();
    assert!(shows(&state, "Wallpaper, 2 min"));
    assert_eq!(state.activate(), vec![]);
    assert_eq!(state.settings_level, SettingsLevel::Screensaver);
    let drawn = controls(&state)
        .iter()
        .filter(|c| matches!(c.target, Target::SaverRow(_)))
        .count();
    assert_eq!(drawn, crate::screensaver::ROWS);
    assert!(shows(&state, "Home clears away to the wallpaper"));
    assert!(shows(&state, "For the drawn styles"));
    // Start after, against LG's own time on the TV.
    state.saver_minutes = Some(3);
    assert!(shows(
        &state,
        "Then LG's own screen saver at 3 min, the TV's time"
    ));
    state.preferences.screensaver_minutes = 5;
    assert!(shows(&state, "LG's own screen saver comes first, at 3 min"));
    state.preferences.screensaver_minutes = 2;
    // Preview needs a drawn style.
    state.focus = Target::SaverRow(3);
    assert_eq!(state.activate(), vec![]);
    assert!(state.saver.is_none() && state.notice.is_some());
    // OK on Style: the next one, previewed live on the left.
    state.focus = Target::SaverRow(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.saver.style, "clock");
    assert!(shows(&state, "The time and date, moving every minute"));
    assert_ne!(scene(&state).settings_sidebar_key, 0, "the preview moves");
    // Brightness: OK takes the next preset (from full, round to the dimmest), Left and Right
    // a step.
    state.focus = Target::SaverRow(2);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.saver.brightness, 35);
    state.activate();
    assert_eq!(state.preferences.saver.brightness, 50);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.preferences.saver.brightness, 45);
    state.direction(Direction::Right, &controls(&state));
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.preferences.saver.brightness, 55);
    assert_eq!(state.focus, Target::SaverRow(2));
    assert!(shows(&state, "55 %"));
    // Preview: the saver now, until any key.
    state.focus = Target::SaverRow(3);
    state.activate();
    assert!(state.saver_showing() && state.ambient_on());
    state.back();
    assert!(!state.saver_showing());
    assert_eq!(state.settings_level, SettingsLevel::Screensaver);
    // LG's own screen saver has its rows here too, under its heading: whether it comes over a
    // video wallpaper, and starting it now, which is the TV's to do with nothing read first.
    assert!(shows(&state, "LG'S SCREEN SAVER"));
    state.focus = Target::SaverRow(4);
    assert!(state.preferences.tv_saver_handoff);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.tv_saver_handoff);
    state.focus = Target::SaverRow(5);
    assert!(state.tv.is_none());
    assert_eq!(
        state.activate(),
        vec![Effect::Tv(Some(crate::tv_controls::Change::screen_saver()))]
    );
    // The rows are the schema's Screensaver page in order.
    let page: Vec<&str> =
        splendid_protocol::settings::on_page(splendid_protocol::settings::Page::Screensaver)
            .map(|s| s.id)
            .collect();
    let rows: Vec<&str> = (0..crate::screensaver::ROWS)
        .map(|i| crate::screensaver::row(i).id)
        .collect();
    assert_eq!(page, rows);
    assert!(crate::home_care::TvPage::ALL.into_iter().all(|page| {
        splendid_protocol::settings::on_page(page.schema()).all(|s| !rows.contains(&s.id))
    }));
    // Not on screen (from the server page while an app is in front): refused.
    state.on_screen = false;
    let preview = splendid_protocol::settings::find("appearance.saver_preview").unwrap();
    assert!(crate::shared_settings::set(&mut state, preview, &json!(true)).is_err());
    state.back();
    assert_eq!(state.settings_level, SettingsLevel::Section);
    assert_eq!(state.focus, Target::Screensaver);
    assert!(shows(&state, "Clock, 2 min"));
}

#[test]
fn saver_preferences_are_kept_sane() {
    let mut p: Preferences = serde_json::from_value(json!({
        "saver": {"style": "Fireworks", "brightness": 3, "run_minutes": 9000}
    }))
    .unwrap();
    p.sanitize();
    assert_eq!(p.saver.style, "starfield");
    assert_eq!(p.saver.brightness, 20);
    let mut p: Preferences =
        serde_json::from_value(json!({"saver": {"style": "Tesseract", "brightness": 67}})).unwrap();
    p.sanitize();
    assert_eq!(
        (p.saver.style.as_str(), p.saver.brightness),
        ("tesseract", 65)
    );
}

/// Settings › System › Splendid as Home › Splendid server: finds a server, asks it, shows the
/// code, and takes the request back on Back; once connected it offers Disconnect (two OKs).
#[test]
fn splendid_server_page_pairs_from_the_tv() {
    use crate::server_link::{Board, Found};
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.page = Page::Settings;
    state.settings_level = SettingsLevel::HomeTakeover;
    state.focus = Target::HomeRow(4);
    // Without the helper (no root) there is nothing to pair with.
    assert!(state.activate().is_empty());
    assert_eq!(state.settings_level, SettingsLevel::HomeTakeover);

    state.safety = Some(Default::default());
    assert_eq!(state.activate(), vec![Effect::ServerFind]);
    assert_eq!(state.settings_level, SettingsLevel::ServerLink);
    assert!(state.server_link.searching);
    let url = "http://192.0.2.10:5299".to_owned();
    let found = |url: &str| Found {
        url: url.into(),
        version: "0.1.0".into(),
    };
    // Two servers: the TV waits for a choice; one: it asks at once.
    assert!(
        state
            .server_found(vec![found(&url), found("http://192.0.2.11:5299")])
            .is_empty()
    );
    assert_eq!(state.activate(), vec![Effect::ServerPair(url.clone())]);
    let board = Board {
        state: "waiting".into(),
        url: url.clone(),
        code: Some("482917".into()),
        error: None,
        expires: 0,
    };
    state.server_board(board.clone());
    assert_eq!(state.server_link.code(), Some("482917"));
    assert!(state.server_connected().is_none());
    let targets: Vec<Target> = controls(&state).into_iter().map(|c| c.target).collect();
    for target in [
        Target::ServerRow(0),
        Target::ServerRow(1),
        Target::ServerSearch,
        Target::ServerCancel,
    ] {
        assert!(targets.contains(&target), "{target:?} is on the page");
    }
    // The remote moves down the servers to the buttons.
    state.notice = None;
    state.focus = Target::ServerRow(0);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::ServerRow(1));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::ServerSearch);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::ServerCancel);
    // A board from another request is not this page's.
    state.server_board(Board {
        url: "http://192.0.2.99:5299".into(),
        code: Some("000000".into()),
        ..board.clone()
    });
    assert_eq!(state.server_link.code(), Some("482917"));
    // Back takes the waiting request back.
    assert_eq!(state.back(), vec![Effect::ServerCancel]);
    assert_eq!(state.settings_level, SettingsLevel::HomeTakeover);
    assert_eq!(state.focus, Target::HomeRow(4));

    // Again, with one server: asked at once, then approved on the server's page.
    state.activate();
    assert_eq!(
        state.server_found(vec![found(&url)]),
        vec![Effect::ServerPair(url.clone())]
    );
    state.server_board(board.clone());
    state.server_board(Board {
        state: "connected".into(),
        code: None,
        ..board.clone()
    });
    assert_eq!(state.server_connected(), Some(url.clone()));
    assert_eq!(
        state.safety.as_ref().unwrap().remote_server.as_deref(),
        Some(url.as_str())
    );
    assert!(state.back().is_empty(), "nothing waits any more");

    // Connected: the page offers Disconnect, which needs a second OK.
    state.activate();
    assert_eq!(state.settings_level, SettingsLevel::ServerLink);
    assert_eq!(state.server_connected(), Some(url));
    state.focus = Target::ServerRow(0);
    assert!(state.activate().is_empty());
    assert_eq!(state.activate(), vec![Effect::ServerOff]);
    // After disconnecting it looks for a server again.
    assert_eq!(state.server_restart(), vec![Effect::ServerFind]);
    assert!(state.server_connected().is_none());
}

#[test]
fn splendid_server_board_and_addresses() {
    use crate::server_link::{Board, describe, plain_url};
    let board = |state: &str, error: Option<&str>| Board {
        state: state.into(),
        url: "http://192.0.2.10:5299".into(),
        code: None,
        error: error.map(str::to_owned),
        expires: 0,
    };
    assert_eq!(
        describe(&board("waiting", None)),
        (
            "Waiting for approval on 192.0.2.10:5299…".into(),
            false,
            false
        )
    );
    assert!(
        describe(&board(
            "waiting",
            Some("Cannot reach the server; still trying")
        ))
        .1
    );
    assert!(describe(&board("connected", None)).2);
    assert!(describe(&board("denied", None)).1);
    assert_eq!(
        describe(&board("error", Some("Server address: invalid"))).0,
        "Server address: invalid"
    );
    assert_eq!(
        plain_url("http://192.0.2.10:5299/").as_deref(),
        Some("http://192.0.2.10:5299")
    );
    assert_eq!(
        plain_url("https://nas.example:5299").as_deref(),
        Some("https://nas.example:5299")
    );
    for bad in [
        "ftp://192.0.2.10",
        "http://",
        "http://a b",
        "http://x/'; reboot",
        "192.0.2.10",
    ] {
        assert_eq!(plain_url(bad), None, "{bad}");
    }
    // The helper's board, read from the run directory.
    let dir = std::env::temp_dir().join(format!("splendid-board-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("pairing.json"),
        r#"{"state":"waiting","url":"http://192.0.2.10:5299","code":"123456","expires":1,"at":1}"#,
    )
    .unwrap();
    let read = crate::server_link::read_board(&dir).unwrap();
    assert_eq!(read.code.as_deref(), Some("123456"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn jellyfin_sign_in_from_continue_watching_adds_no_rows_and_comes_back() {
    use crate::continue_watching::row;
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open(2);
    state.section = crate::state::MEDIA_SECTION;
    state.settings_push(SettingsLevel::Watching, Target::WatchingRow(row::JELLYFIN));
    assert_eq!(state.activate(), vec![Effect::JellyfinDiscover]);
    assert_eq!(state.settings_level, SettingsLevel::JellyfinLink);
    // Back leaves the sign-in for Continue watching, not for Stacks.
    assert_eq!(state.back(), vec![Effect::JellyfinCancel]);
    assert_eq!(state.settings_level, SettingsLevel::Watching);
    assert_eq!(state.focus, Target::WatchingRow(row::JELLYFIN));

    state.activate();
    state.jellyfin_linked(crate::jellyfin::JellyfinLink {
        server: "http://192.0.2.10:8096".into(),
        server_name: "Media".into(),
        user_id: "u".into(),
        user_name: "Tony".into(),
        token: "t".into(),
        device_id: "d".into(),
    });
    assert!(state.preferences.jellyfin.linked());
    assert!(
        state.preferences.stacks.is_empty(),
        "no Jellyfin rows on Home"
    );
    assert_eq!(state.settings_level, SettingsLevel::Watching);
    assert_eq!(state.focus, Target::WatchingRow(row::JELLYFIN));
    assert!(!state.jellyfin_for_watching);
}

#[test]
fn jellyfin_sign_in_from_stacks_still_adds_its_first_rows() {
    let mut state = ready();
    state.jellyfin_for_watching = false;
    state.jellyfin_linked(crate::jellyfin::JellyfinLink {
        server: "http://192.0.2.10:8096".into(),
        user_id: "u".into(),
        token: "t".into(),
        ..Default::default()
    });
    let rows: Vec<_> = state
        .preferences
        .stacks
        .iter()
        .map(|s| (s.source.as_str(), s.collection.as_str()))
        .collect();
    assert_eq!(rows, [("jellyfin", "resume"), ("jellyfin", "latest")]);
}

#[test]
fn signing_out_of_jellyfin_on_continue_watching_drops_its_titles() {
    use crate::continue_watching::{Meta, row};
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.preferences.jellyfin = crate::jellyfin::JellyfinLink {
        server: "http://192.0.2.10:8096".into(),
        user_id: "u".into(),
        token: "t".into(),
        ..Default::default()
    };
    state.continue_sources.jellyfin = vec![(
        crate::stacks::StackItem {
            title: "A film".into(),
            poster: None,
            id: crate::jellyfin::card_id("film"),
        },
        Meta {
            app: "Jellyfin".into(),
            ..Default::default()
        },
    )];
    state.continue_app = Some(crate::continue_watching::JELLYFIN_APP.into());
    crate::continue_watching::rebuild(&mut state);
    assert_eq!(state.continue_items.len(), 1);
    state.open(2);
    state.section = crate::state::MEDIA_SECTION;
    state.settings_push(SettingsLevel::Watching, Target::WatchingRow(row::JELLYFIN));
    // First OK asks to confirm; the second signs out.
    assert!(state.activate().is_empty());
    assert!(state.preferences.jellyfin.linked());
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.jellyfin.linked());
    assert!(state.continue_items.is_empty());
}

#[test]
fn continue_watching_page_offers_the_jellyfin_sign_in() {
    use crate::continue_watching::row;
    use crate::state::SettingsLevel;
    let mut state = ready();
    state.open(2);
    state.section = crate::state::MEDIA_SECTION;
    state.settings_push(SettingsLevel::Watching, Target::WatchingRow(row::ON));
    let targets: Vec<_> = controls(&state)
        .into_iter()
        .filter_map(|c| match c.target {
            Target::WatchingRow(i) => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(
        targets,
        (0..crate::continue_watching::SETTINGS_ROWS).collect::<Vec<_>>()
    );
}

/// Two unfinished YouTube videos this TV played, with their titles.
fn youtube_watched(state: &mut State) {
    use crate::continue_watching::{Video, VideoInfo};
    let now = crate::continue_watching::now();
    for (id, at) in [("aaaaaaaaaaa", now - 60), ("bbbbbbbbbbb", now - 600)] {
        state.continue_sources.youtube_local.push(Video {
            id: id.into(),
            position: 120.,
            duration: 600.,
            at,
            percent: None,
        });
        state.continue_sources.youtube_info.insert(
            id.into(),
            VideoInfo {
                title: format!("Video {id}"),
                ..Default::default()
            },
        );
    }
}

#[test]
fn continue_watching_shows_only_the_titles_of_the_favorite_in_focus() {
    let mut state = ready();
    youtube_watched(&mut state);
    state.change_focus(Target::App("netflix".into()));
    crate::continue_watching::rebuild(&mut state);
    // Netflix shares nothing: no row.
    assert!(state.continue_items.is_empty());
    assert!(!state.continue_row_first());
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
    let titles: Vec<_> = state
        .continue_items
        .iter()
        .map(|i| i.title.as_str())
        .collect();
    assert_eq!(titles, ["Video aaaaaaaaaaa", "Video bbbbbbbbbbb"]);
    assert!(state.continue_row_first());
    // The new titles fade in, then nothing moves.
    let at = state.continue_changed.expect("fades in");
    state.continue_changed = Some(at - std::time::Duration::from_secs(1));
    state.tick();
    assert_eq!(state.continue_changed, None);
    // Down lands on the title watched last; in the row the titles stay.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::StackCard(0, 0));
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::StackCard(0, 1));
    assert_eq!(state.continue_items.len(), 2);
    // Up from the first card goes back to YouTube, not to Netflix above it.
    state.direction(Direction::Left, &controls(&state));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
    // An app without titles (GeForce NOW, Prime Video…) hides the row again.
    state.direction(Direction::Right, &controls(&state));
    assert!(state.continue_items.is_empty());
}

#[test]
fn youtube_titles_show_once_the_helper_saves_where_the_video_stopped() {
    use crate::continue_watching::{VideoInfo, load_youtube, recheck};
    let dir = std::env::temp_dir().join(format!("splendid-youtube-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let record = dir.join("youtube.json");
    let now = crate::continue_watching::now();
    let save = |position: f64| {
        let videos = json!({"videos": [
            {"id": "aaaaaaaaaaa", "position": position, "duration": 600.0, "at": now}
        ]});
        std::fs::write(&record, serde_json::to_vec(&videos).unwrap()).unwrap();
    };
    let shown = |state: &State| -> Vec<String> {
        state
            .continue_items
            .iter()
            .map(|i| i.title.clone())
            .collect()
    };
    let mut state = ready();
    state.continue_sources.youtube_info.insert(
        "aaaaaaaaaaa".into(),
        VideoInfo {
            title: "A video".into(),
            ..Default::default()
        },
    );
    state.change_focus(Target::App("youtube.leanback.v4".into()));
    // Home is back from YouTube and reads the record: the helper has saved the video only as
    // it started.
    save(0.);
    load_youtube(&mut state.continue_sources, Some(&dir));
    crate::continue_watching::rebuild(&mut state);
    assert!(shown(&state).is_empty());
    // Looking again finds nothing new.
    assert!(!recheck(&mut state, Some(&dir)));
    // A moment later the helper saves where it stopped: the row shows it.
    save(240.);
    assert!(recheck(&mut state, Some(&dir)));
    assert_eq!(shown(&state), ["A video"]);
    assert!(!recheck(&mut state, Some(&dir)));
    // Forgotten (the helper removes the record): the row goes.
    std::fs::remove_file(&record).unwrap();
    assert!(recheck(&mut state, Some(&dir)));
    assert!(shown(&state).is_empty());
    // No record anywhere (desktop): nothing is read.
    assert!(!recheck(&mut state, None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn continue_watching_shows_only_while_its_app_has_focus() {
    use crate::stacks::{StackConfig, StackItem};
    let mut state = ready();
    youtube_watched(&mut state);
    // A row of its own under Continue watching.
    state.preferences.stacks = vec![StackConfig {
        name: "Recently added".into(),
        source: "jellyfin".into(),
        collection: "fresh".into(),
        ..Default::default()
    }];
    state.stack_items = vec![vec![StackItem {
        title: "A film".into(),
        poster: None,
        id: 1,
    }]];
    let youtube = Target::App("youtube.leanback.v4".into());
    state.change_focus(youtube.clone());
    assert!(state.continue_row_first());
    // In the row, and in the rows under it, it stays: Home does not move under the remote.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::StackCard(0, 0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::StackCard(1, 0));
    assert!(state.continue_row_first());
    state.direction(Direction::Up, &controls(&state));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, youtube);
    // Up to the top bar or the widgets: YouTube is no longer selected, so the row goes.
    state.direction(Direction::Up, &controls(&state));
    assert!(!matches!(
        state.focus,
        Target::App(_) | Target::StackCard(..)
    ));
    assert!(state.continue_items.is_empty());
    assert!(!state.continue_row_first());
    // Back on YouTube it comes back.
    state.change_focus(youtube.clone());
    assert_eq!(state.continue_items.len(), 2);
    // A dialog over Home leaves it as it is.
    state.overlay = Some(crate::state::Overlay::Running {
        restore: youtube.clone(),
    });
    state.change_focus(Target::CloseDialog);
    assert_eq!(state.continue_items.len(), 2);
}

#[test]
fn continue_watching_title_leaves_out_the_app_in_focus() {
    let mut state = ready();
    youtube_watched(&mut state);
    state.change_focus(Target::App("youtube.leanback.v4".into()));
    let shown = texts(&state);
    assert!(shown.iter().any(|t| t == "Continue watching"));
    assert!(!shown.iter().any(|t| t.contains("·  YouTube")), "{shown:?}");
}

#[test]
fn continue_watching_follows_the_pointer_once_it_rests_on_a_tile() {
    let mut state = ready();
    youtube_watched(&mut state);
    state.change_focus(Target::App("youtube.leanback.v4".into()));
    assert_eq!(state.continue_items.len(), 2);
    // Passing over Netflix on the way down to the row leaves it as it is.
    state.pointer_focus(Target::App("netflix".into()));
    state.tick();
    assert_eq!(state.continue_items.len(), 2);
    state.continue_focus_at -= crate::continue_watching::POINTER_REST;
    state.tick();
    assert!(state.continue_items.is_empty());
    assert_eq!(state.continue_app.as_deref(), Some("netflix"));
}

#[test]
fn continue_watching_follows_the_first_favorite_once_the_app_list_comes() {
    // As at start: YouTube's record is read before the TV has listed its apps.
    let mut state = State::new(Preferences {
        favorites: Some(vec!["youtube.leanback.v4".into(), "netflix".into()]),
        ..Preferences::default()
    });
    state.loading = true;
    youtube_watched(&mut state);
    crate::continue_watching::rebuild(&mut state);
    assert!(state.continue_items.is_empty());
    state.set_inventory(demo_inventory(), None);
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
    assert_eq!(state.continue_items.len(), 2);
}

fn unwanted_found(id: &str, title: &str, family: &str) -> splendid_protocol::unwanted::Found {
    splendid_protocol::unwanted::Found {
        id: id.into(),
        title: title.into(),
        version: "1.0".into(),
        families: vec![family.into()],
        services: vec![format!("{id}.brd_sdk")],
        ..Default::default()
    }
}

#[test]
fn setup_checks_for_unwanted_apps_while_the_root_helper_runs() {
    let mut state = ready();
    state.open_setup(false);
    // Without the helper there is nothing to check with: the step is left out.
    assert!(!state.setup_steps().contains(&crate::setup::Step::Unwanted));
    state.safety = Some(Default::default());
    let steps = state.setup_steps();
    let at = steps
        .iter()
        .position(|s| *s == crate::setup::Step::Unwanted)
        .unwrap();
    // It comes last, after the favorites (and Splendid as Home where it can be).
    assert_eq!(at, steps.len() - 1);
    assert_eq!(steps[at - 1], crate::setup::Step::Favorites);
    // Reaching it asks for nothing yet: the tick asks the helper for a fresh look.
    while state.setup.as_ref().unwrap().step != crate::setup::Step::Unwanted {
        state.focus = Target::SetupNext;
        state.activate();
    }
    // Nothing heard yet: "Checking…" under Block unwanted apps, which has focus.
    assert_eq!(state.focus, Target::SetupBlock);
    let shows = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    assert!(shows(&state, "Checking your apps…"));
    assert!(shows(&state, "Privacy"));
    // Nothing found: said plainly, and Block unwanted apps is there, on.
    state.unwanted = Some(splendid_protocol::unwanted::Board {
        checked: 41,
        block: true,
        ..Default::default()
    });
    assert!(shows(&state, "No unwanted apps · 41 apps checked"));
    assert!(
        controls(&state)
            .iter()
            .any(|c| c.target == Target::SetupBlock)
    );
    state.focus = Target::SetupBlock;
    assert!(state.preferences.privacy.block_unwanted);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.privacy.block_unwanted);
}

#[test]
fn an_unwanted_app_is_removed_only_on_a_second_ok() {
    let mut state = ready();
    state.safety = Some(Default::default());
    state.unwanted = Some(splendid_protocol::unwanted::Board {
        checked: 40,
        apps: vec![
            unwanted_found("com.example.stickjump", "Stick Jump", "bright-data"),
            unwanted_found("portal", "Free Games", "bright-data"),
        ],
        ..Default::default()
    });
    state.open_setup(false);
    while state.setup.as_ref().unwrap().step != crate::setup::Step::Unwanted {
        state.focus = Target::SetupNext;
        state.activate();
    }
    // Two found: Remove all first, then each app.
    assert_eq!(state.focus, Target::SetupUnwanted(0));
    assert_eq!(state.unwanted_rows().len(), 3);
    let drawn = |state: &State, wanted: &str| {
        scene(state)
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(text, ..) if text == wanted))
    };
    assert!(drawn(&state, "2 unwanted apps found"));
    assert!(drawn(&state, "Remove all 2"));
    // The preview of an app says what it does.
    state.focus = Target::SetupUnwanted(1);
    assert!(drawn(&state, "Stick Jump"));
    assert!(drawn(&state, "Press OK to remove it"));
    // The first OK only asks.
    assert!(state.activate().is_empty());
    assert!(drawn(&state, "OK again to remove"));
    // Moving away takes the question back.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::SetupUnwanted(2));
    assert!(state.unwanted_confirm.is_none());
    // The second OK on the same app removes it, and only it.
    assert!(state.activate().is_empty());
    assert_eq!(
        state.activate(),
        vec![Effect::Unwanted(splendid_protocol::unwanted::Request {
            remove: vec!["portal".into()],
            scan: false,
        })]
    );
    assert!(drawn(&state, "Removing…"));
    // Pressing again while it goes asks nothing more; the rows stay put.
    assert!(state.activate().is_empty());
    assert_eq!(state.unwanted_rows().len(), 3);
    assert!(drawn(&state, "Remove all 1"));
    // Remove all: two presses, every app still waiting.
    state.focus = Target::SetupUnwanted(0);
    assert!(state.activate().is_empty());
    assert_eq!(
        state.activate(),
        vec![Effect::Unwanted(splendid_protocol::unwanted::Request {
            remove: vec!["com.example.stickjump".into()],
            scan: false,
        })]
    );
}

#[test]
fn apps_found_after_the_privacy_step_opens_take_focus() {
    let dir = std::env::temp_dir().join(format!("splendid-found-late-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("inbox")).unwrap();
    let mut state = ready();
    state.safety = Some(Default::default());
    state.open_setup(false);
    while state.setup.as_ref().unwrap().step != crate::setup::Step::Unwanted {
        state.focus = Target::SetupNext;
        state.activate();
    }
    // Nothing heard yet: focus waits on Block unwanted apps.
    let mut at = None;
    assert!(!crate::unwanted::tick(&mut state, Some(&dir), &mut at));
    assert_eq!(state.focus, Target::SetupBlock);
    // The first answer finds an app: it comes first, and focus moves to it.
    let board = splendid_protocol::unwanted::Board {
        checked: 40,
        apps: vec![unwanted_found("a.one", "One", "bright-data")],
        ..Default::default()
    };
    std::fs::write(
        dir.join("unwanted.json"),
        serde_json::to_vec(&board).unwrap(),
    )
    .unwrap();
    at = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    crate::unwanted::tick(&mut state, Some(&dir), &mut at);
    assert_eq!(state.focus, Target::SetupUnwanted(0));
    // Later answers leave focus where the person put it.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::SetupBlock);
    let more = splendid_protocol::unwanted::Board {
        checked: 41,
        apps: vec![
            unwanted_found("a.one", "One", "bright-data"),
            unwanted_found("b.two", "Two", "honeygain"),
        ],
        ..Default::default()
    };
    std::fs::write(
        dir.join("unwanted.json"),
        serde_json::to_vec(&more).unwrap(),
    )
    .unwrap();
    at = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    crate::unwanted::tick(&mut state, Some(&dir), &mut at);
    assert_eq!(state.focus, Target::SetupBlock);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_privacy_step_asks_for_a_look_once_the_helper_runs() {
    let dir = std::env::temp_dir().join(format!("splendid-late-helper-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("inbox")).unwrap();
    // Home just started from the setup: the privacy step shows before the supervisor runs.
    let mut state = ready();
    state.as_home = true;
    state.preferences.setup_pending = true;
    state.preferences.setup_at = Some("home".into());
    state.resume_setup();
    assert_eq!(
        state.setup.as_ref().map(|s| s.step),
        Some(crate::setup::Step::Unwanted)
    );
    let mut at = None;
    crate::unwanted::tick(&mut state, Some(&dir), &mut at);
    assert!(!dir.join("inbox/unwanted").exists(), "no helper to ask yet");
    // The supervisor starts: the next second's tick asks it.
    std::fs::write(dir.join("supervisor.pid"), "1\n").unwrap();
    let asked = state.unwanted_asked_at;
    at = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    crate::unwanted::tick(&mut state, Some(&dir), &mut at);
    let request: splendid_protocol::unwanted::Request =
        serde_json::from_slice(&std::fs::read(dir.join("inbox/unwanted")).unwrap()).unwrap();
    assert!(request.scan);
    assert_ne!(
        state.unwanted_asked_at, asked,
        "its answer is waited for from now"
    );
    assert!(!state.unwanted_unanswered());
    // Asked once: later ticks leave the inbox alone.
    std::fs::remove_file(dir.join("inbox/unwanted")).unwrap();
    at = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    crate::unwanted::tick(&mut state, Some(&dir), &mut at);
    assert!(!dir.join("inbox/unwanted").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_unwanted_check_follows_the_helpers_board_and_keeps_focus() {
    let dir = std::env::temp_dir().join(format!("splendid-unwanted-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("inbox")).unwrap();
    std::fs::write(dir.join("supervisor.pid"), "1\n").unwrap();
    let write = |board: &splendid_protocol::unwanted::Board| {
        std::fs::write(
            dir.join("unwanted.json"),
            serde_json::to_vec(board).unwrap(),
        )
        .unwrap();
    };
    let mut board = splendid_protocol::unwanted::Board {
        checked: 40,
        apps: vec![
            unwanted_found("a.one", "One", "bright-data"),
            unwanted_found("b.two", "Two", "honeygain"),
            unwanted_found("c.three", "Three", "miner"),
        ],
        ..Default::default()
    };
    write(&board);
    let mut state = ready();
    state.safety = Some(Default::default());
    state.open(2);
    state.section = crate::state::TV_SECTION;
    state.settings_level = crate::state::SettingsLevel::Privacy;
    let mut at = None;
    // Shown: a fresh look is asked for, and the board read.
    assert!(!crate::unwanted::tick(&mut state, Some(&dir), &mut at));
    let request: splendid_protocol::unwanted::Request =
        serde_json::from_slice(&std::fs::read(dir.join("inbox/unwanted")).unwrap()).unwrap();
    assert!(request.scan);
    assert_eq!(state.unwanted.as_ref().unwrap().apps.len(), 3);
    assert_eq!(crate::unwanted::found_value(&state), "3 apps");
    // OK on Found on this TV opens the check alone; focus on Two, OK twice.
    state.focus = Target::PrivacyRow(crate::privacy::ROWS - 1);
    assert!(state.activate().is_empty());
    let setup = state.setup.as_ref().unwrap();
    assert_eq!(setup.step, crate::setup::Step::Unwanted);
    assert_eq!(state.setup_steps(), [crate::setup::Step::Unwanted]);
    state.focus = Target::SetupUnwanted(2);
    state.activate();
    assert_eq!(state.activate().len(), 1);
    // The helper removes Two: focus stays on it, now shown as removed, and Home's apps are read.
    board.apps.remove(1);
    board.removed.push(splendid_protocol::unwanted::Removed {
        id: "b.two".into(),
        title: "Two".into(),
        families: vec!["honeygain".into()],
        at: 1,
        blocked: false,
    });
    write(&board);
    at = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    assert!(crate::unwanted::tick(&mut state, Some(&dir), &mut at));
    let rows = state.unwanted_rows();
    let Target::SetupUnwanted(index) = state.focus else {
        panic!("focus left the rows: {:?}", state.focus);
    };
    assert!(matches!(&rows[index], crate::unwanted::Row::Removed(r) if r.id == "b.two"));
    // Done (or Back) returns to the Privacy row, without the setup's notice.
    state.focus = Target::SetupNext;
    state.activate();
    assert!(state.setup.is_none());
    assert_eq!(state.focus, Target::PrivacyRow(crate::privacy::ROWS - 1));
    assert_eq!(state.settings_level, crate::state::SettingsLevel::Privacy);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The text carets in a scene: 3 px rounded bars.
fn carets(scene: &view::Scene) -> Vec<(crate::state::Rect, [f32; 4])> {
    scene
        .draw
        .iter()
        .filter_map(|draw| match draw {
            crate::renderer::Draw::Shape(rect, radius, 0., color)
                if rect.w == 3. && *radius == 1.5 =>
            {
                Some((*rect, *color))
            }
            _ => None,
        })
        .collect()
}

/// Where a drawn text starts and ends (left-aligned, or right-aligned to its box).
fn text_span(scene: &view::Scene, wanted: &str) -> Option<(f32, f32)> {
    scene.draw.iter().find_map(|draw| match draw {
        crate::renderer::Draw::Text(text, rect, style, ..) if text == wanted => {
            Some((rect.x, rect.x + rect.w)).map(|(x, end)| {
                if style.align_right {
                    (end, end)
                } else {
                    (x, x)
                }
            })
        }
        _ => None,
    })
}

#[test]
fn the_text_caret_blinks_only_while_a_field_is_typed_in() {
    use std::time::{Duration, Instant};
    let mut state = ready();
    assert_eq!(state.caret_shown(), None);
    assert_eq!(state.caret_wake(), None);
    open_menu_row(&mut state, 6);
    state.direction(Direction::Right, &controls(&state));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::GreetingName);
    state.activate();
    assert!(state.text_input_active());
    state.text("Ana");
    // A key press shows the caret at once; the loop wakes only when it next turns off.
    assert_eq!(state.caret_shown(), Some(true));
    let wake = state.caret_wake().unwrap();
    assert!(wake > Duration::ZERO && wake <= crate::state::CARET_BLINK);
    let shown = scene(&state);
    // A bar, never a typed "|" that reads as an "I".
    assert!(!shown.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Text(text, ..) if text.ends_with('|'))));
    let caret = carets(&shown);
    // The row and the on-screen keyboard's field.
    assert_eq!(caret.len(), 2, "{caret:?}");
    let accent = state.accent_colors().0;
    for (rect, color) in &caret {
        // Taller than a capital of the text it follows, in the accent colour.
        assert!(rect.h >= 20., "{rect:?}");
        // (The on-screen keyboard fades in, so only the hue is compared.)
        assert_eq!(
            color[..3],
            [
                ((accent >> 16) & 0xff) as f32 / 255.,
                ((accent >> 8) & 0xff) as f32 / 255.,
                (accent & 0xff) as f32 / 255.,
            ]
        );
    }
    // 530 ms on, then 530 ms off: off draws no caret, and the next wake turns it back on.
    state.caret_at = Instant::now() - Duration::from_millis(600);
    assert_eq!(state.caret_shown(), Some(false));
    assert!(carets(&scene(&state)).is_empty());
    assert!(state.caret_wake().unwrap() <= Duration::from_millis(460));
    state.caret_at = Instant::now() - Duration::from_millis(1100);
    assert_eq!(state.caret_shown(), Some(true));
    // Typing again restarts the blink with the caret on.
    state.caret_at = Instant::now() - Duration::from_millis(600);
    state.delete();
    assert_eq!(state.caret_shown(), Some(true));
    // Reduced motion: a steady caret (still the accent bar) and no wakes for it.
    state.preferences.reduced_motion = true;
    state.caret_at = Instant::now() - Duration::from_millis(600);
    assert_eq!(state.caret_shown(), Some(true));
    assert_eq!(state.caret_wake(), None);
    assert_eq!(carets(&scene(&state)).len(), 2);
    // Done typing: no caret, nothing to wake for.
    state.preferences.reduced_motion = false;
    state.finish_text_input();
    assert!(!state.text_input_active());
    assert_eq!(state.caret_shown(), None);
    assert_eq!(state.caret_wake(), None);
    assert!(carets(&scene(&state)).is_empty());
}

#[test]
fn every_text_field_shows_the_caret_after_what_is_typed_on_the_tv() {
    use crate::setup::Step;
    use crate::state::TextField;
    let setup = |step: Step| {
        let mut state = State::new(Preferences {
            setup_pending: true,
            ..Preferences::default()
        });
        state.set_inventory(demo_inventory(), None);
        state.open_setup(false);
        state.setup.as_mut().unwrap().step = step;
        state
    };
    let settings = |subpage: Option<crate::state::Subpage>| {
        let mut state = ready();
        state.open(2);
        state.section = crate::state::WEATHER_SECTION;
        state.subpage = subpage;
        state
    };
    let apps = || {
        let mut state = ready();
        state.open(1);
        state
    };
    let cases: Vec<(&str, State, TextField)> = vec![
        ("setup postcode", setup(Step::Weather), TextField::Location),
        ("setup name", setup(Step::Greeting), TextField::Name),
        (
            "setup address",
            setup(Step::HomeAssistant),
            TextField::HomeAddress,
        ),
        (
            "settings postcode",
            settings(Some(crate::state::Subpage::WeatherLocation)),
            TextField::Location,
        ),
        (
            "settings name",
            settings(Some(crate::state::Subpage::Greeting)),
            TextField::Name,
        ),
        ("apps search", apps(), TextField::Apps),
    ];
    for (name, mut state, field) in cases {
        // As on the TV: LG's keyboard is open and the field keeps focus.
        state.open_keyboard(field);
        state.overlay = Some(Overlay::SystemKeyboard);
        state.focus = state.typing_target().unwrap();
        state.text("1010");
        let shown = scene(&state);
        assert!(
            !shown.draw.iter().any(|draw| matches!(draw,
                crate::renderer::Draw::Text(text, ..) if text.ends_with('|'))),
            "{name}"
        );
        let caret = carets(&shown);
        assert_eq!(caret.len(), 1, "{name}: {caret:?}");
        let (start, end) = text_span(&shown, "1010").unwrap_or_else(|| panic!("{name}"));
        // Just after the typed text: right of where it starts, at most a glyph gap past
        // where a right-aligned value ends.
        let x = caret[0].0.x;
        assert!(
            x > start && x <= end.max(start + 120.) + 4.,
            "{name}: {x} {start} {end}"
        );
        // Nothing typed in: no caret.
        state.finish_text_input();
        assert!(carets(&scene(&state)).is_empty(), "{name}");
    }
}
