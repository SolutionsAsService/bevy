//! Playing the match with a controller. It adds no path of its own to the simulation: sticks and buttons become the same `Intent`s the
//! mouse and keyboard make, and `apply_intents` turns those into orders, so lockstep sees nothing new. Menus are stepped through by
//! `pad_kit`; the few screens that open on a key get that key pressed.
use std::collections::BTreeSet;

use bevy::input::gamepad::GamepadButton as Pad;
use bevy::prelude::*;
use pad_kit::{Context, Latch, PadFocusable, PadMenu, PadPlugin, PadState, PadSystems, Table};

use super::controls::{self, Aimed, Controls, Facts, Intent, KeyAction, Selection};
use super::fx_view::Projector;
use super::hud::{ChatButton, FillButton, ModeButton, PickButton, RemoveBotButton, StartButton};
use super::match_view::{Intents, Sight};
use super::panels::{Click, PanelState};
use super::pick3d::SceneCamera;
use super::plugin::AppState;
use super::seam::{Order, ORDER_MOVE};

/// Cells from the hero that the right stick reaches when it is all the way over.
const AIM_RANGE: f32 = 9.0;
/// Cells ahead of the hero that a walk order is given for.
const WALK_AHEAD: f32 = 4.0;
/// Sim ticks between walk orders while the stick holds its direction.
const WALK_EVERY: u32 = 4;
/// Sim ticks the stick waits after a cast or an attack, so that walking does not undo it.
const WALK_PAUSE: u32 = 8;
/// A hostile this near the aimed point is taken as the target.
const SNAP: f32 = 3.0;
const PAN_CELLS_PER_S: f32 = 20.0;
const RETICLE_PX: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    ToggleHud,
    Back,
    Shop,
    ControlsPage,
    Scoreboard,
    Cancel,
    Order,
    AttackMove,
    Stop,
    Hold,
    Centre,
    SelectHero,
    Cast(char),
    Skill(char),
    Item(u8),
}

pub static TABLE: Table<Act> = Table {
    shift: Some(Pad::LeftTrigger),
    contexts: &[
        // while an ability is being aimed
        Context { name: "aiming", own: false, plain: &[(Pad::East, Act::Cancel)], shifted: &[(Pad::East, Act::Cancel)] },
        // A and the D-pad are the menu focus itself
        Context { name: "menu", own: true, plain: &[(Pad::East, Act::Back), (Pad::Start, Act::Back), (Pad::Select, Act::ToggleHud)], shifted: &[] },
        Context {
            name: "match",
            own: true,
            plain: &[
                (Pad::South, Act::Order),
                (Pad::East, Act::Stop),
                (Pad::West, Act::Cast('q')),
                (Pad::North, Act::Cast('w')),
                (Pad::RightTrigger, Act::Cast('e')),
                (Pad::RightTrigger2, Act::Cast('r')),
                (Pad::LeftTrigger2, Act::AttackMove),
                (Pad::DPadUp, Act::Item(0)),
                (Pad::DPadRight, Act::Item(1)),
                (Pad::DPadDown, Act::Item(2)),
                (Pad::DPadLeft, Act::Item(3)),
                (Pad::Select, Act::ToggleHud),
                (Pad::Start, Act::Shop),
                (Pad::LeftThumb, Act::SelectHero),
                (Pad::RightThumb, Act::Centre),
            ],
            shifted: &[
                (Pad::West, Act::Skill('q')),
                (Pad::North, Act::Skill('w')),
                (Pad::RightTrigger, Act::Skill('e')),
                (Pad::RightTrigger2, Act::Skill('r')),
                (Pad::South, Act::Hold),
                (Pad::East, Act::Scoreboard),
                (Pad::DPadUp, Act::Item(4)),
                (Pad::DPadDown, Act::Item(5)),
                (Pad::DPadLeft, Act::Cast('d')),
                (Pad::DPadRight, Act::Cast('f')),
                (Pad::Start, Act::ControlsPage),
            ],
        },
    ],
};

/// What the buttons said this frame, and what the sticks are in the middle of.
#[derive(Resource, Default)]
pub struct PadPlay {
    latch: Latch<Act>,
    started: Vec<Act>,
    ended: Vec<Act>,
    /// The player asked to step through the on-screen buttons during a match.
    hud: bool,
    /// Keys this module put down, to be let up again.
    keys: Vec<KeyCode>,
    hero: HeroPad,
}

#[derive(Default)]
pub struct HeroPad {
    holding: Option<Act>,
    walking: bool,
    walk_at: u32,
    paused_until: u32,
    direction: Vec2,
}

#[derive(Component)]
struct Reticle;

pub struct PadViewPlugin;

impl Plugin for PadViewPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<PadPlugin>() {
            app.add_plugins(PadPlugin);
        }
        app.init_resource::<PadPlay>()
            .add_systems(PreUpdate, read_buttons.after(PadSystems::Read).before(PadSystems::Focus))
            .add_systems(Update, (mark_focusable, draw_reticle));
    }
}

type Buttons = Or<(Added<Click>, Added<FillButton>, Added<StartButton>, Added<ModeButton>, Added<PickButton>, Added<RemoveBotButton>, Added<ChatButton>)>;

pub(super) fn mark_focusable(mut commands: Commands, buttons: Query<Entity, Buttons>) {
    for entity in &buttons {
        commands.entity(entity).insert(PadFocusable);
    }
}

fn read_buttons(
    pad: Res<PadState>,
    state: Option<Res<State<AppState>>>,
    mut panels: Option<ResMut<PanelState>>,
    controls: Option<Res<Controls>>,
    mut play: ResMut<PadPlay>,
    mut menu: ResMut<PadMenu>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    let play = &mut *play;
    let scoreboard = play.latch.holding(Act::Scoreboard);
    play.keys.retain(|&key| {
        let keep = key == KeyCode::Tab && scoreboard;
        if !keep {
            keys.release(key);
        }
        keep
    });
    let in_match = state.is_some_and(|s| *s.get() == AppState::Match);
    play.hud &= in_match && pad.active;
    let typing = panels.as_ref().is_some_and(|p| p.typing());
    // a text field needs a keyboard to fill, but the pad must be able to leave it
    menu.open = typing || !in_match || play.hud || panels.as_ref().is_some_and(|p| p.any_open());
    let aiming = play.hero.holding.is_some() || controls.is_some_and(|c| c.armed.is_some());
    let holds = |name: &str| match name {
        "aiming" => aiming,
        "menu" => menu.open,
        _ => in_match,
    };
    let (started, ended) = play.latch.update(&TABLE, holds, &pad);
    for act in &started {
        let key = match act {
            Act::Back => KeyCode::Escape,
            Act::Shop => KeyCode::F4,
            Act::ControlsPage => KeyCode::Slash,
            Act::Scoreboard => KeyCode::Tab,
            Act::ToggleHud => {
                play.hud = !menu.open;
                continue;
            }
            _ => continue,
        };
        if act == &Act::Back {
            play.hud = false;
            // the text field listens to typed keys only, so it is closed directly
            if let Some(panels) = panels.as_mut().filter(|p| p.typing()) {
                panels.focus = None;
                continue;
            }
        }
        if !keys.pressed(key) {
            keys.press(key);
            play.keys.push(key);
        }
    }
    play.started = started;
    play.ended = ended;
}

/// Runs where the mouse and keyboard are read, on the same facts they use.
pub(super) fn pad_orders(
    pad: Res<PadState>,
    menu: Res<PadMenu>,
    time: Res<Time>,
    sight: Sight,
    mut play: ResMut<PadPlay>,
    mut camera: ResMut<SceneCamera>,
    mut controls: ResMut<Controls>,
    mut selection: ResMut<Selection>,
    mut intents: ResMut<Intents>,
) {
    let play = &mut *play;
    let facts = sight.facts();
    let (left, right) = if menu.open || !pad.active { (Vec2::ZERO, Vec2::ZERO) } else { (on_map(pad.left), on_map(pad.right)) };
    if !pad.active || menu.open {
        if play.hero.holding.take().is_some() {
            controls.cancel();
        }
    }
    let Some(here) = hero_at(&facts) else {
        play.hero = HeroPad::default();
        if left != Vec2::ZERO {
            camera.centre += left * PAN_CELLS_PER_S * time.delta_secs();
        }
        return;
    };
    drive(&mut play.hero, &play.started, &play.ended, left, right, &facts, &mut controls, &mut selection, &mut intents.0);
    if play.hero.walking {
        let at = Vec2::new(here.0, here.1);
        if camera.centre != at {
            camera.centre = at;
        }
    }
}

/// Stick up is towards the top of the map.
fn on_map(stick: Vec2) -> Vec2 {
    Vec2::new(stick.x, -stick.y)
}

fn hero_at(facts: &Facts) -> Option<(f32, f32)> {
    let hero = facts.hero().filter(|h| h.alive)?;
    facts.unit(hero.unit).map(|u| (u.x, u.y))
}

/// Where the sticks point: the right stick if it is pushed, else a little way along the left one, else the hero's own feet; a hostile
/// close to that point is taken as the target.
fn aim(facts: &Facts, hero: u32, here: Vec2, left: Vec2, right: Vec2) -> Aimed {
    let point = if right != Vec2::ZERO { here + right * AIM_RANGE } else { here + left * WALK_AHEAD };
    let off = |x: f32, y: f32| Vec2::new(x, y).distance(point);
    let target = facts.seen.iter().filter(|u| u.hostile && u.id != hero && off(u.x, u.y) <= SNAP).min_by(|a, b| off(a.x, a.y).total_cmp(&off(b.x, b.y)));
    match target {
        Some(u) => Aimed { x: u.x, y: u.y, unit: Some(u.id) },
        None => Aimed { x: point.x, y: point.y, unit: None },
    }
}

fn drive(
    pad: &mut HeroPad,
    started: &[Act],
    ended: &[Act],
    left: Vec2,
    right: Vec2,
    facts: &Facts,
    controls: &mut Controls,
    selection: &mut Selection,
    out: &mut Vec<Intent>,
) {
    let Some(hud) = facts.hero() else { return };
    let Some(here) = hero_at(facts).map(|(x, y)| Vec2::new(x, y)) else { return };
    let hero = hud.unit;
    let at = aim(facts, hero, here, left, right);
    let slot_of = |letter: char| hud.abilities.iter().find(|a| a.key.to_ascii_lowercase() == letter).map(|a| a.slot);
    if !started.is_empty() && selection.0.len() != 1 {
        selection.0 = BTreeSet::from([hero]);
    }
    for &act in started {
        // the screens and the menu are dealt with where the buttons are read
        if matches!(act, Act::ToggleHud | Act::Back | Act::Shop | Act::ControlsPage | Act::Scoreboard) {
            continue;
        }
        if matches!(act, Act::Cast(_) | Act::Item(_) | Act::Order | Act::AttackMove | Act::Stop | Act::Hold) {
            pad.paused_until = facts.tick + WALK_PAUSE;
            pad.walking = false;
            selection.0 = BTreeSet::from([hero]);
        }
        let key = |action, controls: &mut Controls, selection: &mut Selection, out: &mut Vec<Intent>| controls.press(action, KeyCode::F24, facts, selection, Some(at), out);
        match act {
            Act::Cast(letter) => {
                let Some(slot) = slot_of(letter) else { continue };
                key(KeyAction::Cast(slot), controls, selection, out);
                if controls.armed.is_some_and(|a| !a.item && a.slot == slot) {
                    pad.holding = Some(act);
                }
            }
            Act::Item(slot) => {
                key(KeyAction::Item(slot), controls, selection, out);
                if controls.armed.is_some_and(|a| a.item && a.slot == slot) {
                    pad.holding = Some(act);
                }
            }
            Act::Skill(letter) => {
                let Some(slot) = slot_of(letter) else { continue };
                controls::skill_up(facts, selection, slot, out);
            }
            Act::Order => controls.right_click(facts, selection, at, false, out),
            Act::AttackMove => {
                controls.cancel();
                controls.ground_order(facts, selection, at, true, false, out);
            }
            Act::Stop => key(KeyAction::Stop, controls, selection, out),
            Act::Hold => key(KeyAction::Hold, controls, selection, out),
            Act::Centre => key(KeyAction::Centre, controls, selection, out),
            Act::SelectHero => key(KeyAction::SelectHero, controls, selection, out),
            Act::Cancel => {
                controls.cancel();
                pad.holding = None;
            }
            Act::ToggleHud | Act::Back | Act::Shop | Act::ControlsPage | Act::Scoreboard => {}
        }
    }
    // the ability goes off where the sticks point when its button comes up
    if pad.holding.is_some_and(|act| ended.contains(&act)) {
        pad.holding = None;
        pad.paused_until = facts.tick + WALK_PAUSE;
        if controls.armed.is_some() {
            controls.left_click(facts, selection, at, false, |_| true, out);
            if controls.armed.is_some() {
                controls.cancel();
            }
        }
    }
    walk(pad, left, here, hero, facts, controls, selection, out);
}

fn walk(pad: &mut HeroPad, left: Vec2, here: Vec2, hero: u32, facts: &Facts, controls: &mut Controls, selection: &mut Selection, out: &mut Vec<Intent>) {
    if left == Vec2::ZERO {
        if std::mem::take(&mut pad.walking) {
            out.push(Intent::Give(Order::new(facts.seat, hero, ORDER_MOVE, controls::fixed(here.x), controls::fixed(here.y))));
        }
        return;
    }
    if facts.tick < pad.paused_until || controls.has_pending() {
        return;
    }
    let direction = left.normalize();
    let turned = direction.dot(pad.direction) < 0.9;
    let due = facts.tick >= pad.walk_at;
    // a turn is obeyed at once, though never twice in one tick
    if pad.walking && !due && !(turned && facts.tick + WALK_EVERY > pad.walk_at) {
        return;
    }
    selection.0 = BTreeSet::from([hero]);
    let to = here + direction * WALK_AHEAD * left.length();
    out.push(Intent::Walk { unit: hero, x: to.x, y: to.y });
    pad.walking = true;
    pad.direction = direction;
    pad.walk_at = facts.tick + WALK_EVERY;
}

fn draw_reticle(
    mut commands: Commands,
    pad: Res<PadState>,
    menu: Res<PadMenu>,
    play: Res<PadPlay>,
    sight: Option<Sight>,
    projector: Projector,
    mut reticles: Query<&mut Node, With<Reticle>>,
) {
    let point = sight
        .filter(|_| pad.active && !menu.open && (pad.right != Vec2::ZERO || play.hero.holding.is_some()))
        .and_then(|sight| {
            let facts = sight.facts();
            let (x, y) = hero_at(&facts)?;
            let at = aim(&facts, facts.hero()?.unit, Vec2::new(x, y), on_map(pad.left), on_map(pad.right));
            projector.pixel(at.x, at.y, 0.0)
        });
    let wanted = match point {
        Some(p) => Node {
            position_type: PositionType::Absolute,
            left: Val::Px(p.x - RETICLE_PX / 2.0),
            top: Val::Px(p.y - RETICLE_PX / 2.0),
            width: Val::Px(RETICLE_PX),
            height: Val::Px(RETICLE_PX),
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        None => Node { display: Display::None, ..default() },
    };
    match reticles.single_mut() {
        Ok(mut node) => {
            node.set_if_neq(wanted);
        }
        Err(_) if point.is_some() => {
            commands.spawn((Reticle, wanted, GlobalZIndex(41), BorderColor::all(Color::srgb(1.0, 0.85, 0.3))));
        }
        Err(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::controls::Seen;
    use crate::shell::panels::TextFocus;
    use crate::shell::seam::{AbilityHud, HeroHud, HudView, ACT_CAST_POINT};
    use pad_kit::testing;

    fn unit(id: u32, x: f32, y: f32, hostile: bool) -> Seen {
        Seen { id, x, y, owner: u8::from(hostile), hostile, deniable: false, mobile: true, kind: 0, hp: 100, hp_max: 100 }
    }

    /// A hero with a ground spell on Q, and the buttons of a made-up pad read by the real plugin.
    struct Bench {
        app: App,
        pad: Entity,
        hud: HudView,
        seen: Vec<Seen>,
        selection: Selection,
        tick: u32,
    }

    impl Bench {
        fn new() -> Self {
            let mut app = testing::app();
            app.add_plugins(PadViewPluginForTest).insert_resource(State::new(AppState::Match));
            let pad = testing::connect(&mut app);
            let ability = AbilityHud { slot: 0, key: 'Q', rank: 1, target: 2, ..Default::default() };
            let hud = HudView { hero: Some(HeroHud { unit: 1, alive: true, mana: 100, abilities: vec![ability], ..Default::default() }), ..Default::default() };
            let seen = vec![unit(1, 50.0, 50.0, false), unit(2, 80.0, 80.0, true)];
            // where the button reader looks to see that something is being aimed
            app.init_resource::<Controls>();
            Bench { app, pad, hud, seen, selection: Selection::default(), tick: 100 }
        }

        fn step(&mut self) -> Vec<Intent> {
            self.app.update();
            self.tick += 1;
            let state = self.app.world().resource::<PadState>();
            let (left, right) = (on_map(state.left), on_map(state.right));
            let facts = Facts { seat: 0, tick: self.tick, hud: &self.hud, seen: &self.seen };
            let mut out = Vec::new();
            self.app.world_mut().resource_scope(|world, mut controls: Mut<Controls>| {
                let play = &mut *world.resource_mut::<PadPlay>();
                drive(&mut play.hero, &play.started, &play.ended, left, right, &facts, &mut controls, &mut self.selection, &mut out);
            });
            out
        }

        fn armed(&self) -> bool {
            self.app.world().resource::<Controls>().armed.is_some()
        }
    }

    struct PadViewPluginForTest;

    impl Plugin for PadViewPluginForTest {
        fn build(&self, app: &mut App) {
            app.init_resource::<PadPlay>().add_systems(PreUpdate, read_buttons.after(PadSystems::Read).before(PadSystems::Focus));
        }
    }

    #[test]
    fn the_match_systems_ask_for_nothing_twice() {
        let mut world = World::new();
        IntoSystem::into_system(pad_orders).initialize(&mut world);
        IntoSystem::into_system(draw_reticle).initialize(&mut world);
    }

    #[test]
    fn the_table_is_sound() {
        assert_eq!(TABLE.clashes(), Vec::<String>::new());
    }

    #[test]
    fn the_left_stick_walks_and_letting_go_stops() {
        let mut bench = Bench::new();
        testing::left_stick(&mut bench.app, bench.pad, 0.0, 1.0);
        let out = bench.step();
        assert!(matches!(out[..], [Intent::Walk { unit: 1, x, y }] if (x - 50.0).abs() < 1e-3 && (y - 46.0).abs() < 1e-3));
        // the same direction is not ordered again until it is due
        assert!(bench.step().is_empty());
        testing::left_stick(&mut bench.app, bench.pad, 0.0, 0.0);
        let out = bench.step();
        assert!(matches!(out[..], [Intent::Give(Order { unit: 1, kind: ORDER_MOVE, .. })]));
    }

    #[test]
    fn an_ability_is_aimed_while_held_and_cast_on_release() {
        let mut bench = Bench::new();
        testing::press(&mut bench.app, bench.pad, Pad::West);
        assert!(bench.step().is_empty());
        assert!(bench.armed());
        testing::right_stick(&mut bench.app, bench.pad, 0.5, 0.0);
        assert!(bench.step().is_empty());
        testing::release(&mut bench.app, bench.pad, Pad::West);
        let out = bench.step();
        assert!(out.iter().any(|i| matches!(i, Intent::Give(o) if o.kind == ACT_CAST_POINT && o.x > controls::fixed(50.0))));
        assert!(!bench.armed());
    }

    #[test]
    fn b_cancels_an_aimed_ability_without_stopping_the_hero() {
        let mut bench = Bench::new();
        testing::press(&mut bench.app, bench.pad, Pad::West);
        bench.step();
        testing::press(&mut bench.app, bench.pad, Pad::East);
        assert!(bench.step().is_empty());
        assert!(!bench.armed());
        testing::release(&mut bench.app, bench.pad, Pad::West);
        assert!(bench.step().is_empty());
    }

    #[test]
    fn a_hostile_near_the_aim_is_attacked() {
        let mut bench = Bench::new();
        bench.seen[1] = unit(2, 58.0, 50.0, true);
        testing::right_stick(&mut bench.app, bench.pad, 1.0, 0.0);
        testing::press(&mut bench.app, bench.pad, Pad::South);
        let out = bench.step();
        assert!(out.iter().any(|i| matches!(i, Intent::Give(o) if o.aux == 2)));
    }

    #[test]
    fn b_leaves_a_text_field() {
        let mut bench = Bench::new();
        let mut panels = PanelState::default();
        panels.focus = Some(TextFocus::Search);
        bench.app.insert_resource(panels);
        testing::tap(&mut bench.app, bench.pad, Pad::East);
        assert!(!bench.app.world().resource::<PanelState>().typing());
    }

    #[test]
    fn menu_buttons_press_the_keys_the_screens_already_read() {
        let mut bench = Bench::new();
        testing::press(&mut bench.app, bench.pad, Pad::Start);
        bench.app.update();
        assert!(bench.app.world().resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::F4));
        testing::release(&mut bench.app, bench.pad, Pad::Start);
        bench.app.update();
        assert!(!bench.app.world().resource::<ButtonInput<KeyCode>>().pressed(KeyCode::F4));
        testing::tap(&mut bench.app, bench.pad, Pad::Select);
        assert!(bench.app.world().resource::<PadMenu>().open);
        testing::tap(&mut bench.app, bench.pad, Pad::East);
        bench.app.update();
        assert!(!bench.app.world().resource::<PadMenu>().open);
    }
}
