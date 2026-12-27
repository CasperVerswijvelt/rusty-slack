//! Typing in a list jumps to an item: the typed prefix picks the first item whose label starts
//! with it, a repeated letter cycles the items starting with it, and a pause starts over. For a
//! list that builds only part of its items, where the toolkit cannot do it.

/// How long, in seconds, the next letter still belongs to the prefix.
const PAUSE: f64 = 1.0;

#[derive(Default)]
pub struct TypeSelect {
    prefix: String,
    at: f64,
}

impl TypeSelect {
    /// A key that moves by position ends the prefix.
    pub fn reset(&mut self) {
        self.prefix.clear();
    }

    /// The item among `labels` that `typed` at `now` goes to, from the focused item `from`.
    pub fn typed<S: AsRef<str>>(
        &mut self,
        typed: &str,
        now: f64,
        from: Option<usize>,
        labels: &[S],
    ) -> Option<usize> {
        if now - self.at > PAUSE {
            self.prefix.clear();
        }
        self.at = now;
        self.prefix.push_str(&typed.to_lowercase());
        let first = self.prefix.chars().next()?;
        let cycle = self.prefix.chars().all(|c| c == first);
        let mut one = [0; 4];
        let prefix: &str = match cycle {
            true => first.encode_utf8(&mut one),
            false => &self.prefix,
        };
        let start = match from {
            Some(at) if cycle => at + 1,
            _ => 0,
        };
        (0..labels.len())
            .map(|k| (start + k) % labels.len())
            .find(|&i| labels[i].as_ref().to_lowercase().starts_with(prefix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: [&str; 4] = ["Alpha", "beta", "Bravo, 1 unread", "gamma"];

    #[test]
    fn a_prefix_picks_the_first_match_and_a_repeated_letter_cycles() {
        let mut t = TypeSelect::default();
        assert_eq!(t.typed("b", 10.0, Some(0), &ITEMS), Some(1));
        assert_eq!(t.typed("b", 10.5, Some(1), &ITEMS), Some(2));
        assert_eq!(t.typed("b", 11.0, Some(2), &ITEMS), Some(1), "wraps");
    }

    #[test]
    fn letters_typed_together_narrow_and_a_pause_starts_over() {
        let mut t = TypeSelect::default();
        assert_eq!(t.typed("b", 10.0, None, &ITEMS), Some(1));
        assert_eq!(t.typed("R", 10.5, Some(1), &ITEMS), Some(2));
        assert_eq!(t.typed("g", 12.0, Some(2), &ITEMS), Some(3));
        t.reset();
        assert_eq!(t.typed("a", 12.1, Some(3), &ITEMS), Some(0));
        assert_eq!(t.typed("z", 14.0, Some(0), &ITEMS), None);
    }
}
