//! Registers the launcher with webOS's application manager (SAM).
//!
//! As Home, SAM accepts the registration only from the caller id it launched,
//! `com.webos.app.home`, which the launcher's calls cannot carry: the root supervisor registers on
//! its behalf and passes each relaunch on as SIGUSR1 (`catch_relaunch`, `by_supervisor`). As an
//! ordinary app the launcher registers itself (`start`).
//!
//! SDL-webOS would, but it first reads the app's lifecycle version with `getAppInfo`, which webOS 11
//! only allows to partner and internal permission groups. A Homebrew Channel install cannot get
//! those (the installer drops them from `requiredACG`), so SDL gives up ("Failed to register app").
//! SAM then treats Splendid as an app that never checked in and kills and starts it again on every
//! relaunch: each press of Home, each wake-up. Registering here keeps one launcher alive and turns a
//! relaunch into an event that raises the window, as SDL would have done.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::Receiver,
};

/// Set by the SIGUSR1 handler: the supervisor saw SAM relaunch Home.
static RELAUNCHED: AtomicBool = AtomicBool::new(false);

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
    signalled: bool,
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
            signalled: false,
        }
    }

    /// Home: the supervisor registers it; relaunches arrive as SIGUSR1 (see `catch_relaunch`).
    pub fn by_supervisor() -> Self {
        Self {
            events: None,
            signalled: true,
        }
    }

    /// A launcher that does not register (desktop builds, tests).
    pub fn none() -> Self {
        Self {
            events: None,
            signalled: false,
        }
    }

    pub fn poll(&self) -> Option<Event> {
        if self.signalled && RELAUNCHED.swap(false, Ordering::Relaxed) {
            return Some(Event::Relaunch);
        }
        self.events.as_ref()?.try_recv().ok()
    }
}

/// Takes SIGUSR1 as "relaunched" from here on. Call first thing, before any worker starts: the
/// signal's default action would end the launcher.
pub fn catch_relaunch() {
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    {
        extern "C" fn relaunched(_signal: libc::c_int) {
            RELAUNCHED.store(true, Ordering::Relaxed);
        }
        // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
        unsafe {
            libc::signal(
                libc::SIGUSR1,
                relaunched as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
    }
}

/// The launcher's nice value. On a busy TV (LG's driver threads keep the load average near 30)
/// frames came out steadier at -10: 15-18 ms apart instead of 14-19 ms on a B3 (native-tv).
/// The supervisor uses the same value (`LAUNCHER_NICE` in helper/src/supervise.rs).
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub const NICE: i32 = -10;

/// Runs the launcher at [`NICE`]. Call first thing, before any thread starts: Linux keeps a nice
/// value per thread and new threads take their creator's. As Home the launcher runs as root and
/// may raise its own priority; started as an ordinary app it may not, and the supervisor raises
/// it when it runs.
pub fn raise_priority() {
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    {
        // SAFETY: setpriority on the calling thread (who = 0) only changes its scheduling.
        if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, NICE) } != 0 {
            eprintln!(
                "Splendid: priority left as it was: {}",
                std::io::Error::last_os_error()
            );
        }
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
    match helpers::register(&app_id, method) {
        Ok(events) => Some(events),
        Err(error) => {
            eprintln!("Splendid lifecycle: {error}");
            None
        }
    }
}

/// The call goes through LG's libhelpers, as SDL's would: it registers its bus connection under
/// the app id it derives from the executable's path, which is how SAM knows the caller (an
/// anonymous connection is refused with "cannot find caller id"). Replies arrive on libhelpers'
/// own thread.
#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
mod helpers {
    use super::Event;
    use libc::{c_char, c_int, c_ulong, c_void};
    use std::{
        ffi::{CStr, CString},
        ptr,
        sync::{
            Mutex, OnceLock,
            mpsc::{Receiver, Sender, channel},
        },
    };

    /// libhelpers' call context (layout from SDL-webOS's `SDL_webos_helpers_sym.h`).
    #[repr(C)]
    struct HContext {
        callback: extern "C" fn(*mut c_void, *mut c_void, *mut HContext) -> c_int,
        userdata: *mut c_void,
        unknown: *mut c_void,
        multiple: c_int,
        public: c_int,
        token: c_ulong,
    }

    type Call = unsafe extern "C" fn(*const c_char, *const c_char, *mut HContext) -> c_int;
    type Message = unsafe extern "C" fn(*mut c_void) -> *const c_char;

    struct Shared {
        message: Message,
        events: Mutex<Sender<Event>>,
        method: &'static str,
    }

    static SHARED: OnceLock<Shared> = OnceLock::new();

    extern "C" fn reply(
        _handle: *mut c_void,
        message: *mut c_void,
        _context: *mut HContext,
    ) -> c_int {
        let Some(shared) = SHARED.get() else {
            return 1;
        };
        if message.is_null() {
            return 1;
        }
        // SAFETY: libhelpers passes a live message; its text is copied before returning.
        let text = unsafe { (shared.message)(message) };
        if text.is_null() {
            return 1;
        }
        // SAFETY: a NUL-terminated string owned by the message.
        let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return 1;
        };
        if value["returnValue"] == false {
            eprintln!("Splendid lifecycle: {} refused: {value}", shared.method);
        } else if let Some(event) = super::parse(&value) {
            if let Ok(sender) = shared.events.lock() {
                let _ = sender.send(event);
            }
        } else {
            eprintln!("Splendid lifecycle: {}: {value}", shared.method);
        }
        1
    }

    fn symbol(library: *mut c_void, name: &str) -> *mut c_void {
        let Ok(name) = CString::new(name) else {
            return ptr::null_mut();
        };
        // SAFETY: a valid library handle and NUL-terminated name.
        unsafe { libc::dlsym(library, name.as_ptr()) }
    }

    pub fn register(app_id: &str, method: &'static str) -> Result<Receiver<Event>, String> {
        let name = CString::new("libhelpers.so.2").map_err(|e| e.to_string())?;
        // SAFETY: plain dlopen of a system library SDL has already loaded; never closed.
        let library = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW) };
        if library.is_null() {
            return Err("libhelpers.so.2 is not available".into());
        }
        let call = symbol(library, "HLunaServiceCall");
        let message = symbol(library, "HLunaServiceMessage");
        if call.is_null() || message.is_null() {
            return Err("libhelpers has no HLunaServiceCall".into());
        }
        // SAFETY: both symbols have these C signatures (SDL-webOS declares them the same way).
        let (call, message) = unsafe {
            (
                std::mem::transmute::<*mut c_void, Call>(call),
                std::mem::transmute::<*mut c_void, Message>(message),
            )
        };
        let (sender, events) = channel();
        SHARED
            .set(Shared {
                message,
                events: Mutex::new(sender),
                method,
            })
            .map_err(|_| "Already registered")?;
        let uri = CString::new(format!("luna://com.webos.applicationManager/{method}"))
            .map_err(|e| e.to_string())?;
        let payload = CString::new(serde_json::json!({ "id": app_id }).to_string())
            .map_err(|e| e.to_string())?;
        // A subscription on the public bus, as SDL makes it. libhelpers keeps the context for the
        // subscription's lifetime, so it is never freed.
        let context = Box::leak(Box::new(HContext {
            callback: reply,
            userdata: ptr::null_mut(),
            unknown: ptr::null_mut(),
            multiple: 1,
            public: 1,
            token: 0,
        }));
        // SAFETY: valid strings and a context that lives for the rest of the process.
        let status = unsafe { call(uri.as_ptr(), payload.as_ptr(), context) };
        if status != 0 {
            return Err(format!("{method} could not be sent ({status})"));
        }
        eprintln!("Splendid lifecycle: {method} sent for {app_id}");
        Ok(events)
    }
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
        let home = Lifecycle::by_supervisor();
        assert!(home.poll().is_none());
        RELAUNCHED.store(true, Ordering::Relaxed);
        assert_eq!(home.poll(), Some(Event::Relaunch));
        assert!(home.poll().is_none());
    }
}
