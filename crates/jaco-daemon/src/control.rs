//! Linux: the daemon's D-Bus face on the session bus, `dev.pbou.Jaco`.
//!
//! - `Toggle()`: start or stop a dictation. A GNOME custom shortcut calls it with
//!   `gdbus call --session --dest dev.pbou.Jaco --object-path /dev/pbou/Jaco --method dev.pbou.Jaco.Toggle`.
//! - `Reload()`: start again with the settings file as it is now.
//! - `TypeText(s)`: deliver this text as if it had been dictated (testing, e.g. accents per app).
//! - `State` property ("loading", "idle", "recording", "transcribing", "error", "nomodel"), with change signals, for the
//!   top bar button. "error" lasts 5 seconds; `LastMessage` then says what went wrong.

use std::sync::mpsc::Sender;
use std::time::Instant;

use anyhow::{Context, Result};
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::blocking::{Connection, connection};
use zbus::interface;

pub const NAME: &str = "dev.pbou.Jaco";
pub const PATH: &str = "/dev/pbou/Jaco";

/// What reaches the controller: requests from D-Bus (stamped when they arrived), and the model
/// once its background load ends.
pub enum Event {
    /// The model finished loading: what loaded, or why it failed.
    Loaded(Result<String, String>),
    Toggle(Instant),
    TypeText(String),
    /// Ctrl+C or SIGTERM: leave cleanly.
    Quit,
    /// The settings changed: leave cleanly and start again with them.
    Reload,
}

struct Control {
    events: Sender<Event>,
    state: &'static str,
    last_message: String,
}

#[interface(name = "dev.pbou.Jaco")]
impl Control {
    fn toggle(&self) {
        let _ = self.events.send(Event::Toggle(Instant::now()));
    }

    /// Starts the daemon again with the current settings (after the settings window changed them).
    fn reload(&self) {
        let _ = self.events.send(Event::Reload);
    }

    fn type_text(&self, text: String) {
        let _ = self.events.send(Event::TypeText(text));
    }

    #[zbus(property)]
    fn state(&self) -> &str {
        self.state
    }

    #[zbus(property)]
    fn last_message(&self) -> &str {
        &self.last_message
    }
}

/// Owns the bus name while alive.
pub struct ControlService {
    conn: Connection,
}

impl ControlService {
    pub fn start(events: Sender<Event>) -> Result<Self> {
        let conn = connection::Builder::session()?
            .serve_at(PATH, Control { events, state: "idle", last_message: String::new() })?
            .build()
            .context("cannot connect to the session bus")?;
        // Neither replace another Jaco daemon nor let one replace this one (zbus's default allows
        // both, which once left two daemons running, one of them deaf).
        let taken = || anyhow::anyhow!("another Jaco daemon is already running (it owns {NAME}); stop it first");
        match conn.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()) {
            Ok(RequestNameReply::PrimaryOwner) => {}
            Ok(_) | Err(zbus::Error::NameTaken) => return Err(taken()),
            Err(e) => return Err(e.into()),
        }
        Ok(Self { conn })
    }

    /// Publishes a new state, and the message that goes with it ("" for none).
    pub fn set_state(&self, state: &'static str, message: &str) {
        let set = || -> zbus::Result<()> {
            let iface = self.conn.object_server().interface::<_, Control>(PATH)?;
            {
                let mut c = iface.get_mut();
                c.state = state;
                c.last_message = message.to_string();
            }
            let c = iface.get();
            // Message first, so a listener reacting to the state already sees its message.
            zbus::block_on(c.last_message_changed(iface.signal_emitter()))?;
            zbus::block_on(c.state_changed(iface.signal_emitter()))
        };
        if let Err(e) = set() {
            eprintln!("[jaco] cannot publish state {state}: {e}");
        }
    }
}
