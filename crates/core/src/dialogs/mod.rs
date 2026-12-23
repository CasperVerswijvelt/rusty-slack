//! The dialogs an app opens (`views.*`): the open ones, what is typed in them, the checks before
//! a submit and what to draw. Pure: a method gives back what to send, nothing is sent here.
//! Nothing of a dialog is stored, and no `Debug` prints a view id, a token, a text or an input.

pub mod echo;
mod input;
pub(crate) mod stack;
pub(crate) mod tokens;
mod validate;
pub mod view_data;

#[cfg(test)]
mod tests;
