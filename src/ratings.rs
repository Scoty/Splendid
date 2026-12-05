//! Ratings on title pages, the way Litefin shows them: from the MDBList Ratings plugin on the
//! Jellyfin server (Druidblack's Jellyfin.Plugin.MDBList_Ratings, which keeps the mdblist.com key
//! and a cache on the server). The TV never talks to mdblist.com and holds no key. Without the
//! plugin, Jellyfin's own community and critic ratings are shown instead.
//!
//! Written from the plugin's REST API (see docs/research/player.md §4.3); no plugin or Litefin
//! code is used.
use serde_json::Value;

/// One rating on a title page: the provider's icon and the score, like Litefin. The icons are
/// the MDBList plugin's own (served by the Jellyfin server, never shipped with Splendid); until
/// one has arrived, or without the plugin, a brand-coloured text badge stands in.
#[derive(Clone, Debug, PartialEq)]
pub struct Rating {
    pub family: &'static str,
    pub badge: &'static str,
    /// Badge fill; `None` draws the badge text in `ink` without a fill.
    pub fill: Option<u32>,
    pub ink: u32,
    pub value: String,
    /// The plugin's icon for this family and score (`/Plugins/MdbListRatings/Assets/<asset>`).
    pub asset: Option<&'static str>,
    /// Downloaded icon: local path and width / height.
    pub icon: Option<(String, f32)>,
}

/// The plugin's icon file per family, by Litefin's rules: Rotten Tomatoes and the audience
/// score switch to their rotten pictures under 60%.
pub fn asset(family: &str, value: &str) -> Option<&'static str> {
    let number = value.trim_end_matches('%').parse::<f64>().unwrap_or(0.);
    let rotten = number > 0. && number < 60.;
    Some(match family {
        "imdb" => "IMDb.png",
        "tomatoes" if rotten => "Rotten_Tomatoes_rotten.png",
        "tomatoes" => "Rotten_Tomatoes.png",
        "popcorn" if rotten => "Rotten_Tomatoes_negative_audience.png",
        "popcorn" => "Rotten_Tomatoes_positive_audience.png",
        "metacritic" => "Metacritic.png",
        "metacriticms" => "metacriticms.png",
        "metacriticuser" => "mus2.png",
        "tmdb" => "TMDB.png",
        "trakt" => "Trakt.png",
        "letterboxd" => "letterboxd.png",
        "myanimelist" => "mal.png",
        "anilist" => "anilist.png",
        "simkl" => "simkl.png",
        "kinopoisk" => "kinopoisk.png",
        "senscritique" => "senscritique.png",
        "allocine_critics" | "allocine_users" => "allocine.png",
        "betaseries" => "betaseries.png",
        "rogerebert" => "Roger_Ebert.png",
        "tvmaze" => "tvmaze.png",
        "whatson" => "whatson.png",
        // mdblist.svg: the renderer does not draw SVG files.
        _ => return None,
    })
}

/// Icon height on a 1080p title page, matched to Litefin's per-provider sizes so the marks look
/// equally heavy.
pub fn icon_height(family: &str) -> f32 {
    match family {
        "tvmaze" => 20.,
        "tmdb" => 22.,
        "imdb" | "letterboxd" | "simkl" | "senscritique" | "allocine_critics"
        | "allocine_users" | "betaseries" | "whatson" => 24.,
        "metacritic" | "metacriticuser" | "kinopoisk" | "myanimelist" | "anilist" | "trakt" => 26.,
        "tomatoes" | "popcorn" => 28.,
        "rogerebert" => 30.,
        _ => 32.,
    }
}

/// The plugin's display settings (`/Plugins/MdbListRatings/WebClientSettings`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// `custom`: only these families, in this order. Empty: every family the cache has.
    pub order: Vec<String>,
}

pub fn settings(reply: &Value) -> Settings {
    let custom = reply["webAllRatingsMode"].as_str() == Some("custom");
    Settings {
        order: if custom {
            reply["webAllRatingsOrderCsv"]
                .as_str()
                .unwrap_or("")
                .split(',')
                .map(|s| family(s.trim()).to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            vec![]
        },
    }
}

/// Canonical family of a plugin `source` name.
pub fn family(source: &str) -> &'static str {
    match source.to_ascii_lowercase().as_str() {
        "imdb" | "whatson_imdb" | "simkl_imdb" => "imdb",
        "tmdb" | "whatson_tmdb" => "tmdb",
        "trakt" | "whatson_trakt" => "trakt",
        "tomatoes" | "whatson_tomatoes" | "rt" | "rottentomatoes" | "rotten_tomatoes" => "tomatoes",
        "popcorn"
        | "whatson_popcorn"
        | "tomatoesaudience"
        | "audience"
        | "rotten_tomatoes_audience" => "popcorn",
        "metacritic" | "whatson_metacritic" => "metacritic",
        "metacriticms" => "metacriticms",
        "metacriticuser" | "whatson_metacriticuser" | "metacriticus" | "metacritic_user" => {
            "metacriticuser"
        }
        "letterboxd" | "whatson_letterboxd" => "letterboxd",
        "myanimelist" | "simkl_mal" | "mal" => "myanimelist",
        "anilist" => "anilist",
        "simkl" => "simkl",
        "kinopoisk" => "kinopoisk",
        "senscritique" => "senscritique",
        "allocine" | "allocine_critics" => "allocine_critics",
        "allocine_users" => "allocine_users",
        "betaseries" => "betaseries",
        "rogerebert" => "rogerebert",
        "tvmaze" => "tvmaze",
        "mdblist" => "mdblist",
        "whatson" => "whatson",
        "" => "",
        _ => "unknown",
    }
}

/// Score text by Litefin's rules: percentages for Rotten Tomatoes, Trakt and MDBList, a plain
/// number for Metacritic, one decimal out of ten for the rest.
pub fn format(family: &str, value: Option<f64>, score: Option<f64>) -> Option<String> {
    let positive = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.);
    match family {
        "tomatoes" | "popcorn" | "trakt" | "mdblist" | "whatson" | "metacritic"
        | "metacriticms" => {
            let n = positive(score).or(positive(value))?;
            let n = if n <= 10. { n * 10. } else { n };
            let n = n.round().min(100.);
            Some(if family.starts_with("metacritic") {
                format!("{n}")
            } else {
                format!("{n}%")
            })
        }
        _ => {
            let n = positive(value).or(positive(score).map(|s| s / 10.))?;
            let n = if n > 10. { n / 10. } else { n };
            Some(format!("{n:.1}"))
        }
    }
}

/// Badge text and colours per family (brand colours; text badges keep the launcher's look).
fn badge(family: &'static str, value: &str) -> (&'static str, Option<u32>, u32) {
    let number = value.trim_end_matches('%').parse::<f64>().unwrap_or(0.);
    match family {
        "imdb" => ("IMDb", Some(0xf5c518), 0x000000),
        "tomatoes" if number > 0. && number < 60. => ("Rotten", Some(0x3fa848), 0xffffff),
        "tomatoes" => ("Tomatometer", Some(0xfa320a), 0xffffff),
        "popcorn" if number > 0. && number < 60. => ("Audience", Some(0x3fa848), 0xffffff),
        "popcorn" => ("Audience", Some(0xfa320a), 0xffffff),
        "metacritic" | "metacriticms" | "metacriticuser" => {
            let fill = if number >= 61. || (family == "metacriticuser" && number >= 6.1) {
                0x66cc33
            } else if number >= 40. || (family == "metacriticuser" && number >= 4.) {
                0xffcc33
            } else {
                0xff0000
            };
            let label = if family == "metacriticuser" {
                "Metacritic users"
            } else {
                "Metacritic"
            };
            (label, Some(fill), 0x000000)
        }
        "tmdb" => ("TMDB", Some(0x01b4e4), 0x0d253f),
        "trakt" => ("Trakt", Some(0xed1c24), 0xffffff),
        "letterboxd" => ("Letterboxd", Some(0xff8000), 0x14181c),
        "myanimelist" => ("MAL", Some(0x2e51a2), 0xffffff),
        "anilist" => ("AniList", Some(0x02a9ff), 0xffffff),
        "simkl" => ("Simkl", Some(0xffffff), 0x000000),
        "kinopoisk" => ("КП", None, 0xff7a1a),
        "senscritique" => ("SensCritique", Some(0x2bd965), 0x000000),
        "allocine_critics" => ("AlloCiné", Some(0xfecc00), 0x000000),
        "allocine_users" => ("AlloCiné users", Some(0xfecc00), 0x000000),
        "betaseries" => ("BetaSeries", Some(0x5096d5), 0xffffff),
        "rogerebert" => ("Ebert", Some(0xe61e2b), 0xffffff),
        "tvmaze" => ("TVmaze", Some(0x3c948b), 0xffffff),
        "mdblist" => ("MDBList", Some(0x4284f3), 0xffffff),
        "whatson" => ("WhatsOn", Some(0x7f5af0), 0xffffff),
        _ => ("Rating", None, 0xffffff),
    }
}

/// Ratings from a `CachedByItemId` answer: one per family (the one with most votes), in the
/// plugin's custom order when it has one. Empty when the cache has nothing.
pub fn from_cache(reply: &Value, settings: &Settings) -> Vec<Rating> {
    if reply["hasCache"].as_bool() == Some(false) {
        return vec![];
    }
    let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok());
    let mut best: Vec<(&'static str, f64, String)> = vec![];
    for entry in reply["ratings"].as_array().into_iter().flatten() {
        let family = family(entry["source"].as_str().unwrap_or(""));
        if family.is_empty() {
            continue;
        }
        let Some(text) = format(family, number(&entry["value"]), number(&entry["score"])) else {
            continue;
        };
        let votes = number(&entry["votes"]).unwrap_or(0.);
        match best.iter_mut().find(|(f, _, _)| *f == family) {
            Some(slot) if votes > slot.1 => *slot = (family, votes, text),
            Some(_) => {}
            None => best.push((family, votes, text)),
        }
    }
    if !settings.order.is_empty() {
        best.retain(|(f, _, _)| settings.order.iter().any(|o| o == f));
        best.sort_by_key(|(f, _, _)| settings.order.iter().position(|o| o == f));
    }
    best.into_iter()
        .map(|(family, _, value)| {
            let (badge, fill, ink) = badge(family, &value);
            Rating {
                family,
                badge,
                fill,
                ink,
                asset: asset(family, &value),
                icon: None,
                value,
            }
        })
        .collect()
}

/// Without the plugin: Jellyfin's community rating (0-10) and critic rating (0-100).
pub fn from_item(item: &Value) -> Vec<Rating> {
    let mut out = vec![];
    if let Some(value) = format("community", item["CommunityRating"].as_f64(), None) {
        out.push(Rating {
            family: "community",
            badge: "Rating",
            fill: None,
            ink: 0xf5c518,
            value,
            asset: None,
            icon: None,
        });
    }
    if let Some(value) = format("tomatoes", None, item["CriticRating"].as_f64()) {
        out.push(Rating {
            family: "critics",
            badge: "Critics",
            fill: None,
            ink: 0xfa320a,
            value,
            asset: None,
            icon: None,
        });
    }
    out
}

/// Fetches the ratings of one item: the plugin first, Jellyfin's own fields when the plugin is
/// missing or has nothing yet. `get` performs an authenticated GET on the Jellyfin server.
pub fn fetch(get: impl Fn(&str) -> Option<Value>, item_id: &str, item: &Value) -> Vec<Rating> {
    let from_plugin = get("/Plugins/MdbListRatings/WebClientSettings").and_then(|reply| {
        let settings = settings(&reply);
        let cached = get(&format!(
            "/Plugins/MdbListRatings/CachedByItemId?itemId={item_id}"
        ))?;
        Some(from_cache(&cached, &settings))
    });
    match from_plugin {
        Some(list) if !list.is_empty() => list,
        _ => from_item(item),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn icons_are_the_plugins_own_and_go_rotten_under_sixty() {
        assert_eq!(asset("imdb", "7.9"), Some("IMDb.png"));
        assert_eq!(asset("tomatoes", "91%"), Some("Rotten_Tomatoes.png"));
        assert_eq!(asset("tomatoes", "45%"), Some("Rotten_Tomatoes_rotten.png"));
        assert_eq!(
            asset("popcorn", "59%"),
            Some("Rotten_Tomatoes_negative_audience.png")
        );
        assert_eq!(
            asset("popcorn", "60%"),
            Some("Rotten_Tomatoes_positive_audience.png")
        );
        // SVG is not drawn: MDBList's own score keeps its text badge.
        assert_eq!(asset("mdblist", "80%"), None);
        assert_eq!(asset("community", "7.0"), None);
    }

    #[test]
    fn formats_follow_each_provider() {
        assert_eq!(
            format("tomatoes", Some(83.), Some(83.)).as_deref(),
            Some("83%")
        );
        assert_eq!(format("popcorn", Some(8.3), None).as_deref(), Some("83%"));
        assert_eq!(format("metacritic", Some(74.), None).as_deref(), Some("74"));
        assert_eq!(format("imdb", Some(8.7), Some(87.)).as_deref(), Some("8.7"));
        assert_eq!(format("imdb", None, Some(87.)).as_deref(), Some("8.7"));
        assert_eq!(
            format("letterboxd", Some(4.1), None).as_deref(),
            Some("4.1")
        );
        assert_eq!(format("tmdb", Some(78.), None).as_deref(), Some("7.8"));
        assert_eq!(format("imdb", None, None), None);
        assert_eq!(format("imdb", Some(0.), Some(f64::NAN)), None);
    }

    #[test]
    fn cache_answers_become_one_chip_per_family() {
        let reply = json!({
            "hasCache": true,
            "ratings": [
                {"source": "imdb", "value": 8.7, "score": 87, "votes": 2100000},
                {"source": "whatson_imdb", "value": 8.6, "score": 86, "votes": 10},
                {"source": "tomatoes", "value": 83, "score": 83, "votes": null},
                {"source": "rotten_tomatoes_audience", "value": "45", "score": null},
                {"source": "metacritic", "value": null, "score": null},
                {"source": "metacritic", "value": 73, "score": 73},
                {"source": "letterboxd", "value": 4.1, "score": 82}
            ]
        });
        let all = from_cache(&reply, &Settings::default());
        let pairs: Vec<_> = all.iter().map(|r| (r.badge, r.value.as_str())).collect();
        assert_eq!(
            pairs,
            [
                ("IMDb", "8.7"),
                ("Tomatometer", "83%"),
                ("Audience", "45%"),
                ("Metacritic", "73"),
                ("Letterboxd", "4.1")
            ]
        );
        assert_eq!(
            all[2].fill,
            Some(0x3fa848),
            "a rotten audience score is green"
        );
        let custom = settings(
            &json!({"webAllRatingsMode": "custom", "webAllRatingsOrderCsv": "letterboxd, rt,imdb"}),
        );
        assert_eq!(custom.order, ["letterboxd", "tomatoes", "imdb"]);
        let ordered: Vec<_> = from_cache(&reply, &custom)
            .iter()
            .map(|r| r.family)
            .collect();
        assert_eq!(ordered, ["letterboxd", "tomatoes", "imdb"]);
        assert!(
            from_cache(
                &json!({"hasCache": false, "ratings": []}),
                &Settings::default()
            )
            .is_empty()
        );
    }

    #[test]
    fn falls_back_to_jellyfin_ratings_without_the_plugin() {
        let item = json!({"CommunityRating": 7.94, "CriticRating": 91});
        let asked = std::cell::RefCell::new(vec![]);
        let list = fetch(
            |path| {
                asked.borrow_mut().push(path.to_owned());
                None
            },
            "abc",
            &item,
        );
        assert_eq!(
            asked.borrow().as_slice(),
            ["/Plugins/MdbListRatings/WebClientSettings"]
        );
        let pairs: Vec<_> = list.iter().map(|r| (r.badge, r.value.as_str())).collect();
        assert_eq!(pairs, [("Rating", "7.9"), ("Critics", "91%")]);
        // With the plugin, its ratings replace Jellyfin's own.
        let list = fetch(
            |path| {
                Some(if path.contains("WebClientSettings") {
                    json!({"webAllRatingsMode": "all"})
                } else {
                    assert_eq!(path, "/Plugins/MdbListRatings/CachedByItemId?itemId=abc");
                    json!({"hasCache": true, "ratings": [{"source": "tmdb", "value": 7.8}]})
                })
            },
            "abc",
            &item,
        );
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].badge, list[0].value.as_str()), ("TMDB", "7.8"));
    }
}
