//! The tour: a small callout that walks through the window one step at a time. It glides to the
//! part each step is about, points at it, and a ring marks that part. It opens by itself once,
//! on the first start, and again from Help > Take the tour or the command palette.
//!
//! Each part of the window that a step is about carries an [`anchor`], which reports where it
//! was laid out. The callout is placed from that, so it follows the part when the window or the
//! layout changes.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::component::{
    button::{Button, ButtonVariants},
    live_region::LiveRegion,
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use timberstat_core::{
    config,
    tween::{Geometry, lerp},
    workspace::WidgetKind,
};

use super::{Shell, keymap, shortcuts::keys_words, widgets::*};

/// How long the callout takes to glide from one part to the next.
const GLIDE: Duration = Duration::from_millis(320);
/// From the ringed part to the callout's edge, in pixels. The pointer fills it.
const GAP: f32 = 14.0;
/// How far the pointer sticks out of the callout.
const POINTER: f32 = 9.0;
/// The callout keeps this far from the window's edges.
const MARGIN: f32 = 10.0;
/// The pointer keeps this far from the callout's corners.
const CORNER: f32 = 22.0;

/// The part of the window a step points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Drives,
    Places,
    Uninstall,
    /// The whole widget area. It stands in for a widget that is not shown.
    Widgets,
    Tree,
    Treemap,
    Workspaces,
    Menus,
}

struct Step {
    target: Target,
    title: &'static str,
    text: &'static str,
    /// Shortcuts to name under the text: what it does, and the command id its key belongs to.
    keys: &'static [(&'static str, &'static str)],
}

const STEPS: &[Step] = &[
    Step {
        target: Target::Drives,
        title: "Start with a scan",
        text: "Click a drive in the toolbar to scan it. To scan certain folders instead, choose File > Scan folders. Scanning only reads your files; it never changes them.",
        keys: &[],
    },
    Step {
        target: Target::Places,
        title: "Come back with Places",
        text: "Places lists the folders you scanned recently and the ones you bookmark. Choose one to scan it again.",
        keys: &[("Open Places", "places")],
    },
    Step {
        target: Target::Tree,
        title: "See what takes up space",
        text: "The folder tree is on the left. The summary and the treemap are on the right, where a bigger tile means more space. Add other charts and lists from View > Widgets.",
        keys: &[],
    },
    Step {
        target: Target::Treemap,
        title: "Zoom in and out of the treemap",
        text: "Point at a folder and scroll up to zoom into it. Scroll down to zoom back out. A double-click on a folder also zooms in. The + and − buttons above the treemap draw more or fewer levels of folders.",
        keys: &[
            ("Zoom out one folder", "go_up"),
            ("Draw more levels", "depth_more"),
            ("Draw fewer levels", "depth_less"),
        ],
    },
    Step {
        target: Target::Workspaces,
        title: "Switch workspaces",
        text: "A workspace is a set of widgets for one job, such as finding duplicates. Switch here in the status bar. Move or resize widgets as you like, then save the result as your own layout.",
        keys: &[],
    },
    #[cfg(windows)]
    Step {
        target: Target::Uninstall,
        title: "Uninstall programs",
        text: "Remove a program here, then look for the files and settings it left behind. You see the list first and choose what goes.",
        keys: &[],
    },
    Step {
        target: Target::Menus,
        title: "Find the tools",
        text: "Duplicates, cleanup tools and settings are in the menus. The command palette finds any of them by name. To see this again, choose Help > Take the tour.",
        keys: &[
            ("Command palette", "command_palette"),
            ("All shortcuts", "show_shortcuts"),
        ],
    },
];

/// The open tour.
pub(super) struct Tour {
    pub(super) step: usize,
    /// Focus of the Next button. It stays there from step to step.
    next: FocusHandle,
    /// The callout. Tab stays inside it.
    callout: FocusHandle,
    motion: Rc<RefCell<Motion>>,
}

/// Where the ring and the callout are, and where they are going.
#[derive(Default)]
struct Motion {
    /// The step's part as last laid out, with the step it belongs to.
    part: Option<(usize, Geometry)>,
    /// The callout's height as last laid out. Its text decides it.
    height: Option<f32>,
    from: Option<Pose>,
    to: Option<Pose>,
    /// The step `to` belongs to.
    step: usize,
    started: Option<Instant>,
}

/// One position of the ring and the callout.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    /// x, y, width and height of the ring.
    ring: Geometry,
    /// x and y of the callout, then x and y of the pointer's middle. The pointer is a square on
    /// its corner, half hidden by the callout, so moving its middle slides it along the edge.
    callout: Geometry,
}

impl Motion {
    /// Heads for `to`. A new step glides there; the same step moved by a resize jumps along.
    fn aim(&mut self, step: usize, to: Pose, still: bool, now: Instant) {
        if self.to == Some(to) && self.step == step {
            return;
        }
        if self.step != step && self.to.is_some() && !still {
            self.from = self.at(now);
            self.started = Some(now);
        }
        self.step = step;
        self.to = Some(to);
    }

    fn progress(&self, now: Instant) -> f64 {
        self.started.map_or(1.0, |started| {
            now.saturating_duration_since(started).as_secs_f64() / GLIDE.as_secs_f64()
        })
    }

    fn at(&self, now: Instant) -> Option<Pose> {
        let to = self.to?;
        let t = self.progress(now);
        Some(match self.from {
            Some(from) if t < 1.0 => Pose {
                ring: lerp(from.ring, to.ring, t),
                callout: lerp(from.callout, to.callout, t),
            },
            _ => to,
        })
    }
}

/// Puts a `width` by `height` callout beside `part` in a window of size `view`: under it when
/// there is room, else over it, else to its right or left. In a tight window it takes the side
/// with the most room and laps over the part's edge. A part that fills the window holds the
/// callout itself, with the pointer tucked away.
fn place(part: Geometry, width: f64, height: f64, view: (f64, f64)) -> Pose {
    let (gap, margin, corner) = (f64::from(GAP), f64::from(MARGIN), f64::from(CORNER));
    let [x, y, w, h] = part;
    let (middle_x, middle_y) = (x + w / 2.0, y + h / 2.0);
    let fit = |at: f64, size: f64, room: f64| at.min(room - margin - size).max(margin);
    let along = |at: f64, start: f64, size: f64| at.min(start + size - corner).max(start + corner);
    let left = fit(middle_x - width / 2.0, width, view.0);
    let top = fit(middle_y - height / 2.0, height, view.1);
    let tip_x = along(middle_x, left, width);
    let tip_y = along(middle_y, top, height);

    let under = fit(y + h + gap, height, view.1);
    let over = fit(y - gap - height, height, view.1);
    let right = fit(x + w + gap, width, view.0);
    let before = fit(x - gap - width, width, view.0);
    // Each side with the share of the callout it has room for.
    let sides = [
        (
            (view.1 - margin - y - h - gap) / height,
            [left, under, tip_x, under],
        ),
        (
            (y - gap - margin) / height,
            [left, over, tip_x, over + height],
        ),
        (
            (view.0 - margin - x - w - gap) / width,
            [right, top, right, tip_y],
        ),
        (
            (x - gap - margin) / width,
            [before, top, before + width, tip_y],
        ),
    ];
    let inside = (0.0, [left, top, left + width / 2.0, top + height / 2.0]);
    let (_, callout) = sides
        .into_iter()
        .find(|(room, _)| *room >= 1.0)
        .unwrap_or_else(|| {
            sides
                .into_iter()
                .filter(|(room, _)| *room >= 0.5)
                .fold(
                    inside,
                    |best, side| if side.0 > best.0 { side } else { best },
                )
        });
    Pose {
        ring: part,
        callout,
    }
}

impl Shell {
    /// Opens the tour at its first step. Showing it counts as seen, however it is closed.
    pub fn start_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.tour.is_none() {
            let saved = config::default_config_path()
                .map_err(|error| error.to_string())
                .and_then(|path| config::store_tour_seen(&path).map_err(|error| error.to_string()));
            if let Err(error) = saved {
                tracing::error!(%error, "the tour was shown but that could not be saved");
            }
            self.tour = Some(Tour {
                step: 0,
                next: cx.focus_handle(),
                callout: cx.focus_handle(),
                motion: Rc::default(),
            });
        }
        // The menu or palette this came from gives focus back as it closes, so wait for that.
        cx.defer_in(window, |shell, window, cx| {
            if let Some(tour) = &shell.tour {
                tour.next.focus(window, cx);
            }
        });
        cx.notify();
    }

    fn end_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tour = None;
        self.key_focus.focus(window, cx);
        cx.notify();
    }

    fn step_tour(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tour) = &mut self.tour else {
            return;
        };
        if forward && tour.step + 1 == STEPS.len() {
            self.end_tour(window, cx);
            return;
        }
        tour.step = if forward {
            tour.step + 1
        } else {
            tour.step.saturating_sub(1)
        };
        // Skip and Back come and go with the steps; Next is always there to hold the keyboard.
        tour.next.focus(window, cx);
        cx.notify();
    }

    fn tour_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(step) = self.tour.as_ref().map(|tour| tour.step) else {
            return false;
        };
        match key {
            "escape" => self.end_tour(window, cx),
            // Past the last step, Right does nothing: only Done closes the tour.
            "right" if step + 1 < STEPS.len() => self.step_tour(true, window, cx),
            "left" => self.step_tour(false, window, cx),
            "right" => {}
            _ => return false,
        }
        true
    }

    /// The part the open step points at. A widget that is hidden leaves the whole widget area.
    fn tour_target(&self) -> Option<Target> {
        let target = STEPS.get(self.tour.as_ref()?.step)?.target;
        let widget = match target {
            Target::Tree => WidgetKind::Tree,
            Target::Treemap => WidgetKind::Treemap,
            _ => return Some(target),
        };
        Some(if self.layout.is_shown(widget) {
            target
        } else {
            Target::Widgets
        })
    }
}

/// Reports where the part it fills was laid out, while the open step is about that part. The
/// caller's element must be `relative` or `absolute`. It draws nothing and takes no input.
pub(super) fn anchor(shell: &Shell, target: Target) -> Option<Canvas<()>> {
    if shell.tour_target()? != target {
        return None;
    }
    let tour = shell.tour.as_ref()?;
    let (step, motion) = (tour.step, tour.motion.clone());
    // Small controls get some air inside the ring; the big panels are ringed on their edge.
    let inset = match target {
        Target::Widgets => px(6.),
        Target::Menus | Target::Tree | Target::Treemap => px(0.),
        Target::Drives | Target::Places | Target::Uninstall | Target::Workspaces => px(-3.),
    };
    Some(
        canvas(
            move |bounds, window, cx| {
                let part = Some((step, geometry(bounds)));
                if motion.borrow().part != part {
                    motion.borrow_mut().part = part;
                    // The callout was laid out before this was known: draw once more.
                    window.defer(cx, |window, _| window.refresh());
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top(inset)
        .right(inset)
        .bottom(inset)
        .left(inset),
    )
}

fn geometry(bounds: Bounds<Pixels>) -> Geometry {
    [
        bounds.origin.x.into(),
        bounds.origin.y.into(),
        bounds.size.width.into(),
        bounds.size.height.into(),
    ]
}

/// The ring and the callout, over everything else in the window.
pub(super) fn overlay(
    shell: &Shell,
    p: Palette,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Option<Div> {
    let tour = shell.tour.as_ref()?;
    let view = window.viewport_size();
    let view = (f64::from(view.width), f64::from(view.height));
    let rem = f64::from(window.rem_size());
    let width = (rem * 25.0).min(view.0 - 2.0 * f64::from(MARGIN));
    let now = Instant::now();
    let pose = {
        let mut motion = tour.motion.borrow_mut();
        // Until the new step's part has been laid out, keep heading for the old one.
        if let Some((step, part)) = motion.part
            && step == tour.step
        {
            let height = motion.height.map_or(rem * 12.0, f64::from);
            let to = place(part, width, height, view);
            motion.aim(step, to, shell.reduced_motion, now);
        }
        if motion.progress(now) < 1.0 {
            window.request_animation_frame();
        }
        motion.at(now)?
    };
    let [ring_x, ring_y, ring_w, ring_h] = pose.ring.map(|value| px(value as f32));
    let [x, y, tip_x, tip_y] = pose.callout.map(|value| px(value as f32));
    let fill = cx.theme().popover;

    let motion = tour.motion.clone();
    let callout = div()
        .id("tour")
        .role(Role::Dialog)
        .aria_label("Tour")
        .track_focus(&tour.callout)
        .focus_trap("tour-trap", &tour.callout)
        .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
            if shell.tour_key(&event.keystroke.key, window, cx) {
                cx.stop_propagation();
            }
        }))
        .occlude()
        .absolute()
        .left(x)
        .top(y)
        .w(px(width as f32))
        .p_4()
        .rounded(p.radius)
        .border_1()
        .border_color(p.focus)
        .bg(fill)
        .shadow_lg()
        // Under the text: the pointer's fill covers the callout's edge, so the two are one shape.
        .child(
            canvas(
                move |bounds, window, cx| {
                    let height = Some(f32::from(bounds.size.height) + 2.0);
                    if motion.borrow().height != height {
                        motion.borrow_mut().height = height;
                        window.defer(cx, |window, _| window.refresh());
                    }
                },
                move |_, (), window, _| {
                    if let Some(path) = diamond(tip_x, tip_y, POINTER - 1.5) {
                        window.paint_path(path, fill);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(content(shell, tour, p, cx));

    Some(
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .left(ring_x)
                    .top(ring_y)
                    .w(ring_w)
                    .h(ring_h)
                    .border_2()
                    .border_color(p.focus)
                    .rounded(p.radius),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, _| {
                        if let Some(path) = diamond(tip_x, tip_y, POINTER) {
                            window.paint_path(path, p.focus);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(callout),
    )
}

/// A square standing on its corner, `reach` from its middle to each corner.
fn diamond(x: Pixels, y: Pixels, reach: f32) -> Option<Path> {
    let reach = px(reach);
    let mut path = PathBuilder::fill();
    path.move_to(point(x, y - reach));
    path.line_to(point(x + reach, y));
    path.line_to(point(x, y + reach));
    path.line_to(point(x - reach, y));
    path.close();
    path.build().ok()
}

/// The step's title, text and shortcuts, and the buttons.
fn content(shell: &Shell, tour: &Tour, p: Palette, cx: &mut Context<Shell>) -> Div {
    let at = tour.step.min(STEPS.len() - 1);
    let step = &STEPS[at];
    let last = at + 1 == STEPS.len();
    let count = format!("Step {} of {}", at + 1, STEPS.len());
    let keys = key_lines(step, &shell.shortcuts.overrides);
    let spoken = std::iter::once(format!("{count}. {}. {}", step.title, step.text))
        .chain(keys.iter().map(|(what, keys)| format!("{what}: {keys}.")))
        .collect::<Vec<_>>()
        .join(" ");

    let mut body = div()
        .v_flex()
        .gap_3()
        .child(
            LiveRegion::new("tour-spoken", spoken)
                .absolute()
                .size_0()
                .overflow_hidden(),
        )
        .child(
            div()
                .v_flex()
                .gap_1()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(step.title))
                .child(div().text_sm().child(step.text)),
        );
    if !keys.is_empty() {
        body = body.child(
            div()
                .v_flex()
                .gap_1()
                .children(keys.into_iter().map(|(what, keys)| {
                    div()
                        .h_flex()
                        .justify_between()
                        .text_sm()
                        .child(div().text_color(p.muted_foreground).child(what))
                        .child(keys)
                })),
        );
    }
    let skip = Button::new("tour-skip")
        .ghost()
        .small()
        .label("Skip tour")
        .on_click(cx.listener(|shell, _, window, cx| shell.end_tour(window, cx)));
    let back = Button::new("tour-back")
        .outline()
        .small()
        .label("Back")
        .on_click(cx.listener(|shell, _, window, cx| shell.step_tour(false, window, cx)));
    let next = Button::new("tour-next")
        .primary()
        .small()
        .label(if last { "Done" } else { "Next" })
        .track_focus(&tour.next)
        .on_click(cx.listener(|shell, _, window, cx| shell.step_tour(true, window, cx)));
    body.child(
        div()
            .h_flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(count),
            )
            .when(!last, |row| row.child(skip))
            .when(at > 0, |row| row.child(back))
            .child(next),
    )
}

/// The step's shortcuts with the keys they have now. A command without a key is left out.
fn key_lines(
    step: &Step,
    overrides: &std::collections::BTreeMap<String, String>,
) -> Vec<(&'static str, String)> {
    let commands = keymap::commands();
    step.keys
        .iter()
        .filter_map(|(what, id)| {
            let command = commands.iter().find(|command| command.id == *id)?;
            let keys = keymap::keys_for(overrides, command);
            (!keys.is_empty()).then(|| (*what, keys_words(keys)))
        })
        .collect()
}

#[cfg(test)]
#[path = "tour_tests.rs"]
mod tests;
