//! Sends your changes to one thing one call at a time ([`crate::in_turn`]): shown at once, put
//! back with a toast when Slack refuses, read again when its answer was lost.

use super::reread::Write;
use super::serve::Ctx;
use crate::in_turn::{Answer, InTurn, Next, Wish};
use crate::model::Model;
use crate::source::SlackSource;
use slack_api::Error;
use std::hash::Hash;
use std::sync::Arc;
use tokio::task::JoinHandle;

const UNSURE: &str = "Slack didn't answer. The last change may not be saved.";

/// Something you can change, as the key of its turn.
pub(super) trait Change<S: SlackSource + 'static>:
    Clone + Eq + Hash + Send + Sync + 'static
{
    type Value: Wish + Send + Sync + 'static;

    fn turns(m: &mut Model) -> &mut InTurn<Self, Self::Value>;

    /// What shows; `None` when there is nothing to change.
    fn now(&self, m: &Model) -> Option<Self::Value>;

    fn show(&self, ctx: &Ctx<S>, m: &mut Model, v: &Self::Value);

    /// The call that makes `to` of `from`. A refusal that says Slack has it already is `Ok`.
    fn send(
        &self,
        ctx: &Arc<Ctx<S>>,
        from: &Self::Value,
        to: &Self::Value,
    ) -> impl Future<Output = slack_api::Result<()>> + Send;

    /// What Slack has after a lost answer to `send`, asked once; `None` when it does not say.
    fn read(
        &self,
        ctx: &Arc<Ctx<S>>,
        from: &Self::Value,
        to: &Self::Value,
    ) -> impl Future<Output = Option<Self::Value>> + Send;

    /// The toast when `send` was refused.
    fn words(&self, e: &Error, from: &Self::Value, to: &Self::Value) -> String;

    /// `wish` was given up, or Slack may not have it: keep what was typed.
    fn given_up(&self, _: &mut Model, _wish: &Self::Value) {}

    /// Stores and publishes after an answer. Not `sure`: Slack may not have what shows.
    fn settled(&self, ctx: &Arc<Ctx<S>>, _sure: bool) {
        ctx.publish();
    }

    /// Held while a call runs, but not while Slack is read after a lost answer.
    fn hold(&self, _: &Ctx<S>) -> Option<Write> {
        None
    }
}

/// `r`, taken too when Slack refused with one of `codes`: it has it already.
pub(super) fn or_already(r: slack_api::Result<()>, codes: &[&str]) -> slack_api::Result<()> {
    match r {
        Err(Error::Slack { code }) if codes.contains(&code.as_str()) => Ok(()),
        r => r,
    }
}

/// Shows what `to` makes of what shows now and sends it in turn; `to` may leave it (`None`).
/// The caller publishes. The task says whether Slack surely took the last wish; for a change that
/// joined a running turn it says yes, and that turn says the rest.
pub(super) fn change<S: SlackSource + 'static, C: Change<S>>(
    ctx: &Arc<Ctx<S>>,
    c: C,
    to: impl FnOnce(&C::Value) -> Option<C::Value>,
) -> Option<JoinHandle<bool>> {
    let mut m = ctx.model.lock().unwrap();
    let wished = C::turns(&mut m).wished(&c).cloned();
    let now = wished.or_else(|| c.now(&m))?;
    let wish = to(&now)?;
    let first = C::turns(&mut m).wish(c.clone(), now, wish.clone());
    c.show(ctx, &mut m, &wish);
    let held = first.then(|| c.hold(ctx));
    drop(m);
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        match held {
            Some(held) => run(&ctx, &c, held).await,
            None => true,
        }
    }))
}

/// The next call of `c`, or shows what Slack has at the end.
fn next<S: SlackSource + 'static, C: Change<S>>(
    ctx: &Ctx<S>,
    m: &mut Model,
    c: &C,
) -> Option<(C::Value, C::Value)> {
    match C::turns(m).next(c)? {
        Next::Call { from, to } => Some((from, to)),
        Next::Done(v) => {
            c.show(ctx, m, &v);
            None
        }
    }
}

async fn run<S: SlackSource + 'static, C: Change<S>>(
    ctx: &Arc<Ctx<S>>,
    c: &C,
    mut held: Option<Write>,
) -> bool {
    let mut taken = true;
    let mut call = next(ctx, &mut ctx.model.lock().unwrap(), c);
    if call.is_none() {
        c.settled(ctx, true);
    }
    while let Some((from, to)) = call {
        let r = c.send(ctx, &from, &to).await;
        let answer = match &r {
            Ok(()) => Answer::Taken,
            Err(e) if e.may_have_run() => {
                held = None;
                let read = c.read(ctx, &from, &to).await;
                read.map_or(Answer::Unknown, Answer::Read)
            }
            Err(_) => Answer::Refused,
        };
        let unknown = matches!(answer, Answer::Unknown);
        let (given_up, unsure) = {
            let mut m = ctx.model.lock().unwrap();
            let last = C::turns(&mut m).wished(c).cloned();
            let unknown = unknown && !C::turns(&mut m).landed(c);
            let given_up = C::turns(&mut m).answered(c, answer);
            if let Some(wish) = C::turns(&mut m).wished(c).cloned() {
                c.show(ctx, &mut m, &wish);
            }
            call = next(ctx, &mut m, c);
            let unsure = unknown && call.is_none();
            if let Some(last) = last.filter(|_| given_up || unsure) {
                c.given_up(&mut m, &last);
            }
            if call.is_some() && held.is_none() {
                held = c.hold(ctx);
            }
            (given_up, unsure)
        };
        taken = !given_up && !unsure;
        // The toast goes out with the row put back, not after it.
        match r {
            Err(e) if given_up || matches!(e, Error::InvalidAuth) => {
                let words = c.words(&e, &from, &to);
                ctx.write_failed(e, Some(&words));
            }
            Err(_) if unsure => ctx.toast(UNSURE, None),
            _ => {}
        }
        c.settled(ctx, !unsure);
    }
    taken
}
