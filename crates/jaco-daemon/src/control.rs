//! Linux: the daemon's D-Bus face on the session bus, `dev.pbou.Jaco`.
//!
//! - `Toggle()`: start or stop a dictation. A GNOME custom shortcut calls it with
//!   `gdbus call --session --dest dev.pbou.Jaco --object-path /dev/pbou/Jaco --method dev.pbou.Jaco.Toggle`.
//! - `TypeText(s)`: deliver this text as if it had been dictated (testing, e.g. accents per app).
//! - `State` property ("idle", "recording", "transcribing"), with change signals, for the top bar
//!   button.

use std::sync::mpsc::Sender;
use std::time::Instant;

use anyhow::{Context, Result};
use zbus::blocking::{Connection, connection};
use zbus::interface;

pub const NAME: &str = "dev.pbou.Jaco";
pub const PATH: &str = "/dev/pbou/Jaco";

/// What the outside world asks of the controller, stamped when it arrived.
pub enum Event {
    Toggle(Instant),
    TypeText(String),
    /// Ctrl+C or SIGTERM: leave cleanly.
    Quit,
}

struct Control {
    events: Sender<Event>,
    state: &'static str,
}

#[interface(name = "dev.pbou.Jaco")]
impl Control {
    fn toggle(&self) {
        let _ = self.events.send(Event::Toggle(Instant::now()));
    }

    fn type_text(&self, text: String) {
        let _ = self.events.send(Event::TypeText(text));
    }

    #[zbus(property)]
    fn state(&self) -> &str {
        self.state
    }
}

/// Owns the bus name while alive.
pub struct ControlService {
    conn: Connection,
}

impl ControlService {
    pub fn start(events: Sender<Event>) -> Result<Self> {
        let conn = connection::Builder::session()?
            .name(NAME)?
            .serve_at(PATH, Control { events, state: "idle" })?
            .build()
            .context("cannot take the D-Bus name dev.pbou.Jaco (is another Jaco daemon running?)")?;
        Ok(Self { conn })
    }

    pub fn set_state(&self, state: &'static str) {
        let set = || -> zbus::Result<()> {
            let iface = self.conn.object_server().interface::<_, Control>(PATH)?;
            iface.get_mut().state = state;
            zbus::block_on(iface.get().state_changed(iface.signal_emitter()))
        };
        if let Err(e) = set() {
            eprintln!("[jaco] cannot publish state {state}: {e}");
        }
    }
}
