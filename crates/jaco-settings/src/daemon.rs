//! The window's link to the dictation daemon, over D-Bus: its state, read twice a second on a
//! thread of its own, and `Reload` after a settings change.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbus::blocking::Connection;

const NAME: &str = "dev.pbou.Jaco";
const PATH: &str = "/dev/pbou/Jaco";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DaemonState {
    NotRunning,
    /// "loading", "idle", "recording", "transcribing" or "error", with the daemon's message.
    Running { state: String, message: String },
}

/// Follows the daemon's state in the background; read it with [`Watcher::get`].
#[derive(Clone)]
pub struct Watcher {
    state: Arc<Mutex<DaemonState>>,
}

impl Watcher {
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(DaemonState::NotRunning));
        let shared = state.clone();
        std::thread::Builder::new()
            .name("jaco-settings-watch".into())
            .spawn(move || {
                let conn = Connection::session().ok();
                loop {
                    let now = conn.as_ref().map(read).unwrap_or(DaemonState::NotRunning);
                    *shared.lock().unwrap() = now;
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
            .expect("spawn the daemon watcher");
        Self { state }
    }

    pub fn get(&self) -> DaemonState {
        self.state.lock().unwrap().clone()
    }
}

fn read(conn: &Connection) -> DaemonState {
    let get = |prop: &str| -> Option<String> {
        let reply = conn
            .call_method(Some(NAME), PATH, Some("org.freedesktop.DBus.Properties"), "Get", &(NAME, prop))
            .ok()?;
        let v: zbus::zvariant::OwnedValue = reply.body().deserialize().ok()?;
        String::try_from(v).ok()
    };
    match get("State") {
        Some(state) => DaemonState::Running { state, message: get("LastMessage").unwrap_or_default() },
        None => DaemonState::NotRunning,
    }
}

/// Asks the daemon to start again with the settings file as it is now (in the background). If it
/// is restarting already (after a previous change), its name is briefly gone: keep asking for a
/// while, so the latest settings are always the ones it runs with.
pub fn reload() {
    std::thread::spawn(|| {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let result = Connection::session().and_then(|c| c.call_method(Some(NAME), PATH, Some(NAME), "Reload", &()));
            match result {
                Ok(_) => return,
                Err(_) if std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(250)),
                Err(e) => {
                    eprintln!("[jaco-settings] could not ask the daemon to reload: {e}");
                    return;
                }
            }
        }
    });
}

/// One settings window at a time: the first owns `dev.pbou.Jaco.Settings`; a second launch asks
/// it to come forward and leaves. Returns the flag the window watches, or None for a second launch.
pub fn single_instance() -> Option<&'static AtomicBool> {
    const SETTINGS: &str = "dev.pbou.Jaco.Settings";
    const SETTINGS_PATH: &str = "/dev/pbou/Jaco/Settings";
    static RAISE: AtomicBool = AtomicBool::new(false);
    static CONN: std::sync::OnceLock<Connection> = std::sync::OnceLock::new();

    struct Window;
    #[zbus::interface(name = "dev.pbou.Jaco.Settings")]
    impl Window {
        fn activate(&self) {
            RAISE.store(true, Ordering::Relaxed);
        }
    }

    let Ok(conn) = zbus::blocking::connection::Builder::session().and_then(|b| b.serve_at(SETTINGS_PATH, Window)).and_then(|b| b.build()) else {
        return Some(&RAISE); // no session bus: just run
    };
    match conn.request_name_with_flags(SETTINGS, zbus::fdo::RequestNameFlags::DoNotQueue.into()) {
        Ok(zbus::fdo::RequestNameReply::PrimaryOwner) => {
            let _ = CONN.set(conn);
            Some(&RAISE)
        }
        _ => {
            let _ = conn.call_method(Some(SETTINGS), SETTINGS_PATH, Some(SETTINGS), "Activate", &());
            None
        }
    }
}
