use std::collections::{BTreeMap, HashSet};

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};

use super::super::render_tests::{new_shell, open, press, settle, with_window};
use std::time::Instant;

use super::{CORNER, GLIDE, MARGIN, Motion, STEPS, Shell, key_lines, place};
use crate::shell::keymap;

fn started(cx: &mut TestAppContext) -> (Entity<Shell>, AnyWindowHandle) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    settle(cx, window);
    with_window(cx, window, &shell, |s, w, cx| s.start_tour(w, cx));
    (shell, window)
}

fn step(cx: &TestAppContext, shell: &Entity<Shell>) -> Option<usize> {
    cx.read(|cx| shell.read(cx).tour.as_ref().map(|tour| tour.step))
}

#[gpui_kit::test]
fn enter_goes_one_step_at_a_time_and_ends_the_tour(cx: &mut TestAppContext) {
    let (shell, window) = started(cx);
    for at in 0..STEPS.len() {
        assert_eq!(step(cx, &shell), Some(at));
        press(cx, window, "enter");
    }
    assert_eq!(step(cx, &shell), None);
}

#[gpui_kit::test]
fn arrows_go_back_and_forward_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let (shell, window) = started(cx);
    press(cx, window, "left");
    assert_eq!(step(cx, &shell), Some(0));
    press(cx, window, "right");
    press(cx, window, "right");
    press(cx, window, "left");
    assert_eq!(step(cx, &shell), Some(1));
    for _ in 0..STEPS.len() {
        press(cx, window, "right");
    }
    assert_eq!(step(cx, &shell), Some(STEPS.len() - 1));
}

#[gpui_kit::test]
fn escape_skips_from_every_step_and_the_tour_can_start_again(cx: &mut TestAppContext) {
    let (shell, window) = started(cx);
    for at in 0..STEPS.len() {
        for _ in 0..at {
            press(cx, window, "right");
        }
        assert_eq!(step(cx, &shell), Some(at));
        press(cx, window, "escape");
        assert_eq!(step(cx, &shell), None);
        with_window(cx, window, &shell, |s, w, cx| s.start_tour(w, cx));
        assert_eq!(step(cx, &shell), Some(0));
    }
}

#[gpui_kit::test]
fn starting_again_while_open_keeps_the_step(cx: &mut TestAppContext) {
    let (shell, window) = started(cx);
    press(cx, window, "right");
    with_window(cx, window, &shell, |s, w, cx| s.start_tour(w, cx));
    assert_eq!(step(cx, &shell), Some(1));
    press(cx, window, "escape");
}

#[test]
fn every_step_points_somewhere_else_and_names_real_shortcuts() {
    let targets: HashSet<_> = STEPS
        .iter()
        .map(|step| format!("{:?}", step.target))
        .collect();
    assert_eq!(targets.len(), STEPS.len());
    let commands = keymap::commands();
    for step in STEPS {
        for (_, id) in step.keys {
            assert!(commands.iter().any(|command| command.id == *id), "{id}");
        }
    }
}

#[test]
fn shortcut_lines_follow_the_users_keys() {
    let places = &STEPS[1];
    assert_eq!(
        key_lines(places, &BTreeMap::new()),
        [("Open Places", "Ctrl+B".to_string())]
    );
    let changed = BTreeMap::from([("places".to_string(), "ctrl-p".to_string())]);
    assert_eq!(key_lines(places, &changed)[0].1, "Ctrl+P");
    let removed = BTreeMap::from([("places".to_string(), String::new())]);
    assert!(key_lines(places, &removed).is_empty());
}

#[gpui_kit::test]
fn the_callout_follows_every_step(cx: &mut TestAppContext) {
    let (shell, window) = started(cx);
    let mut seen = Vec::new();
    for at in 0..STEPS.len() {
        settle(cx, window);
        cx.read(|cx| {
            let tour = shell.read(cx).tour.as_ref().unwrap();
            let motion = tour.motion.borrow();
            assert_eq!(motion.step, at, "the callout heads for step {at}");
            seen.push(motion.to.unwrap().callout.map(|value| value as i64));
        });
        press(cx, window, "right");
    }
    seen.dedup();
    assert_eq!(seen.len(), STEPS.len(), "each step has its own place");
}

/// The step rings the toolbar button, and that button opens the uninstaller.
#[cfg(windows)]
#[gpui_kit::test]
fn the_uninstall_step_rings_the_button_that_opens_it(cx: &mut TestAppContext) {
    use super::Target;
    use gpui_kit::{
        AppContext as _, InputEvent, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, point,
        px,
    };
    let (shell, window) = started(cx);
    let at = STEPS
        .iter()
        .position(|step| step.target == Target::Uninstall)
        .unwrap();
    for _ in 0..at {
        press(cx, window, "right");
    }
    let [x, y, w, h] = cx.read(|cx| {
        let tour = shell.read(cx).tour.as_ref().unwrap();
        tour.motion.borrow().part.unwrap().1
    });
    press(cx, window, "escape");
    let position = point(px((x + w / 2.0) as f32), px((y + h / 2.0) as f32));
    cx.update_window(window, |_, window, cx| {
        for event in [
            MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
        ] {
            window.dispatch_event(event, cx);
        }
    })
    .unwrap();
    cx.read(|cx| {
        assert!(shell.read(cx).tools.is_open());
        assert!(
            shell.read(cx).is_busy(),
            "the button is off while it is open"
        );
    });
    with_window(cx, window, &shell, |s, _, cx| s.close_tool(cx));
}

const VIEW: (f64, f64) = (1400.0, 900.0);

#[test]
fn the_callout_sits_beside_its_part_and_points_at_it() {
    // A toolbar control: below, with the pointer on the callout's top edge.
    let [x, y, tip_x, tip_y] = place([600.0, 40.0, 60.0, 24.0], 400.0, 180.0, VIEW).callout;
    assert!(y > 64.0);
    assert_eq!((tip_x, tip_y), (630.0, y));
    assert!(x < tip_x && tip_x < x + 400.0);
    // The status bar: above, with the pointer on the bottom edge.
    let [_, y, _, tip_y] = place([1200.0, 870.0, 100.0, 24.0], 400.0, 180.0, VIEW).callout;
    assert!(y + 180.0 < 870.0);
    assert_eq!(tip_y, y + 180.0);
    // A tall panel on the left: to its right.
    let [x, _, tip_x, _] = place([10.0, 90.0, 540.0, 760.0], 400.0, 180.0, VIEW).callout;
    assert!(x > 550.0);
    assert_eq!(tip_x, x);
    // And on the right: to its left.
    let [x, _, tip_x, _] = place([700.0, 90.0, 690.0, 760.0], 400.0, 180.0, VIEW).callout;
    assert!(x + 400.0 < 700.0);
    assert_eq!(tip_x, x + 400.0);
}

#[test]
fn a_tight_window_laps_over_the_part_and_a_full_one_holds_the_callout() {
    // Too little room on every side: the left has the most, and the pointer still shows.
    let [x, _, tip_x, _] =
        place([310.0, 210.0, 435.0, 265.0], 340.0, 235.0, (760.0, 520.0)).callout;
    assert_eq!(x, f64::from(MARGIN));
    assert_eq!(tip_x, x + 340.0);
    // The whole window: the pointer hides behind the middle of the callout.
    let [x, y, tip_x, tip_y] = place([5.0, 60.0, 1390.0, 800.0], 400.0, 180.0, VIEW).callout;
    assert_eq!((tip_x, tip_y), (x + 200.0, y + 90.0));
}

#[test]
fn the_callout_stays_in_the_window() {
    let (margin, corner) = (f64::from(MARGIN), f64::from(CORNER));
    for view in [VIEW, (640.0, 420.0)] {
        for part in [
            [0.0, 0.0, 30.0, 20.0],
            [view.0 - 30.0, view.1 - 20.0, 30.0, 20.0],
            [5.0, 60.0, view.0 - 10.0, view.1 - 80.0],
        ] {
            let [x, y, tip_x, _] = place(part, 400.0, 180.0, view).callout;
            assert!(
                x >= margin && x + 400.0 <= view.0 - margin,
                "{part:?} {view:?}"
            );
            assert!(
                y >= margin && y + 180.0 <= view.1 - margin,
                "{part:?} {view:?}"
            );
            assert!(tip_x >= x + corner - 0.01 || tip_x == x);
        }
    }
}

#[test]
fn a_new_step_glides_and_reduced_motion_jumps() {
    let first = place([600.0, 40.0, 60.0, 24.0], 400.0, 180.0, VIEW);
    let second = place([1200.0, 870.0, 100.0, 24.0], 400.0, 180.0, VIEW);
    let now = Instant::now();
    for still in [false, true] {
        let mut motion = Motion::default();
        motion.aim(0, first, still, now);
        assert_eq!(motion.at(now), Some(first), "it opens in place");
        motion.aim(1, second, still, now);
        let start = motion.at(now).unwrap();
        assert_eq!(start, if still { second } else { first });
        let half = motion.at(now + GLIDE / 2).unwrap().callout[0];
        if !still {
            assert!(half > first.callout[0] && half < second.callout[0]);
        }
        assert_eq!(motion.at(now + GLIDE), Some(second));
    }
}
