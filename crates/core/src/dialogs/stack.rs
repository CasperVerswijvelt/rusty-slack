//! The open dialogs of a workspace, the last on top.

use super::input::{Body, FieldKey, HeldInputs, Input, InputKind, control_id, split};
use super::tokens::Tokens;
use super::validate;
use super::view_data::{self, DialogApp, DialogView, Phase};
use crate::interact::action::action_json;
use crate::interact::options::{Menu, Target};
use crate::interact::uses::same_choice;
use crate::interact::{Choice, ControlId, Field, Found, Held, Stamp, initial_users};
use crate::mrkdwn::NameLookup;
use chrono_tz::Tz;
use slack_api::{
    AppRef, BlockAction, Bot, ClientToken, DispatchOn, SubmitReply, View, ViewClose, ViewOpened,
    ViewSubmit, ViewUpdated,
};
use slack_store::ElementRecord;
use std::collections::{BTreeMap, HashMap};
use std::fmt;

/// Slack's own limit for the dialogs of one stack (`push_limit_reached`).
const MAX_DEPTH: usize = 3;
const UNREADABLE: &str = "This form could not be read.";
const TOO_DEEP: &str = "The app opened too many dialogs.";

#[derive(Default)]
pub(crate) struct Dialogs {
    stack: Vec<Dialog>,
    /// By bot id.
    apps: HashMap<String, DialogApp>,
    /// Numbers dialogs, fetches, submits and presses: a higher one came later.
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
    /// Counts the views taken in place of the one before.
    pub rev: u64,
    /// Counts the views that have none of the fields before.
    pub step: u64,
    /// Counts the submits with an outcome.
    pub answered: u64,
    /// The count of the last text taken, by field.
    pub taken: HashMap<FieldKey, u64>,
    /// `body` is the view, not only what its event announced.
    pub loaded: bool,
    /// The number of the last fetch, while it is on its way.
    fetching: Option<u64>,
    /// The last submit.
    submit: u64,
    /// The view was replaced since that submit.
    changed: bool,
    /// Buttons that wait for the app, by the number of their press.
    pub busy: HashMap<FieldKey, u64>,
    /// Text that goes to the app once typing rests, by the number of the last change.
    resting: HashMap<FieldKey, u64>,
}

/// What an event did.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Change {
    Ignored,
    Shown,
    /// Fetch the view with this id (`views.get`), then call [`Dialogs::loaded`] or
    /// [`Dialogs::load_failed`] with the number.
    Fetch(String, u64),
}

/// A use of a control to send. `press`: the button waits until [`Dialogs::free`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Use {
    pub call: BlockAction,
    pub press: Option<u64>,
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
            (true, None) => self.fetch(&e.view_id),
        }
    }

    /// `view_updated`, of a dialog that is open.
    pub(crate) fn updated(&mut self, e: &ViewUpdated) -> Change {
        let Some(d) = self.find(&e.view_id) else {
            return Change::Ignored;
        };
        match &e.view {
            Some(view) => {
                d.changed = true;
                d.adopt(Body::new(view.clone()));
                Change::Shown
            }
            None => self.fetch(&e.view_id),
        }
    }

    fn fetch(&mut self, view_id: &str) -> Change {
        self.last += 1;
        let number = self.last;
        match self.find(view_id) {
            Some(d) => {
                d.fetching = Some(number);
                Change::Fetch(view_id.into(), number)
            }
            None => Change::Ignored,
        }
    }

    /// The view asked for with [`Change::Fetch`]. An answer that a later event overtook is
    /// ignored.
    pub(crate) fn loaded(&mut self, number: u64, view: View) -> bool {
        let Some(d) = self.fetched(number) else {
            return false;
        };
        // One asked for before the submit is older than its answer: what that said stays.
        let older = number < d.submit;
        let said = older.then(|| (d.errors.clone(), d.phase.clone()));
        d.changed |= !older;
        d.adopt(Body::new(view));
        if let Some(said) = said {
            (d.errors, d.phase) = said;
        }
        true
    }

    /// The view could not be fetched. One that is already shown stays as it is.
    pub(crate) fn load_failed(&mut self, number: u64, text: &str) -> bool {
        let Some(d) = self.fetched(number) else {
            return false;
        };
        d.fetching = None;
        if !d.loaded {
            d.phase = Phase::Failed(text.into());
        }
        true
    }

    fn fetched(&mut self, number: u64) -> Option<&mut Dialog> {
        self.stack.iter_mut().find(|d| d.fetching == Some(number))
    }

    /// What the user put in a field. False when it does not take it, or not now.
    pub(crate) fn input(&mut self, id: &ControlId, choice: Choice) -> bool {
        self.put(id, choice, None)
    }

    /// [`Dialogs::input`], with what the choice needs from the open menu.
    fn put(&mut self, id: &ControlId, choice: Choice, menu: Option<&Menu>) -> bool {
        let Some((view, key)) = split(id) else {
            return false;
        };
        let Some(d) = self.find(view).filter(|d| d.usable()) else {
            return false;
        };
        let Some((field, input)) = d.body.field(&key) else {
            return false;
        };
        // Unpicking the last of many is no clearing: the submit checks it.
        let many = matches!(field, Field::Element(ElementRecord::Select(s)) if s.multi);
        if choice == Choice::Cleared && !many && !input.is_some_and(|i| i.optional) {
            return false;
        }
        let mut held = Held {
            choice: Some(choice),
            found: d.found(&key),
            labels: d
                .held
                .get(&key)
                .map_or_else(Default::default, |h| h.labels.clone()),
            unsent: false,
        };
        if let Some(menu) = menu {
            menu.hand_over(&mut held);
        }
        held.tidy();
        if !field.takes(&held) {
            return false;
        }
        d.errors.remove(&key.0);
        d.held.insert(key, held);
        true
    }

    /// A use of a control that is still the one `stamp` was drawn from: its choice, and the call
    /// when the app wants to know at once.
    pub(crate) fn use_control(
        &mut self,
        id: &ControlId,
        stamp: Stamp,
        choice: &Choice,
        menu: Option<&Menu>,
        team: &str,
        client_token: ClientToken,
    ) -> Option<Use> {
        let (d, key, element) = self.element(id, stamp)?;
        if d.busy.contains_key(&key) {
            return None;
        }
        let field = Field::Element(element);
        let presses = !field.stateful();
        if !presses {
            let held = d.held.get(&key);
            let now = held.and_then(|h| h.choice.clone());
            let now = now.or_else(|| field.initial());
            if !held.is_some_and(|h| h.unsent) && same_choice(now.as_ref(), Some(choice)) {
                return None;
            }
            let menu = menu.filter(|m| (&m.id, m.stamp) == (id, stamp));
            if !self.put(id, choice.clone(), menu) {
                return None;
            }
        }
        let call = self.action(id, choice, team, client_token)?;
        let press = presses.then(|| {
            self.last += 1;
            self.last
        });
        if let Some(number) = press
            && let Some(d) = self.stack.last_mut()
        {
            d.busy.insert(key, number);
        }
        Some(Use { call, press })
    }

    /// The call for `choice` of control `id` failed: the same choice may go again.
    pub(crate) fn not_sent(&mut self, id: &ControlId, choice: &Choice) {
        if let Some((view, key)) = split(id)
            && let Some(held) = self.find(view).and_then(|d| d.held.get_mut(&key))
            && held.choice.as_ref() == Some(choice)
        {
            held.unsent = true;
        }
    }

    /// The wait after press `number` is over. Whether it still was on.
    pub(crate) fn free(&mut self, number: u64) -> bool {
        let mut freed = false;
        for d in &mut self.stack {
            let before = d.busy.len();
            d.busy.retain(|_, n| *n != number);
            freed |= d.busy.len() != before;
        }
        freed
    }

    /// What is typed in a text field. A number when the app wants it once typing rests: then
    /// call [`Dialogs::rested`] with it.
    pub(crate) fn typed(&mut self, id: &ControlId, text: String, count: u64) -> Option<u64> {
        if !self.input(id, Choice::Text(text)) {
            return None;
        }
        let (view, key) = split(id)?;
        self.find(view)?.taken.insert(key, count);
        if !self.text_goes(id, |on| on.character) {
            return None;
        }
        self.last += 1;
        let number = self.last;
        let (view, key) = split(id)?;
        self.find(view)?.resting.insert(key, number);
        Some(number)
    }

    /// The call for the text of field `id` when nothing was typed there since `number`.
    pub(crate) fn rested(
        &mut self,
        id: &ControlId,
        number: u64,
        team: &str,
        client_token: ClientToken,
    ) -> Option<BlockAction> {
        let (view, key) = split(id)?;
        let resting = &mut self.find(view)?.resting;
        if resting.get(&key) != Some(&number) {
            return None;
        }
        resting.remove(&key);
        self.text_action(id, team, client_token)
    }

    /// The call for Enter in field `id`, when the app wants it.
    pub(crate) fn entered(
        &mut self,
        id: &ControlId,
        team: &str,
        client_token: ClientToken,
    ) -> Option<BlockAction> {
        if !self.text_goes(id, |on| on.enter) {
            return None;
        }
        let (view, key) = split(id)?;
        self.find(view)?.resting.remove(&key);
        self.text_action(id, team, client_token)
    }

    fn text_action(
        &self,
        id: &ControlId,
        team: &str,
        client_token: ClientToken,
    ) -> Option<BlockAction> {
        let (view, key) = split(id)?;
        let d = self.stack.iter().find(|d| d.id == view)?;
        let choice = d.body.field(&key)?.1?.choice(&d.held);
        let choice = choice.unwrap_or(Choice::Text(String::new()));
        self.action(id, &choice, team, client_token)
    }

    /// Whether the app wants the text of field `id` at `when`.
    fn text_goes(&self, id: &ControlId, when: impl Fn(&DispatchOn) -> bool) -> bool {
        let Some((view, key)) = split(id) else {
            return false;
        };
        let field = self
            .stack
            .iter()
            .find(|d| d.id == view)
            .and_then(|d| d.body.field(&key)?.1);
        field.is_some_and(|i| {
            i.dispatch && matches!(&i.kind, InputKind::Text { on, .. } if when(on))
        })
    }

    /// The control `id` of the top dialog, when it still is the one `stamp` was drawn from.
    fn element(&self, id: &ControlId, stamp: Stamp) -> Option<(&Dialog, FieldKey, &ElementRecord)> {
        let (view, key) = split(id)?;
        let top = self.stack.last();
        let d = top.filter(|d| d.id == view && d.usable())?;
        match d.body.field(&key)?.0 {
            Field::Element(e) if Stamp::of(e) == Some(stamp) => Some((d, key, e)),
            _ => None,
        }
    }

    /// Whether a menu opened on this control still has it.
    pub(crate) fn stands(&self, id: &ControlId, stamp: Stamp) -> bool {
        self.element(id, stamp).is_some()
    }

    /// The control of the top dialog a menu opens on.
    pub(crate) fn menu_target(&self, id: &ControlId, team: &str) -> Option<Target> {
        let (view, key) = split(id)?;
        let top = self.stack.last();
        let d = top.filter(|d| d.id == view && d.usable())?;
        let Field::Element(e) = d.body.field(&key)?.0 else {
            return None;
        };
        Some(Target {
            stamp: Stamp::of(e)?,
            element: e.clone(),
            held: d.held.get(&key).cloned().unwrap_or_default(),
            app: d.app(team)?,
            rec: None,
        })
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
            app: d.app(team)?,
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
            d.answered += 1;
            return Err(Refused::Fields {
                first: d.first_error(),
            });
        }
        let Some(state) = d.body.state(&d.held) else {
            d.phase = Phase::Failed(UNREADABLE.into());
            d.answered += 1;
            return Err(Refused::NotNow);
        };
        d.phase = Phase::Submitting;
        d.submit = number;
        d.changed = false;
        d.resting.clear();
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
        d.answered += 1;
        match reply {
            SubmitReply::Close => {
                self.stack.remove(i);
            }
            SubmitReply::Clear => self.stack.retain(|d| d.root != root),
            // An event since the submit has a newer view than this answer.
            SubmitReply::Update(_) if d.changed => {}
            SubmitReply::Update(view) => {
                // A view asked for since the submit is newer than this answer.
                let fetching = d.fetching.filter(|n| *n > number && d.id == view.id);
                d.id = view.id.clone();
                d.adopt(Body::new(*view));
                d.fetching = fetching;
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
        self.stack[i].answered += 1;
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

    /// [`DialogView::key`] of the top dialog.
    pub(crate) fn top(&self) -> Option<u64> {
        self.stack.last().map(|d| d.key)
    }

    /// The bot of the top dialog when its name is not known yet.
    pub(crate) fn unknown_app(&self) -> Option<&str> {
        let bot = self.stack.last()?.body.bot_id.as_deref()?;
        (!self.apps.contains_key(bot)).then_some(bot)
    }

    /// The people the app preselected in the top dialog.
    pub(crate) fn initial_users(&self) -> Vec<String> {
        let top = self.stack.last();
        let fields = top.into_iter().flat_map(|d| d.body.fields());
        fields
            .flat_map(|(_, f, _)| match f {
                Field::Element(e) => initial_users(e),
                Field::Text(_) => Vec::new(),
            })
            .collect()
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
            }
            return true;
        }
        if self.stack.iter().filter(|d| d.root == root).count() >= MAX_DEPTH {
            return false;
        }
        self.last += 1;
        // A dialog is an answer too.
        self.stack.iter_mut().for_each(|d| d.busy.clear());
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
            rev: 0,
            fetching: None,
            submit: 0,
            changed: false,
            busy: HashMap::new(),
            resting: HashMap::new(),
            step: 0,
            answered: 0,
            taken: HashMap::new(),
        });
        true
    }
}

impl Dialog {
    /// Takes a new view. What the user put in stays where block and action are the same.
    fn adopt(&mut self, body: Body) {
        self.held = self.body.carry(&self.held, &body);
        self.rev += 1;
        let before = |new: &Input| self.body.inputs().any(|old| old.block_id == new.block_id);
        if !body.inputs().any(before) {
            self.step += 1;
        }
        self.body = body;
        self.errors.clear();
        self.loaded = true;
        self.fetching = None;
        self.busy.clear();
        // A submit on its way still gets its answer.
        if self.phase != Phase::Submitting {
            self.phase = Phase::Ready;
        }
    }

    /// `None` without a bot: there is nobody to tell.
    fn app(&self, team: &str) -> Option<AppRef> {
        let b = &self.body;
        Some(AppRef {
            bot_id: b.bot_id.clone()?,
            app_id: b.app_id.clone(),
            team_id: b.app_team_id.clone().unwrap_or_else(|| team.into()),
            function_execution_id: None,
        })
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
            Self::Fetch(..) => "Fetch",
        })
    }
}
