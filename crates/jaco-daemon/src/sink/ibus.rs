//! Linux: deliver text through an IBus input method engine, the desktop twin of an Android keyboard.
//!
//! The process registers an IBus component with one engine, `jaco`, at runtime (no file in
//! `/usr/share/ibus/component`). To deliver, it notes the current global engine (the user's keyboard
//! layout), makes `jaco` global, waits for IBus to tell the engine which field has focus and what kind
//! of field it is, commits the text as one UTF-8 string, then gives the previous engine back.
//!
//! What IBus expects was checked against the running `ibus-engine-simple` and the IBus source, and
//! follows the lessons in Myna's design notes (see docs/desktop-integration.md):
//! - the factory and the engine are served before the component is registered, so IBus never asks
//!   for an engine that does not answer yet;
//! - `FocusId` and `ActiveSurroundingText` are plain booleans (the real engine declares `(b)` but
//!   answers `b`, and IBus reads a boolean); `ContentType` is write-only, as on the real engine;
//! - engine calls are handled one at a time, in order (`spawn = false`): focus events must not
//!   overtake each other;
//! - no subscription to ibus-daemon's signals.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use zbus::blocking::{Connection, connection};
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, StructureBuilder, Value};

use super::{Refused, TextSink};

const ENGINE_NAME: &str = "jaco";
const COMPONENT_NAME: &str = "dev.pbou.Jaco";
const FACTORY_PATH: &str = "/org/freedesktop/IBus/Factory";
const ENGINE_PATH: &str = "/org/freedesktop/IBus/Engine/Jaco";
const IBUS: &str = "org.freedesktop.IBus";
const IBUS_PATH: &str = "/org/freedesktop/IBus";

/// The client name of the input context IBus focuses when no real field has focus.
const FAKE_CLIENT: &str = "fake";

/// How long to wait for IBus to focus our engine on the field after the switch.
const FOCUS_WAIT: Duration = Duration::from_millis(400);
/// IBus sends the field's content type (password or not) right after focusing the engine, as a
/// separate message: give it time to arrive before deciding.
const CONTENT_TYPE_SETTLE: Duration = Duration::from_millis(50);

/// IBus input purposes and hints that mark a field we must never type into.
const PURPOSE_PASSWORD: u32 = 8;
const PURPOSE_PIN: u32 = 9;
const HINT_HIDDEN_TEXT: u32 = 1 << 12;
/// The client can send the text around the cursor (IBUS_CAP_SURROUNDING_TEXT).
const CAP_SURROUNDING_TEXT: u32 = 1 << 5;
/// That text comes after the focus, through the app: how long to wait for it.
const SURROUNDING_WAIT: Duration = Duration::from_millis(150);

/// What IBus told our engine about the field it is attached to.
#[derive(Default, Debug)]
struct Field {
    focused: bool,
    /// IBus's name for the client (e.g. "gnome-shell", which fronts Wayland apps).
    client: String,
    purpose: u32,
    hints: u32,
    /// The field's IBus capabilities (`SetCapabilities`).
    caps: u32,
    /// The character just before the cursor (or the selection), once the field has told us;
    /// `Some(None)` when the cursor is at the start.
    before_cursor: Option<Option<char>>,
}

impl Field {
    /// Whether the field will tell us the text around the cursor.
    fn sends_surrounding_text(&self) -> bool {
        self.caps & CAP_SURROUNDING_TEXT != 0
    }

    fn secure(&self) -> bool {
        self.purpose == PURPOSE_PASSWORD || self.purpose == PURPOSE_PIN || self.hints & HINT_HIDDEN_TEXT != 0
    }
}

type Shared = Arc<(Mutex<Field>, Condvar)>;

pub struct IbusSink {
    conn: Option<Connection>,
    field: Shared,
}

impl IbusSink {
    /// Connects to IBus now, so a broken setup shows at startup rather than at the first dictation.
    pub fn connect() -> Result<Self> {
        let mut sink = IbusSink { conn: None, field: Shared::default() };
        sink.conn()?;
        Ok(sink)
    }

    fn conn(&mut self) -> Result<&Connection> {
        if self.conn.is_none() {
            self.conn = Some(open(self.field.clone())?);
        }
        Ok(self.conn.as_ref().unwrap())
    }

    fn try_deliver(&mut self, text: &str) -> Result<String> {
        let field = self.field.clone();
        let conn = self.conn()?;
        let t0 = Instant::now();

        let previous = global_engine(conn)?;
        let already_ours = previous.as_deref() == Some(ENGINE_NAME);
        if !already_ours {
            set_global_engine(conn, ENGINE_NAME)?;
        }
        let switched = t0.elapsed();

        let result = (|| -> Result<String> {
            let (lock, cvar) = &*field;
            let guard = lock.lock().unwrap();
            let (guard, _) = cvar.wait_timeout_while(guard, FOCUS_WAIT, |f| !f.focused).unwrap();
            drop(guard);
            std::thread::sleep(CONTENT_TYPE_SETTLE);
            let f = lock.lock().unwrap();
            // A field that sends the text around the cursor: give it a moment to arrive.
            let (f, _) = cvar
                .wait_timeout_while(f, SURROUNDING_WAIT, |f| {
                    f.focused && f.sends_surrounding_text() && f.before_cursor.is_none()
                })
                .unwrap();
            if !f.focused {
                bail!(Refused::NoField);
            }
            if f.secure() {
                bail!(Refused::SecureField);
            }
            let client = f.client.clone();
            let before = f.before_cursor.flatten();
            drop(f);
            let text = with_leading_space(before, text);
            // GNOME Shell can re-apply its input source behind us: check the switch stuck.
            if global_engine(conn)?.as_deref() != Some(ENGINE_NAME) {
                bail!(Refused::Taken);
            }
            commit_text(conn, &text)?;
            Ok(client)
        })();
        let committed = t0.elapsed();

        // Give the user's input method back, unless someone else already took over.
        if let Some(prev) = previous.filter(|p| p != ENGINE_NAME)
            && global_engine(conn)?.as_deref() == Some(ENGINE_NAME)
        {
            set_global_engine(conn, &prev)?;
        }
        eprintln!(
            "[jaco] ibus: switch {} ms, focus and commit {} ms, restore {} ms",
            switched.as_millis(),
            (committed - switched).as_millis(),
            (t0.elapsed() - committed).as_millis()
        );
        result
    }
}

impl IbusSink {
    /// Disconnects from IBus and gives the user's input method back.
    ///
    /// When a component registered at runtime goes away (ours, as we disconnect), ibus-daemon looks
    /// for the current global engine among runtime-registered engines only. The user's keyboard
    /// layouts are not there, so it drops the global engine and leaves none. So we note it, leave,
    /// wait for IBus to drop it, and set it again from a plain connection.
    pub fn shutdown(mut self) {
        let Some(conn) = self.conn.take() else { return };
        let current = global_engine(&conn).ok().flatten().filter(|e| e != ENGINE_NAME);
        drop(conn);
        let Some(engine) = current else { return };
        let restore = || -> Result<()> {
            let plain = connection::Builder::address(ibus_address()?.as_str())?.build()?;
            let deadline = Instant::now() + Duration::from_secs(1);
            while global_engine(&plain)?.as_deref() == Some(engine.as_str()) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            set_global_engine(&plain, &engine)
        };
        match restore() {
            Ok(()) => eprintln!("[jaco] ibus: input method {engine:?} kept"),
            Err(e) => eprintln!("[jaco] ibus: could not set {engine:?} back: {e:#}"),
        }
    }
}

impl TextSink for IbusSink {
    fn deliver(&mut self, text: &str) -> Result<String> {
        match self.try_deliver(text) {
            Err(e) if e.downcast_ref::<Refused>().is_none() => {
                // Most likely IBus restarted under us: reconnect to the new daemon and try once more,
                // so the dictation is not lost.
                eprintln!("[jaco] ibus: {e:#}; reconnecting");
                self.conn = None;
                let again = self.try_deliver(text);
                if again.as_ref().is_err_and(|e| e.downcast_ref::<Refused>().is_none()) {
                    self.conn = None;
                }
                again
            }
            other => other,
        }
    }
}

/// A space before the text when it would otherwise run on from what is already in the field: after
/// a letter, digit or punctuation, not after a space, an opening bracket or quote, or at the start.
/// Nothing when the field did not say what is before the cursor.
fn with_leading_space(before: Option<char>, text: &str) -> String {
    let joins = before.is_some_and(|c| !c.is_whitespace() && !"([{«“‘\"'/-".contains(c));
    let starts_closing = text.chars().next().is_some_and(|c| ".,;:!?)]}»…".contains(c));
    if joins && !starts_closing { format!(" {text}") } else { text.to_string() }
}

/// The IBusText's string: ("IBusText", attachments, text, attributes).
fn ibus_text_string(v: &Value<'_>) -> Option<String> {
    let mut v = v;
    while let Value::Value(inner) = v {
        v = inner;
    }
    match v {
        Value::Structure(s) => match s.fields().get(2) {
            Some(Value::Str(t)) => Some(t.to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// Opens a connection to IBus's own bus, serving the factory and the engine, then registers the
/// component (in that order: see the module notes).
fn open(field: Shared) -> Result<Connection> {
    let address = ibus_address()?;
    let conn = connection::Builder::address(address.as_str())?
        .serve_at(FACTORY_PATH, Factory)?
        .serve_at(FACTORY_PATH, Service { field: None })?
        .serve_at(ENGINE_PATH, Engine { field: field.clone() })?
        .serve_at(ENGINE_PATH, Service { field: Some(field) })?
        .build()
        .with_context(|| format!("cannot connect to IBus at {address}"))?;
    conn.call_method(Some(IBUS), IBUS_PATH, Some(IBUS), "RegisterComponent", &component())
        .context("IBus refused our component")?;
    Ok(conn)
}

/// What `ibus address` says, asked again at every connection: GNOME Shell restarts ibus-daemon (for
/// example when Xwayland starts), and the new daemon listens elsewhere. It honours `$IBUS_ADDRESS`.
fn ibus_address() -> Result<String> {
    let out = std::process::Command::new("ibus").arg("address").output().context("cannot run `ibus address`")?;
    let a = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if a.is_empty() || a == "(null)" {
        bail!("IBus is not running (`ibus address` found no daemon)");
    }
    Ok(a)
}

fn global_engine(conn: &Connection) -> Result<Option<String>> {
    let reply = conn.call_method(
        Some(IBUS),
        IBUS_PATH,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(IBUS, "GlobalEngine"),
    );
    let reply = match reply {
        Ok(r) => r,
        // IBus answers an error when no engine is global.
        Err(zbus::Error::MethodError(..)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let body = reply.body();
    let mut v: Value = body.deserialize()?;
    while let Value::Value(inner) = v {
        v = *inner;
    }
    // An IBusEngineDesc: (type name, attachments, name, ...).
    match v {
        Value::Structure(s) => match s.fields().get(2) {
            Some(Value::Str(name)) => Ok(Some(name.to_string())),
            _ => Err(anyhow!("unexpected GlobalEngine value")),
        },
        _ => Err(anyhow!("unexpected GlobalEngine value")),
    }
}

fn set_global_engine(conn: &Connection, name: &str) -> Result<()> {
    conn.call_method(Some(IBUS), IBUS_PATH, Some(IBUS), "SetGlobalEngine", &name)
        .with_context(|| format!("IBus could not switch to engine {name:?}"))?;
    Ok(())
}

fn commit_text(conn: &Connection, text: &str) -> Result<()> {
    conn.emit_signal(None::<&str>, ENGINE_PATH, "org.freedesktop.IBus.Engine", "CommitText", &ibus_text(text)?)?;
    Ok(())
}

fn empty_attachments() -> HashMap<String, Value<'static>> {
    HashMap::new()
}

/// An IBusText: ("IBusText", {}, text, <IBusAttrList>), the attribute list empty.
fn ibus_text(text: &str) -> Result<Value<'static>> {
    let attrs = StructureBuilder::new()
        .add_field("IBusAttrList")
        .add_field(empty_attachments())
        .add_field(Vec::<Value>::new())
        .build()?;
    let t = StructureBuilder::new()
        .add_field("IBusText")
        .add_field(empty_attachments())
        .add_field(text.to_string())
        .add_field(Value::from(attrs)) // a Value field is sent as a variant, as IBus expects
        .build()?;
    Ok(Value::from(t))
}

/// The IBusComponent we register: one engine, `jaco`, that keeps the user's keyboard layout.
fn component() -> Value<'static> {
    let version = env!("CARGO_PKG_VERSION");
    // Field order of IBusEngineDesc in IBus 1.5 (checked against the daemon's GlobalEngine value).
    let engine = StructureBuilder::new()
        .add_field("IBusEngineDesc")
        .add_field(empty_attachments())
        .add_field(ENGINE_NAME) // name
        .add_field("Jaco dictation") // longname
        .add_field("Offline speech to text") // description
        .add_field("") // language
        .add_field("Apache-2.0") // license
        .add_field("Jaco") // author
        .add_field("") // icon
        .add_field("default") // layout: keep the user's
        .add_field(0u32) // rank
        .add_field("") // hotkeys
        .add_field("") // symbol
        .add_field("") // setup
        .add_field("") // layout variant
        .add_field("") // layout option
        .add_field(version) // version
        .add_field("") // text domain
        .add_field("") // icon property key
        .build()
        .expect("static engine description");
    let component = StructureBuilder::new()
        .add_field("IBusComponent")
        .add_field(empty_attachments())
        .add_field(COMPONENT_NAME) // name
        .add_field("Jaco offline dictation") // description
        .add_field(version) // version
        .add_field("Apache-2.0") // license
        .add_field("Jaco") // author
        .add_field("https://github.com/PierreBou91/jaco-desktop") // homepage
        .add_field("") // exec: none, we register ourselves
        .add_field("") // text domain
        .add_field(Vec::<Value>::new()) // observed paths
        .add_field(vec![Value::from(engine)]) // engines, each a variant
        .build()
        .expect("static component");
    Value::from(component)
}

struct Factory;

#[interface(name = "org.freedesktop.IBus.Factory")]
impl Factory {
    fn create_engine(&self, name: &str) -> zbus::fdo::Result<OwnedObjectPath> {
        if name != ENGINE_NAME {
            return Err(zbus::fdo::Error::InvalidArgs(format!("no engine named {name:?}")));
        }
        Ok(ObjectPath::from_static_str_unchecked(ENGINE_PATH).into())
    }
}

/// IBus calls `Destroy` on engines (and factories) it lets go. Ours live as long as the process.
struct Service {
    field: Option<Shared>,
}

#[interface(name = "org.freedesktop.IBus.Service")]
impl Service {
    fn destroy(&self) {
        if let Some(f) = &self.field {
            f.0.lock().unwrap().focused = false;
        }
    }
}

struct Engine {
    field: Shared,
}

impl Engine {
    fn set_focus(&self, focused: bool, client: Option<&str>) {
        let (lock, cvar) = &*self.field;
        let mut f = lock.lock().unwrap();
        f.focused = focused;
        f.before_cursor = None; // a new field, or none: what is before its cursor is not known yet
        if let Some(c) = client {
            f.client = c.to_string();
        }
        cvar.notify_all();
    }
}

/// Every method the real engine has, so IBus never gets an error (it would ignore it silently).
#[interface(name = "org.freedesktop.IBus.Engine", spawn = false)]
impl Engine {
    /// We never consume keys: the user keeps typing normally while our engine is global.
    fn process_key_event(&self, _keyval: u32, _keycode: u32, _state: u32) -> bool {
        false
    }
    fn set_cursor_location(&self, _x: i32, _y: i32, _w: i32, _h: i32) {}
    fn process_hand_writing_event(&self, _coordinates: Vec<f64>) {}
    fn cancel_hand_writing(&self, _n_strokes: u32) {}
    fn set_capabilities(&self, caps: u32) {
        self.field.0.lock().unwrap().caps = caps;
    }
    fn property_activate(&self, _name: &str, _state: u32) {}
    fn property_show(&self, _name: &str) {}
    fn property_hide(&self, _name: &str) {}
    fn candidate_clicked(&self, _index: u32, _button: u32, _state: u32) {}
    fn focus_in(&self) {
        self.set_focus(true, Some(""));
    }
    fn focus_in_id(&self, _object_path: &str, client: &str) {
        // With nothing focused, IBus attaches engines to an internal input context of its own,
        // the client "fake": a commit there reaches no field.
        self.set_focus(client != FAKE_CLIENT, Some(client));
    }
    fn focus_out(&self) {
        self.set_focus(false, None);
    }
    fn focus_out_id(&self, _object_path: &str) {
        self.set_focus(false, None);
    }
    fn reset(&self) {}
    fn enable(&self) {}
    fn disable(&self) {
        self.set_focus(false, None);
    }
    fn page_up(&self) {}
    fn page_down(&self) {}
    fn cursor_up(&self) {}
    fn cursor_down(&self) {}
    /// The text around the cursor (positions in characters). Only the character before the cursor
    /// is kept, and never logged.
    fn set_surrounding_text(&self, text: Value<'_>, cursor_pos: u32, anchor_pos: u32) {
        let Some(t) = ibus_text_string(&text) else { return };
        let at = cursor_pos.min(anchor_pos) as usize;
        let before = at.checked_sub(1).and_then(|i| t.chars().nth(i));
        let (lock, cvar) = &*self.field;
        lock.lock().unwrap().before_cursor = Some(before);
        cvar.notify_all();
    }
    fn panel_extension_received(&self, _event: Value<'_>) {}
    fn panel_extension_register_keys(&self, _data: Value<'_>) {}

    /// Set by IBus after it focuses us on a field: (purpose, hints).
    #[zbus(property)]
    fn set_content_type(&mut self, value: (u32, u32)) {
        let mut f = self.field.0.lock().unwrap();
        f.purpose = value.0;
        f.hints = value.1;
    }
    /// Yes: tell us which client has focus (FocusInId), handy in logs.
    #[zbus(property)]
    fn focus_id(&self) -> bool {
        true
    }
    /// Yes: we read the character before the cursor, to put a space between two dictations.
    /// (ibus-daemon reads this once per engine name and keeps it until it restarts.)
    #[zbus(property)]
    fn active_surrounding_text(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::with_leading_space;

    #[test]
    fn a_space_only_where_text_would_run_on() {
        assert_eq!(with_leading_space(Some('.'), "Bonjour"), " Bonjour");
        assert_eq!(with_leading_space(Some('a'), "suite"), " suite");
        assert_eq!(with_leading_space(Some(' '), "suite"), "suite");
        assert_eq!(with_leading_space(Some('('), "suite"), "suite");
        assert_eq!(with_leading_space(None, "Début"), "Début");
        assert_eq!(with_leading_space(Some('a'), ", et"), ", et");
    }
}
