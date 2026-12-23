//! What a UI keeps of a text field, to tell what core says from what was typed since.

use super::view_data::TextField;

#[derive(Debug, Default)]
pub struct Echo {
    /// The count of the last text sent ([`crate::Command::SetDialogText`]).
    sent: u64,
    /// The last text taken from core.
    core: String,
}

impl Echo {
    pub fn new(value: &str) -> Self {
        Self {
            sent: 0,
            core: value.into(),
        }
    }

    /// A text went to core. `count` is higher each time.
    pub fn sent(&mut self, count: u64) {
        self.sent = count;
    }

    /// The text to show in place of `shown`: only one core changed on its own, once it has
    /// all that was typed. Until then what it says is older.
    pub fn take<'a>(&mut self, field: &'a TextField, shown: &str) -> Option<&'a str> {
        if field.taken < self.sent || self.core == field.value {
            return None;
        }
        self.core.clone_from(&field.value);
        (field.value != shown).then_some(&field.value)
    }

    /// The count to send the text with again, when core never took it: it takes none during a
    /// submit.
    pub fn again(&self, field: &TextField) -> Option<u64> {
        (field.taken < self.sent).then_some(self.sent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::view_data::TextKind;
    use crate::interact::{ControlId, ControlKey, Place};

    fn field(value: &str, taken: u64) -> TextField {
        TextField {
            id: ControlId {
                place: Place::View("V1".into()),
                attachment: None,
                key: ControlKey::Block {
                    block: "b".into(),
                    action: "a".into(),
                },
            },
            kind: TextKind::Plain { multiline: false },
            value: value.into(),
            taken,
            placeholder: None,
            enter_sends: false,
            enabled: true,
        }
    }

    /// "a", type b, backspace: a late "a" and a late "ab" leave the field alone.
    #[test]
    fn a_late_echo_with_the_same_text_as_the_newest_is_not_taken_for_it() {
        let mut echo = Echo::new("a");
        echo.sent(1);
        echo.sent(2);
        for late in [field("a", 0), field("ab", 1), field("a", 2)] {
            assert_eq!(echo.take(&late, "a"), None);
        }
        // What core changes afterwards is taken.
        assert_eq!(echo.take(&field("new", 2), "a"), Some("new"));
    }

    #[test]
    fn a_text_core_did_not_take_goes_again() {
        let mut echo = Echo::new("");
        echo.sent(4);
        assert_eq!(echo.again(&field("", 3)), Some(4));
        assert_eq!(echo.again(&field("x", 4)), None);
    }
}
