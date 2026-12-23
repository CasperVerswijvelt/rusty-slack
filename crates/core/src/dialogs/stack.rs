//! The open dialogs of a workspace, the last on top.

use super::input::{Body, FieldKey, HeldInputs, control_id, split};
use super::tokens::Tokens;
use super::validate;
use super::view_data::{self, DialogApp, DialogView, Phase};
use crate::interact::action::action_json;
use crate::interact::{Choice, ControlId, Found, Held};
use crate::mrkdwn::NameLookup;
use chrono_tz::Tz;
use slack_api::{
    AppRef, BlockAction, Bot, ClientToken, SubmitReply, View, ViewClose, ViewOpened, ViewSubmit,
    ViewUpdated,
};
use std::collections::{BTreeMap, HashMap};
use std::fmt;

/// Slack's own limit (`push_limit_reached`).
const MAX_DEPTH: usize = 3;
const UNREADABLE: &str = "This form could not be read.";
const TOO_DEEP: &str = "The app opened too many dialogs.";

#[derive(Default)]
pub(crate) struct Dialogs {
    stack: Vec<Dialog>,
    /// By bot id.
    apps: HashMap<String, DialogApp>,
    /// Numbers dialogs and submits.
    last: u64,
}

pub(super) struct Dialog {
    /// Stays the same when the app replaces the view.
    pub key: u64,
    pub id: String,
    root: String,
    pub body: Body,
    pub held: HeldInputs,
    /// By block id.
    pub errors: BTreeMap<String, String>,
    pub phase: Phase,
    /// `body` is the view, not only what its event announced.
    loaded: bool,
    /// The view is being fetched.
    fetching: bool,
    /// The last submit.
    submit: u64,
    /// The app changed the view since that submit.
    changed: bool,
}

/// What an event did.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Change {
    Ignored,
    Shown,
    /// Fetch the view with this id (`views.get`), then call [`Dialogs::loaded`] or
    /// [`Dialogs::load_failed`].
    Fetch(String),
}

/// A submit to send. Its answer goes to [`Dialogs::submitted`] or [`Dialogs::failed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Submission {
    pub number: u64,
    pub call: ViewSubmit,
}

/// Why a submit does not go out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refused {
    /// No dialog, one that is loading or already being sent, or one without a live submit.
    NotNow,
    /// The texts are in the view data. `first` is the first wrong field, `None` when that one is
    /// not supported.
    Fields { first: Option<ControlId> },
}

impl Dialogs {
    /// `view_opened`. Only for a call of this client, and at most [`MAX_DEPTH`] deep. One over a
    /// dialog that is closed by now stays closed too.
    pub(crate) fn opened(&mut self, e: &ViewOpened, tokens: &mut Tokens, now: i64) -> Change {
        if e.view_type.as_deref().is_some_and(|t| t != "modal")
            || !e
                .client_token
                .as_ref()
                .is_some_and(|t| tokens.take(t, e.timeout, now))
        {
            return Change::Ignored;
        }
        let root = match &e.previous_id {
            Some(previous) => match self.stack.iter().find(|d| d.id == *previous) {
                Some(d) => d.root.clone(),
                None => return Change::Ignored,
            },
            // A dialog of its own goes on top too: what was typed below stays.
            None => e.root_id.clone().unwrap_or_else(|| e.view_id.clone()),
        };
        let shown = match &e.view {
            Some(view) => self.push(e.view_id.clone(), root, Body::new(view.clone()), true),
            None => self.push(e.view_id.clone(), root, Body::announced(e), false),
        };
        match (shown, &e.view) {
            (false, _) => Change::Ignored,
            (true, Some(_)) => Change::Shown,
            (true, None) => Change::Fetch(e.view_id.clone()),
        }
    }

    /// `view_updated`, of a dialog that is open.
    pub(crate) fn updated(&mut self, e: &ViewUpdated) -> Change {
        let Some(d) = self.find(&e.view_id) else {
            return Change::Ignored;
        };
        d.changed = true;
        match &e.view {
            Some(view) => {
                d.adopt(Body::new(view.clone()));
                Change::Shown
            }
            None => {
                d.fetching = true;
                Change::Fetch(e.view_id.clone())
            }
        }
    }

    /// The view asked for with [`Change::Fetch`]. An answer that a later event overtook is
    /// ignored.
    pub(crate) fn loaded(&mut self, view: View) -> bool {
        let Some(d) = self.find(&view.id).filter(|d| d.fetching) else {
            return false;
        };
        d.adopt(Body::new(view));
        true
    }

    /// The view could not be fetched. One that is already shown stays as it is.
    pub(crate) fn load_failed(&mut self, view_id: &str, text: &str) -> bool {
        let Some(d) = self.find(view_id).filter(|d| d.fetching) else {
            return false;
        };
        d.fetching = false;
        if !d.loaded {
            d.phase = Phase::Failed(text.into());
        }
        true
    }

    /// What the user put in a field. False when it does not take it, or not now.
    pub(crate) fn input(&mut self, id: &ControlId, choice: Choice) -> bool {
        let Some((view, key)) = split(id) else {
            return false;
        };
        let Some(d) = self.find(view).filter(|d| d.usable()) else {
            return false;
        };
        let Some((field, input)) = d.body.field(&key) else {
            return false;
        };
        if choice == Choice::Cleared && !input.is_some_and(|i| i.optional) {
            return false;
        }
        let held = Held {
            choice: Some(choice),
            found: d.found(&key),
            labels: d
                .held
                .get(&key)
                .map_or_else(Default::default, |h| h.labels.clone()),
        };
        if !field.takes(&held) {
            return false;
        }
        d.errors.remove(&key.0);
        d.held.insert(key, held);
        true
    }

    /// The call that tells the app of a use of a control at once: any control outside a field,
    /// and fields that ask for it. `team` is the signed-in team. Call [`Dialogs::input`] first.
    pub(crate) fn action(
        &self,
        id: &ControlId,
        choice: &Choice,
        team: &str,
        client_token: ClientToken,
    ) -> Option<BlockAction> {
        let (view, key) = split(id)?;
        let d = self.stack.iter().find(|d| d.id == view && d.usable())?;
        let (field, input) = d.body.field(&key)?;
        if input.is_some_and(|i| !i.dispatch) {
            return None;
        }
        Some(BlockAction {
            app: AppRef {
                bot_id: d.body.bot_id.clone()?,
                app_id: d.body.app_id.clone(),
                team_id: d.body.app_team_id.clone().unwrap_or_else(|| team.into()),
                function_execution_id: None,
            },
            container: id.container(),
            action: action_json(field, choice, &d.found(&key))?,
            state: d.body.state(&d.held)?,
            client_token,
        })
    }

    /// Checks the top dialog and gives what to send.
    pub(crate) fn submit(&mut self, client_token: ClientToken) -> Result<Submission, Refused> {
        let number = self.last + 1;
        let d = self
            .stack
            .last_mut()
            .filter(|d| d.can_submit())
            .ok_or(Refused::NotNow)?;
        d.errors = validate::check(&d.body, &d.held);
        if !d.errors.is_empty() {
            d.phase = Phase::Ready;
            return Err(Refused::Fields {
                first: d.first_error(),
            });
        }
        let Some(state) = d.body.state(&d.held) else {
            d.phase = Phase::Failed(UNREADABLE.into());
            return Err(Refused::NotNow);
        };
        d.phase = Phase::Submitting;
        d.submit = number;
        d.changed = false;
        let call = ViewSubmit {
            view_id: d.id.clone(),
            state,
            client_token,
        };
        self.last = number;
        Ok(Submission { number, call })
    }

    /// The app's answer to a submit. False, and nothing changes, when that dialog is closed or
    /// no longer waits for this answer.
    pub(crate) fn submitted(&mut self, number: u64, reply: SubmitReply) -> bool {
        let Some(i) = self.waiting(number) else {
            return false;
        };
        let d = &mut self.stack[i];
        let root = d.root.clone();
        d.phase = Phase::Ready;
        match reply {
            SubmitReply::Close => {
                self.stack.remove(i);
            }
            SubmitReply::Clear => self.stack.retain(|d| d.root != root),
            // An event since the submit has a newer view than this answer.
            SubmitReply::Update(_) if d.changed => {}
            SubmitReply::Update(view) => {
                d.id = view.id.clone();
                d.adopt(Body::new(*view));
            }
            SubmitReply::Push(view) => {
                if !self.push(view.id.clone(), root, Body::new(*view), true) {
                    self.stack[i].phase = Phase::Failed(TOO_DEEP.into());
                }
            }
            SubmitReply::Errors(errors) => d.errors = errors,
        }
        true
    }

    /// The submit got no usable answer: the dialog and its input stay.
    pub(crate) fn failed(&mut self, number: u64, text: &str) -> bool {
        let Some(i) = self.waiting(number) else {
            return false;
        };
        self.stack[i].phase = Phase::Failed(text.into());
        true
    }

    /// Closes the top dialog, or with `all` or the dialog's own wish its whole stack. Gives the
    /// call to send when the app wants to know. Allowed during a submit: the answer is ignored.
    pub(crate) fn close(&mut self, all: bool, client_token: ClientToken) -> Option<ViewClose> {
        let top = self.stack.pop()?;
        let mut notify = top.body.notify_on_close;
        let all = all || top.body.clear_on_close;
        if all {
            self.stack.retain(|d| {
                let closes = d.root == top.root;
                notify |= closes && d.body.notify_on_close;
                !closes
            });
        }
        notify.then_some(ViewClose {
            view_id: top.id,
            root_id: all.then_some(top.root),
            client_token,
        })
    }

    /// The bot of the top dialog when its name is not known yet.
    pub(crate) fn unknown_app(&self) -> Option<&str> {
        let bot = self.stack.last()?.body.bot_id.as_deref()?;
        (!self.apps.contains_key(bot)).then_some(bot)
    }

    pub(crate) fn app_known(&mut self, bot_id: &str, bot: &Bot) {
        self.apps.insert(bot_id.into(), DialogApp::new(bot));
    }

    /// The top dialog, ready to draw.
    pub(crate) fn view(&self, names: &impl NameLookup, tz: Tz) -> Option<DialogView> {
        let top = self.stack.last()?;
        let app = top.body.bot_id.as_ref().and_then(|b| self.apps.get(b));
        Some(view_data::view(top, app, self.stack.len(), names, tz))
    }

    fn find(&mut self, id: &str) -> Option<&mut Dialog> {
        self.stack.iter_mut().find(|d| d.id == id)
    }

    fn waiting(&self, number: u64) -> Option<usize> {
        self.stack
            .iter()
            .position(|d| d.phase == Phase::Submitting && d.submit == number)
    }

    /// Puts a dialog on top; false when there are too many. One that is open already, told of
    /// twice, only takes the view.
    fn push(&mut self, id: String, root: String, body: Body, loaded: bool) -> bool {
        if let Some(d) = self.find(&id) {
            if loaded {
                d.adopt(body);
            } else {
                d.fetching = true;
            }
            return true;
        }
        if self.stack.len() >= MAX_DEPTH {
            return false;
        }
        self.last += 1;
        self.stack.push(Dialog {
            key: self.last,
            id,
            root,
            body,
            held: HeldInputs::new(),
            errors: BTreeMap::new(),
            phase: match loaded {
                true => Phase::Ready,
                false => Phase::Loading,
            },
            loaded,
            fetching: !loaded,
            submit: 0,
            changed: false,
        });
        true
    }
}

impl Dialog {
    /// Takes a new view. What the user put in stays where block and action are the same.
    fn adopt(&mut self, body: Body) {
        self.held = self.body.carry(&self.held, &body);
        self.body = body;
        self.errors.clear();
        self.loaded = true;
        self.fetching = false;
        // A submit on its way still gets its answer.
        if self.phase != Phase::Submitting {
            self.phase = Phase::Ready;
        }
    }

    fn found(&self, key: &FieldKey) -> Found {
        self.held
            .get(key)
            .map(|h| h.found.clone())
            .unwrap_or_default()
    }

    fn usable(&self) -> bool {
        self.loaded && self.phase != Phase::Submitting
    }

    /// Whether it has a submit button.
    pub(super) fn has_submit(&self) -> bool {
        self.body.submit.is_some() || self.body.inputs().next().is_some()
    }

    fn can_submit(&self) -> bool {
        let touched = || {
            self.body.inputs().any(|i| {
                let key = i.field().and_then(|f| f.key());
                key.is_some_and(|k| self.held.contains_key(&k))
                    && validate::filled(i.choice(&self.held).as_ref()) > 0
            })
        };
        self.usable() && self.has_submit() && (!self.body.submit_disabled || touched())
    }

    pub(super) fn submit_enabled(&self) -> bool {
        self.can_submit() && !validate::blocked(&self.body)
    }

    /// The first field with an error. `None` too when that one is not supported.
    pub(super) fn first_error(&self) -> Option<ControlId> {
        let input = self
            .body
            .inputs()
            .find(|i| self.errors.contains_key(&i.block_id))?;
        Some(control_id(&self.id, input.field()?.key()?))
    }
}

/// Structure only: no ids, tokens, texts or input.
impl fmt::Debug for Dialogs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.stack.iter().map(|d| &d.phase))
            .finish()
    }
}

impl fmt::Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ignored => "Ignored",
            Self::Shown => "Shown",
            Self::Fetch(_) => "Fetch",
        })
    }
}
