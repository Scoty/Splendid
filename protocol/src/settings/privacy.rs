//! Privacy (Settings › System › Privacy): what LG collects, in four kinds, each kept off by the
//! root helper when the person asks (helper/src/privacy.rs). Which settings and consent flags
//! belong to each, and how LG's agreements work, are GlassHouse's research (MIT, Rory
//! Gallagher), re-implemented here.
//!
//! LG keeps consent as flags in settings `eulaStatus` (read with no category). At each start the
//! TV rebuilds them from the agreement documents they need (`eulaInfoNetwork`, mapped in
//! `/var/palm/license/eulaInfoNetwork.json`), so a flag written alone comes back: a flag goes
//! off with its documents withdrawn, in one write. A document anything else still needs stays
//! accepted, so switching one kind off never switches another off with it, and the terms of
//! use themselves are never withdrawn.
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One kind of collection, a row of the Privacy page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Viewing,
    Ads,
    Reports,
    Logs,
}

/// What an LG setting reads when it is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Off {
    /// `"on"`/`"off"` style words.
    Word(&'static str),
    /// A boolean (LG writes `true`/`false`, sometimes as strings).
    Bool(bool),
}

impl Off {
    pub fn value(self) -> Value {
        match self {
            Off::Word(w) => Value::from(w),
            Off::Bool(b) => Value::Bool(b),
        }
    }

    /// Whether a value read from the TV is this one.
    pub fn is(self, raw: &Value) -> bool {
        match self {
            Off::Word(w) => raw.as_str().is_some_and(|v| v.eq_ignore_ascii_case(w)),
            Off::Bool(b) => {
                raw.as_bool() == Some(b) || raw.as_str() == Some(if b { "true" } else { "false" })
            }
        }
    }
}

/// An LG setting: category, key, and its value when off.
pub type Switch = (&'static str, &'static str, Off);

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Viewing, Kind::Ads, Kind::Reports, Kind::Logs];

    /// Its key in the launcher's `privacy` preferences, and its setting id after `privacy.`.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Viewing => "viewing",
            Kind::Ads => "ads",
            Kind::Reports => "reports",
            Kind::Logs => "logs",
        }
    }

    pub fn from_key(key: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == key)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Viewing => "Viewing information",
            Kind::Ads => "Ad tracking",
            Kind::Reports => "Usage reports",
            Kind::Logs => "Log uploads",
        }
    }

    /// Its consent flags in `eulaStatus` (a TV has some of them).
    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Kind::Viewing => &[
                "acrAllowed",
                "acrOnAllowed",
                "acrGdprAllowed",
                "takeOnAllowed",
            ],
            Kind::Ads => &[
                "customAdAllowed",
                "customadsAllowed",
                "cookiesAllowed",
                "acrAdAllowed",
                "marketingOnAllowed",
                "shoppingOnAllowed",
            ],
            Kind::Reports => &[
                "additionalDataAllowed",
                "remoteDiagAllowed",
                "thirdPartySharingAllowed",
            ],
            Kind::Logs => &[],
        }
    }

    /// Its LG settings. Live Plus is the switch in LG's menus for screen recognition; `lmt` is
    /// Limit Ad Tracking (on = limited); the log uploads are not in LG's menus, and LG's log
    /// daemon sets `dbgLogUpload` again at each start from LG's server.
    pub fn switches(self) -> &'static [Switch] {
        match self {
            Kind::Viewing => &[("option", "livePlus", Off::Word("off"))],
            Kind::Ads => &[("general", "lmt", Off::Word("on"))],
            Kind::Reports => &[],
            Kind::Logs => &[
                ("option", "dbgLogUpload", Off::Bool(false)),
                ("option", "faultLogUpload", Off::Bool(false)),
            ],
        }
    }
}

/// Acceptance of the terms, of network use, first-use setup and LG's "select all": never
/// written, and their documents are never withdrawn.
pub const LOCKED: [&str; 4] = [
    "generalTermsAllowed",
    "networkAllowed",
    "firstUseAllowed",
    "allAllowed",
];

/// Where the TV maps each consent flag to the documents it needs.
pub const MAPPING: &str = "/var/palm/license/eulaInfoNetwork.json";

/// Flag → documents it needs, from [`MAPPING`]'s text. Empty when the TV publishes none.
pub fn mapping(text: &str) -> BTreeMap<String, Vec<String>> {
    let Ok(json) = serde_json::from_str::<Value>(text) else {
        return BTreeMap::new();
    };
    json["eulaMappingList"]["eulaInfo"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let key = entry["settingKey"].as_str()?;
            let docs = entry
                .get("mandatory")
                .or_else(|| entry.get("generalSelectAll"))?
                .as_array()?
                .iter()
                .filter_map(|d| match d {
                    Value::String(s) => Some(s.clone()),
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .collect();
            Some((key.to_owned(), docs))
        })
        .collect()
}

/// A document's id as text (LG writes strings; numbers are read the same way).
fn doc_id(doc: &Value) -> Option<String> {
    match &doc["id"] {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// One write of `eulaStatus` and `eulaInfoNetwork` together.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub flags: Value,
    pub docs: Value,
    /// Flags switched off.
    pub switched: Vec<String>,
    /// Documents withdrawn.
    pub withdrawn: Vec<String>,
    /// Flags switched off whose documents something else still needs: the TV may switch them
    /// on again at its next start (the helper puts them back off).
    pub kept_docs: Vec<String>,
}

/// The write that switches `targets` off, or `None` when none of them is on (or the TV's flags
/// or documents are not the shape LG uses). `docs` is `eulaInfoNetwork` as read
/// (`{eulaList: [{id, accepted, …}], …}`); everything but `accepted` stays as it was.
pub fn plan_off(
    targets: &[&str],
    flags: &Map<String, Value>,
    docs: &Value,
    needs: &BTreeMap<String, Vec<String>>,
) -> Option<Plan> {
    let switching: Vec<&str> = targets
        .iter()
        .copied()
        .filter(|t| !LOCKED.contains(t) && flags.get(*t) == Some(&Value::Bool(true)))
        .collect();
    if switching.is_empty() {
        return None;
    }
    docs["eulaList"].as_array()?;
    // Documents the terms and network use need, always; those of every other flag that stays
    // on (the locked ones included).
    let protected: BTreeSet<&str> = needs
        .iter()
        .filter(|(flag, _)| {
            let flag = flag.as_str();
            matches!(flag, "generalTermsAllowed" | "networkAllowed")
                || (!switching.contains(&flag) && flags.get(flag) == Some(&Value::Bool(true)))
        })
        .flat_map(|(_, docs)| docs.iter().map(String::as_str))
        .collect();
    let mut withdraw: BTreeSet<String> = BTreeSet::new();
    let mut kept_docs = vec![];
    for flag in &switching {
        let mine = needs.get(*flag).map(Vec::as_slice).unwrap_or_default();
        if mine.iter().any(|d| protected.contains(d.as_str())) {
            kept_docs.push((*flag).to_owned());
        }
        withdraw.extend(
            mine.iter()
                .filter(|d| !protected.contains(d.as_str()))
                .cloned(),
        );
    }
    let mut next_docs = docs.clone();
    let mut withdrawn = vec![];
    for doc in next_docs["eulaList"].as_array_mut()? {
        if let Some(id) = doc_id(doc)
            && withdraw.contains(&id)
            && doc["accepted"] == Value::Bool(true)
        {
            doc["accepted"] = Value::Bool(false);
            withdrawn.push(id);
        }
    }
    let mut next_flags = flags.clone();
    for flag in &switching {
        next_flags.insert((*flag).to_owned(), Value::Bool(false));
    }
    Some(Plan {
        flags: Value::Object(next_flags),
        docs: next_docs,
        switched: switching.iter().map(|s| (*s).to_owned()).collect(),
        withdrawn,
        kept_docs,
    })
}

/// The kinds with something on: a flag, or a switch not at its off value. `eula` is
/// `eulaStatus`; `settings` holds the switches' keys as read (any category).
pub fn on_now(eula: Option<&Map<String, Value>>, settings: &Map<String, Value>) -> Vec<Kind> {
    Kind::ALL
        .into_iter()
        .filter(|kind| {
            let flag_on = eula.is_some_and(|e| {
                kind.flags()
                    .iter()
                    .any(|f| e.get(*f) == Some(&Value::Bool(true)))
            });
            let switch_on = kind
                .switches()
                .iter()
                .any(|(_, key, off)| settings.get(*key).is_some_and(|v| !off.is(v)));
            flag_on || switch_on
        })
        .collect()
}

/// The "On now" row: what is on, and whether LG's screen recognition is running.
pub fn summary(on: &[Kind], acr_running: bool) -> String {
    let mut text = if on.is_empty() {
        "Nothing".to_owned()
    } else {
        let names: Vec<&str> = on.iter().map(|k| k.name()).collect();
        let joined = names.join(", ");
        let mut chars = joined.chars();
        match chars.next() {
            Some(first) => first.to_string() + &chars.as_str().to_lowercase(),
            None => joined,
        }
    };
    if acr_running {
        text.push_str(" · ACR running");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn needs() -> BTreeMap<String, Vec<String>> {
        mapping(
            &json!({"eulaMappingList": {"eulaInfo": [
                {"settingKey": "generalTermsAllowed", "mandatory": ["terms"]},
                {"settingKey": "allAllowed", "generalSelectAll": ["terms", "viewing", "ads"]},
                {"settingKey": "acrAllowed", "mandatory": ["viewing"]},
                {"settingKey": "acrAdAllowed", "mandatory": ["viewing", "ads"]},
                {"settingKey": "customAdAllowed", "mandatory": ["ads"]},
                {"settingKey": "voiceAllowed", "mandatory": ["voice"]},
                {"settingKey": "remoteDiagAllowed", "mandatory": ["terms", "diag"]},
            ]}})
            .to_string(),
        )
    }

    fn docs() -> Value {
        json!({"eulaList": [
            {"id": "terms", "accepted": true, "version": "3.0"},
            {"id": "viewing", "accepted": true},
            {"id": "ads", "accepted": true},
            {"id": "voice", "accepted": true},
            {"id": "diag", "accepted": true},
        ], "country": "GB"})
    }

    fn flags(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn accepted(plan: &Plan) -> Vec<String> {
        plan.docs["eulaList"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["accepted"] == true)
            .map(|d| d["id"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn switching_one_kind_off_leaves_the_others_and_the_terms() {
        let current = flags(json!({
            "generalTermsAllowed": true, "allAllowed": false, "acrAllowed": true,
            "acrAdAllowed": true, "customAdAllowed": true, "voiceAllowed": true,
            "remoteDiagAllowed": true,
        }));
        // Viewing alone: its document is shared with an ad flag that stays on, so it is kept
        // and the flag is switched off by itself.
        let plan = plan_off(Kind::Viewing.flags(), &current, &docs(), &needs()).unwrap();
        assert_eq!(plan.switched, ["acrAllowed"]);
        assert!(plan.withdrawn.is_empty());
        assert_eq!(plan.kept_docs, ["acrAllowed"]);
        assert_eq!(plan.flags["acrAdAllowed"], true);
        // Viewing and ads together: both documents go, the voice and the terms stay.
        let both: Vec<&str> = [Kind::Viewing.flags(), Kind::Ads.flags()].concat();
        let plan = plan_off(&both, &current, &docs(), &needs()).unwrap();
        assert_eq!(plan.withdrawn, ["viewing", "ads"]);
        assert_eq!(accepted(&plan), ["terms", "voice", "diag"]);
        assert_eq!(plan.flags["voiceAllowed"], true);
        assert_eq!(plan.flags["generalTermsAllowed"], true);
        assert_eq!(plan.flags["customAdAllowed"], false);
        // Everything else in the documents is left as it was.
        assert_eq!(plan.docs["eulaList"][0]["version"], "3.0");
        assert_eq!(plan.docs["country"], "GB");
        // Remote diagnostics shares the terms' document: the terms stay accepted.
        let plan = plan_off(Kind::Reports.flags(), &current, &docs(), &needs()).unwrap();
        assert_eq!(plan.withdrawn, ["diag"]);
        assert!(accepted(&plan).contains(&"terms".to_owned()));
        assert_eq!(plan.kept_docs, ["remoteDiagAllowed"]);
    }

    #[test]
    fn select_all_on_keeps_every_document() {
        let current = flags(json!({"allAllowed": true, "acrAllowed": true, "acrAdAllowed": false}));
        let plan = plan_off(Kind::Viewing.flags(), &current, &docs(), &needs()).unwrap();
        assert_eq!(plan.switched, ["acrAllowed"]);
        assert!(plan.withdrawn.is_empty());
        assert_eq!(plan.kept_docs, ["acrAllowed"]);
        assert_eq!(plan.flags["allAllowed"], true);
    }

    #[test]
    fn nothing_on_or_an_odd_shape_writes_nothing() {
        let off = flags(json!({"acrAllowed": false, "generalTermsAllowed": true}));
        assert!(plan_off(Kind::Viewing.flags(), &off, &docs(), &needs()).is_none());
        // Locked flags are never written, even when asked.
        assert!(plan_off(&["generalTermsAllowed"], &off, &docs(), &needs()).is_none());
        let on = flags(json!({"acrAllowed": true}));
        assert!(plan_off(Kind::Viewing.flags(), &on, &json!({}), &needs()).is_none());
        assert!(mapping("not json").is_empty());
        assert!(mapping("{}").is_empty());
    }

    #[test]
    fn what_is_on_now() {
        let eula = flags(json!({"acrAllowed": false, "customAdAllowed": true}));
        let settings = flags(json!({
            "livePlus": "off", "lmt": "on", "dbgLogUpload": "true", "faultLogUpload": false,
        }));
        let on = on_now(Some(&eula), &settings);
        assert_eq!(on, [Kind::Ads, Kind::Logs]);
        assert_eq!(summary(&on, true), "Ad tracking, log uploads · ACR running");
        assert_eq!(summary(&[], false), "Nothing");
        // Keys a TV does not have count as off.
        assert!(on_now(None, &Map::new()).is_empty());
        assert!(Off::Bool(false).is(&json!("false")));
        assert!(Off::Word("off").is(&json!("OFF")));
        assert_eq!(Kind::from_key("logs"), Some(Kind::Logs));
    }
}
