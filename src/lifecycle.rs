//! Registers the launcher with webOS's application manager (SAM) itself.
//!
//! SDL-webOS would, but it first reads the app's lifecycle version with `getAppInfo`, which webOS 11
//! only allows to partner and internal permission groups. A Homebrew Channel install cannot get
//! those (the installer drops them from `requiredACG`), so SDL gives up ("Failed to register app").
//! SAM then treats Splendid as an app that never checked in and kills and starts it again on every
//! relaunch: each press of Home, each wake-up. Registering here keeps one launcher alive and turns a
//! relaunch into an event that raises the window, as SDL would have done.
use std::sync::mpsc::Receiver;

/// What SAM asks of a registered app.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Brought to the front again (Home key, waking): raise the window.
    Relaunch,
    /// Asked to close (lifecycle v2): end normally.
    Close,
}

pub struct Lifecycle {
    events: Option<Receiver<Event>>,
}

impl Lifecycle {
    /// Registers on a worker thread of its own: `method` is the one SAM names in the launch data
    /// (`interfaceMethod`), else `registerNativeApp` (lifecycle v1, the version Splendid declares).
    pub fn start(app_id: &str, method: Option<&str>) -> Self {
        let method = match method {
            Some("registerApp") => "registerApp",
            _ => "registerNativeApp",
        };
        Self {
            events: spawn(app_id.to_owned(), method),
        }
    }

    /// A launcher that does not register (desktop builds, tests).
    pub fn none() -> Self {
        Self { events: None }
    }

    pub fn poll(&self) -> Option<Event> {
        self.events.as_ref()?.try_recv().ok()
    }
}

/// The event in one SAM reply: v2 replies carry `event`, v1 replies `message`.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub fn parse(reply: &serde_json::Value) -> Option<Event> {
    let kind = reply
        .get("event")
        .or_else(|| reply.get("message"))
        .and_then(serde_json::Value::as_str)?;
    match kind {
        "relaunch" => Some(Event::Relaunch),
        "close" => Some(Event::Close),
        _ => None,
    }
}

#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
fn spawn(app_id: String, method: &'static str) -> Option<Receiver<Event>> {
    let (sender, events) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("splendid-lifecycle".into())
        .spawn(move || {
            let mut bus = match crate::luna::Bus::open() {
                Ok(bus) => bus,
                Err(error) => {
                    eprintln!("Splendid lifecycle: {error}");
                    return;
                }
            };
            let uri = format!("luna://com.webos.applicationManager/{method}");
            if let Err(error) = bus.subscribe(&uri, &serde_json::json!({ "id": app_id })) {
                eprintln!("Splendid lifecycle: {method}: {error}");
                return;
            }
            loop {
                for reply in bus.pump() {
                    if reply["returnValue"] == false {
                        eprintln!("Splendid lifecycle: {method} refused: {reply}");
                        return;
                    }
                    if reply["event"] == "registered" || reply["subscribed"] == true {
                        eprintln!("Splendid lifecycle: registered with {method}");
                    }
                    if let Some(event) = parse(&reply)
                        && sender.send(event).is_err()
                    {
                        return;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        })
        .ok()?;
    Some(events)
}

#[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
fn spawn(_app_id: String, _method: &'static str) -> Option<Receiver<Event>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_both_lifecycle_versions() {
        assert_eq!(
            parse(&json!({"returnValue": true, "message": "relaunch"})),
            Some(Event::Relaunch)
        );
        assert_eq!(
            parse(&json!({"returnValue": true, "event": "relaunch", "parameters": {}})),
            Some(Event::Relaunch)
        );
        assert_eq!(
            parse(&json!({"returnValue": true, "event": "close", "reason": "undefined"})),
            Some(Event::Close)
        );
        assert_eq!(
            parse(&json!({"returnValue": true, "event": "registered"})),
            None
        );
        assert_eq!(
            parse(&json!({"returnValue": true, "subscribed": true})),
            None
        );
        assert!(Lifecycle::none().poll().is_none());
    }
}
