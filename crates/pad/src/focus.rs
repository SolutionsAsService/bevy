//! Menu focus. Every node marked `PadFocusable` that is shown can be reached with the D-pad or the left stick, by where it stands on
//! the screen. The confirm button sets its `Interaction` to `Pressed` for one frame, which is what a click does.
// Bevy 0.20 marks `Interaction` as on its way out; it is still what a button built on it listens to.
#![allow(deprecated)]
use bevy::input::gamepad::GamepadButton;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;

use crate::PadState;

const REPEAT_FIRST: f32 = 0.4;
const REPEAT_NEXT: f32 = 0.12;
const STICK_STEP: f32 = 0.5;
const HIGHLIGHT: Color = Color::srgb(1.0, 0.85, 0.3);

#[derive(Component, Default)]
pub struct PadFocusable;

/// Set `open` while a screen is up that the pad should step through.
#[derive(Resource, Default)]
pub struct PadMenu {
    pub open: bool,
}

#[derive(Resource, Default)]
pub struct PadFocus {
    pub current: Option<Entity>,
    /// Where the focus last stood, so a rebuilt screen is entered near the same place.
    at: Vec2,
    pressed: Option<Entity>,
    marked: Option<(Entity, Option<Outline>)>,
    direction: IVec2,
    wait: f32,
}

/// The next of `places` from `from` towards `direction` (screen space, y down). Straight ahead beats sideways.
pub fn next_in(direction: Vec2, from: Vec2, places: &[Vec2]) -> Option<usize> {
    places
        .iter()
        .enumerate()
        .filter_map(|(i, &p)| {
            let d = p - from;
            let along = d.dot(direction);
            (along > 0.5).then(|| (i, along + 2.0 * (d - direction * along).length()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn direction_of(pad: &PadState) -> IVec2 {
    let axis = |minus, plus| i32::from(pad.held(plus)) - i32::from(pad.held(minus));
    let dpad = IVec2::new(axis(GamepadButton::DPadLeft, GamepadButton::DPadRight), axis(GamepadButton::DPadUp, GamepadButton::DPadDown));
    let stick = Vec2::new(pad.left.x, -pad.left.y);
    let mut out = if dpad != IVec2::ZERO {
        dpad
    } else if stick.length() > STICK_STEP {
        if stick.x.abs() > stick.y.abs() { IVec2::new(stick.x.signum() as i32, 0) } else { IVec2::new(0, stick.y.signum() as i32) }
    } else {
        IVec2::ZERO
    };
    if out.x != 0 {
        out.y = 0;
    }
    out
}

type Shown<'a> = (Entity, &'a ComputedNode, &'a UiGlobalTransform, Option<&'a InheritedVisibility>);

pub(crate) fn drive_focus(
    time: Option<Res<Time>>,
    pad: Res<PadState>,
    menu: Res<PadMenu>,
    mut focus: ResMut<PadFocus>,
    nodes: Query<Shown, With<PadFocusable>>,
    mut interactions: Query<&mut Interaction>,
    outlines: Query<Option<&Outline>>,
    parents: Query<&ChildOf>,
    mut scrolls: Query<(&mut ScrollPosition, &ComputedNode, &UiGlobalTransform)>,
    mut commands: Commands,
) {
    if let Some(entity) = focus.pressed.take() {
        if let Ok(mut interaction) = interactions.get_mut(entity) {
            interaction.set_if_neq(Interaction::None);
        }
    }
    let mut shown: Vec<(Entity, Vec2)> = Vec::new();
    if menu.open && pad.active {
        shown = nodes
            .iter()
            .filter(|(_, node, _, visible)| node.size.x > 0.0 && node.size.y > 0.0 && visible.is_none_or(|v| v.get()))
            .map(|(e, _, at, _)| (e, at.translation))
            .collect();
        shown.sort_by(|a, b| a.1.y.total_cmp(&b.1.y).then(a.1.x.total_cmp(&b.1.x)));
    }
    let mut current = focus.current.filter(|e| shown.iter().any(|s| s.0 == *e));
    if current.is_none() {
        let at = focus.at;
        current = shown.iter().min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at))).map(|s| s.0);
    }
    let direction = direction_of(&pad);
    let step = if direction != focus.direction {
        focus.wait = REPEAT_FIRST;
        direction != IVec2::ZERO
    } else if direction != IVec2::ZERO {
        focus.wait -= time.map_or(0.0, |t| t.delta_secs());
        let again = focus.wait <= 0.0;
        if again {
            focus.wait = REPEAT_NEXT;
        }
        again
    } else {
        false
    };
    focus.direction = direction;
    if let (true, Some(from)) = (step, current) {
        let places: Vec<Vec2> = shown.iter().map(|s| s.1).collect();
        let here = shown.iter().find(|s| s.0 == from).map_or(focus.at, |s| s.1);
        if let Some(next) = next_in(direction.as_vec2(), here, &places) {
            current = Some(shown[next].0);
        }
    }
    focus.current = current;
    if let Some(&(_, at)) = shown.iter().find(|s| Some(s.0) == current) {
        focus.at = at;
    }

    // the mark around the focused node; whatever outline it had comes back afterwards
    let moved = focus.marked.as_ref().map(|m| m.0) != current;
    if moved {
        if let Some((entity, old)) = focus.marked.take() {
            if let Ok(mut node) = commands.get_entity(entity) {
                match old {
                    Some(old) => node.insert(old),
                    None => node.remove::<Outline>(),
                };
            }
        }
        if let Some(entity) = current {
            focus.marked = Some((entity, outlines.get(entity).ok().flatten().cloned()));
            commands.entity(entity).insert(Outline::new(Val::Px(3.0), Val::Px(2.0), HIGHLIGHT));
        }
    }

    let Some(entity) = current else { return };
    // once per move: the nodes only show their new places after the next layout
    if moved {
        scroll_to(entity, &nodes, &parents, &mut scrolls);
    }
    if pad.just_pressed(GamepadButton::South) {
        if let Ok(mut interaction) = interactions.get_mut(entity) {
            *interaction = Interaction::Pressed;
            focus.pressed = Some(entity);
        }
    }
}

/// Moves the nearest scrolled box above `entity` until the whole of it shows.
fn scroll_to(entity: Entity, nodes: &Query<Shown, With<PadFocusable>>, parents: &Query<&ChildOf>, scrolls: &mut Query<(&mut ScrollPosition, &ComputedNode, &UiGlobalTransform)>) {
    let Ok((_, node, at, _)) = nodes.get(entity) else { return };
    let (low, high) = (at.translation.y - node.size.y / 2.0, at.translation.y + node.size.y / 2.0);
    let scale = node.inverse_scale_factor;
    for parent in parents.iter_ancestors(entity) {
        let Ok((mut scroll, frame, place)) = scrolls.get_mut(parent) else { continue };
        let (top, bottom) = (place.translation.y - frame.size.y / 2.0, place.translation.y + frame.size.y / 2.0);
        let over = if low < top { low - top } else if high > bottom { high - bottom } else { 0.0 };
        // half a pixel of rounding is not worth a layout pass
        if over.abs() > 0.5 {
            scroll.y = (scroll.y + over * scale).max(0.0);
        }
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn button(app: &mut App, x: f32, y: f32) -> Entity {
        let node = ComputedNode { size: Vec2::new(80.0, 20.0), inverse_scale_factor: 1.0, ..default() };
        app.world_mut().spawn((PadFocusable, Interaction::None, node, UiGlobalTransform::from_translation(Vec2::new(x, y)))).id()
    }

    #[test]
    fn straight_ahead_beats_sideways() {
        let places = [Vec2::new(0.0, 50.0), Vec2::new(60.0, 40.0), Vec2::new(0.0, -50.0)];
        assert_eq!(next_in(Vec2::Y, Vec2::ZERO, &places), Some(0));
        assert_eq!(next_in(Vec2::X, Vec2::ZERO, &places), Some(1));
        assert_eq!(next_in(Vec2::NEG_X, Vec2::ZERO, &places), None);
    }

    #[test]
    fn a_made_up_pad_steps_through_a_menu_and_presses_a_button() {
        let mut app = testing::app();
        let pad = testing::connect(&mut app);
        let first = button(&mut app, 100.0, 100.0);
        let second = button(&mut app, 100.0, 140.0);
        app.world_mut().resource_mut::<PadMenu>().open = true;
        testing::tap(&mut app, pad, GamepadButton::DPadDown);
        // the first touch wakes the pad, enters the menu at the top and takes its step
        assert_eq!(app.world().resource::<PadFocus>().current, Some(second));
        assert!(app.world().get::<Outline>(second).is_some());
        testing::tap(&mut app, pad, GamepadButton::DPadUp);
        assert_eq!(app.world().resource::<PadFocus>().current, Some(first));
        assert!(app.world().get::<Outline>(second).is_none());
        testing::press(&mut app, pad, GamepadButton::South);
        app.update();
        assert_eq!(*app.world().get::<Interaction>(first).unwrap(), Interaction::Pressed);
        app.update();
        assert_eq!(*app.world().get::<Interaction>(first).unwrap(), Interaction::None);
        app.world_mut().resource_mut::<PadMenu>().open = false;
        app.update();
        assert!(app.world().get::<Outline>(first).is_none());
    }

    #[test]
    fn a_scrolled_list_follows_the_focus() {
        let mut app = testing::app();
        let pad = testing::connect(&mut app);
        let frame = ComputedNode { size: Vec2::new(100.0, 50.0), inverse_scale_factor: 1.0, ..default() };
        let list = app.world_mut().spawn((ScrollPosition::default(), frame, UiGlobalTransform::from_translation(Vec2::new(100.0, 110.0)))).id();
        let first = button(&mut app, 100.0, 100.0);
        let below = button(&mut app, 100.0, 200.0);
        app.world_mut().entity_mut(first).insert(ChildOf(list));
        app.world_mut().entity_mut(below).insert(ChildOf(list));
        app.world_mut().resource_mut::<PadMenu>().open = true;
        testing::tap(&mut app, pad, GamepadButton::DPadDown);
        assert_eq!(app.world().get::<ScrollPosition>(list).unwrap().y, 75.0);
    }
}
