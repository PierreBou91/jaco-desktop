//! Word error rate, the same rule as the phone app's `Wer.kt`: substitutions, deletions and
//! insertions needed to turn the transcript into the reference, over the number of reference words.
//! Both texts are normalised first, so case, punctuation and apostrophes do not count
//! ("L'hôpital," and "l hôpital" are the same two words).
//!
//! One difference: the phone normalises to Unicode NFC first. The texts we compare come from
//! FLEURS and from the models, both already NFC, so this skips it (no extra dependency).

#[derive(Clone, Copy, Debug, Default)]
pub struct Score {
    pub errors: usize,
    pub words: usize,
}

impl Score {
    pub fn percent(self) -> f64 {
        if self.words == 0 { 0.0 } else { 100.0 * self.errors as f64 / self.words as f64 }
    }
}

impl std::ops::Add for Score {
    type Output = Score;
    fn add(self, o: Score) -> Score {
        Score { errors: self.errors + o.errors, words: self.words + o.words }
    }
}

pub fn score(reference: &str, hypothesis: &str) -> Score {
    let r = words(reference);
    Score { errors: distance(&r, &words(hypothesis)), words: r.len() }
}

/// Lowercase, then anything that is not a letter or a digit splits words.
pub fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Levenshtein distance over words.
fn distance(a: &[String], b: &[String]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuation_case_and_apostrophes_do_not_count() {
        assert_eq!(score("L'hôpital, c'est ici.", "l hôpital c est ici").errors, 0);
    }

    #[test]
    fn counts_each_kind_of_error() {
        let s = score("le chat dort sur le lit", "le chien dort le lit rouge");
        assert_eq!((s.errors, s.words), (3, 6)); // chat->chien, missing "sur", extra "rouge"
    }
}
