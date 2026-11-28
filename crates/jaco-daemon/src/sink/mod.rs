//! The thin "type into the focused field" layer. One implementation per platform; the controller
//! only sees [`TextSink`].

pub mod ibus;

/// Why text could not be delivered. The controller logs it (and later shows it).
#[derive(Debug)]
pub enum Refused {
    /// No text field had focus.
    NoField,
    /// The focused field is a password or PIN field.
    SecureField,
    /// Another input method took over while we were delivering (the user or GNOME Shell switched).
    Taken,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refused::NoField => "no text field has focus",
            Refused::SecureField => "the focused field is a password field",
            Refused::Taken => "another input method took over",
        })
    }
}

impl std::error::Error for Refused {}

/// One dictation's hold on the focused field.
pub trait LiveText: Send + Sync {
    /// Shows `text` as provisional text (underlined, replaced by the next call); "" clears it.
    fn show(&self, text: &str);
    /// Clears the provisional text and types `text` now; the dictation goes on.
    fn commit(&self, text: &str) -> anyhow::Result<()>;
    /// Clears the provisional text and types `text` (may be empty) as one insertion; returns where
    /// it went (for logs), or an error, possibly a [`Refused`]. The field is then let go.
    fn finish(&self, text: &str) -> anyhow::Result<String>;
    /// Clears the provisional text and lets the field go, typing nothing.
    fn cancel(&self);
}

pub trait TextSink {
    /// Takes hold of the focused field for a dictation (refused for password fields).
    fn begin(&mut self) -> anyhow::Result<std::sync::Arc<dyn LiveText>>;

    /// Puts `text` into the field focused right now, as one insertion.
    fn deliver(&mut self, text: &str) -> anyhow::Result<String> {
        self.begin()?.finish(text)
    }
}
