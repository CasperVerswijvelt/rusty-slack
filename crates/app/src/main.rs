//! Rune UI only: draws `slack-core` view data and sends commands.

use rune::{AppSpec, Cx, El, col};

#[derive(Default)]
struct State;

fn view(_: &State, _: &mut Cx<State>) -> El {
    col()
}

fn main() {
    rune::run(AppSpec::<State>::new(
        "rusty-slack",
        (900.0, 600.0),
        State::default,
        view,
    ));
}
