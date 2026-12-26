//! Number row keys on every layout.

use super::*;

/// `c` typed on the number row key of `digit`, which types `base` unmodified.
fn on_digit_key(p: Platform, m: M, c: char, digit: u8, base: char) -> Option<Action> {
    let pressed = Chord::pressed(m.cmd, m.ctrl, m.alt, m.shift, m.logo, Key::Char(c));
    let chord = by_digit_key(p, pressed, digit, Some(base));
    find(p, Scope::Window, chord).or_else(|| find(p, Scope::MessageBox, chord))
}

const NONE: M = M {
    cmd: false,
    ctrl: false,
    alt: false,
    shift: false,
    logo: false,
};

/// The platform's shortcut modifier, as the toolkit reports it.
fn primary_of(p: Platform) -> M {
    M {
        cmd: true,
        ctrl: p == Platform::Other,
        logo: p == Platform::Mac,
        ..NONE
    }
}

/// What French AZERTY's number row types unshifted, from the 1 key to the 0 key.
const FRENCH: [char; 10] = ['&', 'é', '"', '\'', '(', '-', 'è', '_', 'ç', 'à'];

#[test]
fn a_number_row_key_is_its_digit_unless_it_types_a_shortcut() {
    use WindowAction::{Home, More, Tab, Workspace, ZoomOut, ZoomReset};
    for p in PLATFORMS {
        let primary = primary_of(p);
        let shifted = M {
            shift: true,
            ..primary
        };
        let rail = match p {
            Platform::Mac => M { ctrl: true, ..NONE },
            Platform::Other => M { alt: true, ..NONE },
        };
        let is = |m, c, d, base| on_digit_key(p, m, c, d, base);
        let window = |a| Some(Action::Window(a));
        for (digit, c) in (1..=9).zip(FRENCH) {
            let want = if digit == 6 { ZoomOut } else { Workspace };
            assert_eq!(is(primary, c, digit, c), window(want), "{p:?} {c}");
        }
        assert_eq!(is(primary, 'à', 0, 'à'), window(ZoomReset));
        assert_eq!(is(rail, '&', 1, '&'), window(Home));
        assert_eq!(is(rail, 'é', 2, 'é'), window(Tab(RailTab::Dms)));
        assert_eq!(is(rail, 'à', 0, 'à'), window(More));
        // Shift types the digit. The list and quote chords stay; 6 reaches its workspace,
        // whose plain chord is zoom out.
        for (digit, format) in [
            (7, FormatKey::Ordered),
            (8, FormatKey::Bullet),
            (9, FormatKey::Quote),
        ] {
            let c = char::from(b'0' + digit);
            let base = FRENCH[usize::from(digit) - 1];
            assert_eq!(
                is(shifted, c, digit, base),
                Some(Action::Box(BoxAction::Format(format))),
                "{p:?} {digit}"
            );
        }
        assert_eq!(is(shifted, '6', 6, '-'), window(Workspace));
        // Off macOS Shift and the keys of 1 to 5 and 0 are the views of the rail.
        let files = (p == Platform::Other).then_some(Action::Window(Tab(RailTab::Files)));
        assert_eq!(is(shifted, '5', 5, '('), files, "{p:?}");
        // QWERTY: Shift+6 types "^", or "6" where the toolkit reports the unshifted key.
        assert_eq!(is(shifted, '^', 6, '6'), None);
        assert_eq!(is(shifted, '6', 6, '6'), None);
        // German Shift+7 types "/": the list of shortcuts, as before.
        assert_eq!(is(shifted, '/', 7, '7'), window(WindowAction::Shortcuts));
        // Punctuation a layout types on a number key keeps its own meaning.
        for c in ['-', '=', '+', '/', '[', ']'] {
            let chord = Chord::pressed(
                primary.cmd,
                primary.ctrl,
                false,
                false,
                primary.logo,
                Key::Char(c),
            );
            assert_eq!(by_digit_key(p, chord, 4, Some(c)), chord, "{p:?} {c}");
        }
        // AltGr (Ctrl+Alt) does nothing; with no modifier the character is text.
        let alt_gr = M {
            alt: true,
            ctrl: true,
            ..primary
        };
        assert_eq!(is(alt_gr, '{', 4, '\''), None);
        assert_eq!(is(NONE, '&', 1, '&'), None);
    }
}

#[test]
fn ctrl_shift_and_a_number_key_is_a_view_of_the_rail_off_macos_on_every_layout() {
    use WindowAction::{Home, More, Tab, Workspace, ZoomReset};
    let p = Platform::Other;
    let primary = primary_of(p);
    let shifted = M {
        shift: true,
        ..primary
    };
    let tab = |t| Some(Action::Window(Tab(t)));
    let window = |a| Some(Action::Window(a));
    let want = [
        window(Home),
        tab(RailTab::Dms),
        tab(RailTab::Activity),
        tab(RailTab::Later),
        tab(RailTab::Files),
    ];
    // What Shift types on the keys of 1 to 5 and 0: US, then French AZERTY.
    let us = (
        ['!', '@', '#', '$', '%'],
        ['1', '2', '3', '4', '5'],
        ')',
        '0',
    );
    let french = (
        ['1', '2', '3', '4', '5'],
        ['&', 'é', '"', '\'', '('],
        '0',
        'à',
    );
    for (typed, bases, zero, zero_base) in [us, french] {
        for (i, digit) in (1..=5u8).enumerate() {
            let got = on_digit_key(p, shifted, typed[i], digit, bases[i]);
            assert_eq!(got, want[i], "{digit} {}", typed[i]);
            // Without Shift the key stays the workspace.
            let plain = on_digit_key(p, primary, bases[i], digit, bases[i]);
            assert_eq!(plain, window(Workspace), "{digit}");
        }
        assert_eq!(on_digit_key(p, shifted, zero, 0, zero_base), window(More));
        assert_eq!(
            on_digit_key(p, primary, zero_base, 0, zero_base),
            window(ZoomReset)
        );
    }
    // Swiss German types "+" and "=" there, which zoom; its other symbols are no shortcut.
    for (typed, digit) in [('+', 1), ('=', 0)] {
        let got = on_digit_key(p, shifted, typed, digit, char::from(b'0' + digit));
        assert_eq!(got, window(WindowAction::ZoomIn), "{typed}");
    }
    assert_eq!(on_digit_key(p, shifted, '"', 2, '2'), tab(RailTab::Dms));
    // macOS digits are as they were.
    let mac = M {
        shift: true,
        ..primary_of(Platform::Mac)
    };
    assert_eq!(on_digit_key(Platform::Mac, mac, '@', 2, '2'), None);
    assert_eq!(
        on_digit_key(Platform::Mac, mac, '0', 0, 'à'),
        window(ZoomReset)
    );
    // A key whose place is unknown keeps its meaning (AZERTY types a digit with Shift).
    let unplaced = |c| {
        let chord = Chord::pressed(true, true, false, true, false, Key::Char(c));
        find(p, Scope::Window, chord)
    };
    assert_eq!(unplaced('0'), window(ZoomReset));
    assert_eq!(unplaced('2'), None);
}

/// The box's list and quote chords are never a view of the rail.
#[test]
fn in_a_box_ctrl_shift_7_8_and_9_stay_the_boxs() {
    let p = Platform::Other;
    let shifted = M {
        shift: true,
        ..primary_of(p)
    };
    for (digit, typed, format) in [
        (7u8, '&', FormatKey::Ordered),
        (8, '*', FormatKey::Bullet),
        (9, '(', FormatKey::Quote),
    ] {
        let base = char::from(b'0' + digit);
        let pressed = Chord::pressed(true, true, false, true, false, Key::Char(typed));
        let chord = by_digit_key(p, pressed, digit, Some(base));
        assert_eq!(chord, pressed);
        assert_eq!(find(p, Scope::Window, chord), None, "{digit}");
        assert_eq!(
            on_digit_key(p, shifted, typed, digit, base),
            Some(Action::Box(BoxAction::Format(format)))
        );
    }
}
