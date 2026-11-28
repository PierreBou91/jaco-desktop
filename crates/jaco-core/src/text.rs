//! Putting the pieces of a dictation back together.

/// Joins the texts of consecutive pieces with spaces. A piece ends where the speaker paused, not
/// always where a sentence ends, and the model ends every piece with a full stop; when the next
/// piece starts with a lowercase letter, the model itself read it as a continuation, so that full
/// stop goes ("ce que je dis. même avec" becomes "ce que je dis même avec"). Question and
/// exclamation marks, ellipses, and full stops before a capital are kept.
pub fn join_pieces<S: AsRef<str>>(pieces: &[S]) -> String {
    let mut out = String::new();
    for piece in pieces.iter().map(|p| p.as_ref().trim()).filter(|p| !p.is_empty()) {
        let continues = piece.chars().next().is_some_and(char::is_lowercase);
        if continues && out.ends_with('.') && !out.ends_with("..") {
            out.pop();
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(piece);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::join_pieces;

    #[test]
    fn a_lowercase_continuation_loses_the_full_stop() {
        assert_eq!(join_pieces(&["ce que je dis.", "même avec un accent."]), "ce que je dis même avec un accent.");
    }

    #[test]
    fn real_sentence_ends_stay() {
        assert_eq!(join_pieces(&["C'est fini.", "Bref, voilà."]), "C'est fini. Bref, voilà.");
        assert_eq!(join_pieces(&["Vraiment ?", "oui"]), "Vraiment ? oui");
        assert_eq!(join_pieces(&["Et puis...", "rien"]), "Et puis... rien");
        assert_eq!(join_pieces(&["", " un ", "deux."]), "un deux.");
    }
}
