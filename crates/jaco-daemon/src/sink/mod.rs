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

pub trait TextSink {
    /// Puts `text` into the field focused right now, as one insertion.
    /// Returns a short name for where it went (for logs), or an error, possibly a [`Refused`].
    fn deliver(&mut self, text: &str) -> anyhow::Result<String>;
}
