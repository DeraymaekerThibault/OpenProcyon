//! Classic (retail) in-game HUD: what no layout draws, as Bevy UI nodes: the mission overlay, and the sprite helpers the classic
//! player-names window uses. The battle screen's panels, the Chat History panel and the selected ship's name plate are `content/`'s
//! retail layout, `data/hud/retail.json`, drawn by `layout/`; the `game-speed` mod's speed plate is an edit of it. Behaviour
//! (clicks, gauge values, contacts, talking-head state, the chat log) is in the shared `panels.rs`.
//!
//! Sprites come from the retail `hud.hdt` (`hud/hud.json`) in the art set of the player's faction (`HudData::skin`). Sizes are in the
//! 640x480 reference pixels of that data, multiplied by `window height / REF_H`. Every node edge is rounded to whole physical pixels
//! (`panels::snap`).
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::panels::{HudSet, px};
use crate::pointer::Pointer;
use crate::sprites::{HudData, IDLE, Sprite, size_of, sprite, sprite_state};

/// Idle / hover / pressed art of a button, swapped by its own `Interaction` (`s`: the scale it was built at).
#[derive(Component, Clone)]
pub(super) struct States {
    art: [Sprite; 3],
    s: f32,
}
pub fn plugin(app: &mut App) {
    app.add_systems(Update, (overlay, button_states).after(HudSet));
}

#[derive(Component)]
struct Overlay;

/// The mission rules' full-screen texture (end credits, tutorial pages), centred at native size. PROVISIONAL: retail placement unknown.
fn overlay(mut commands: Commands, assets: Res<AssetServer>, mission: Option<Res<crate::campaign::Mission>>, old: Query<(Entity, &Name), With<Overlay>>) {
    let want = mission.as_ref().and_then(|m| m.script.overlay.as_deref());
    if old.iter().next().map(|(_, n)| n.as_str()) == want {
        return;
    }
    for (e, _) in &old {
        commands.entity(e).despawn();
    }
    if let Some(n) = want {
        commands
            .spawn((
                Overlay,
                Name::new(n.to_string()),
                crate::Scenario,
                GlobalZIndex(40),
                FocusPolicy::Pass,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|p| {
                p.spawn(ImageNode::new(assets.load(format!("hud/overlay/{n}.png"))));
            });
    }
}

/// What the build needs to turn a sprite name into a node.
pub(super) struct Ctx<'a> {
    pub(super) assets: &'a AssetServer,
    pub(super) hud: &'a HudData,
    pub(super) s: f32,
}
impl Ctx<'_> {
    /// The idle sprite of a component in the player's art set.
    pub(super) fn sprite(&self, name: &str) -> Option<Sprite> {
        sprite(self.assets, self.hud, name)
    }
    /// Image and absolutely positioned node drawing `art` at reference position `(x, y)`, trimmed art placed where the untrimmed
    /// sprite would be.
    pub(super) fn put(&self, art: &Sprite, x: f32, y: f32) -> (ImageNode, Node) {
        self.put_box(art, x, y, art.size)
    }
    /// `put` with the sprite's whole box stretched over `to` reference px.
    pub(super) fn put_box(&self, art: &Sprite, x: f32, y: f32, to: Vec2) -> (ImageNode, Node) {
        let mut node = Node { position_type: PositionType::Absolute, left: px(x, self.s), top: px(y, self.s), ..default() };
        art.fit(to).place(&mut node, self.s, UiRect::DEFAULT);
        (art.image_node(), node)
    }
    /// The NoCursor / CursorOver / CursorDown art of a sprite (a missing state uses the idle art).
    pub(super) fn states(&self, name: &str) -> Option<States> {
        let art = [IDLE, "CursorOver", "CursorDown"].map(|k| sprite_state(self.assets, self.hud, name, k));
        let [Some(a), Some(b), Some(c)] = art else { return None };
        Some(States { art: [a, b, c], s: self.s })
    }
    /// Untrimmed reference size of a sprite (zero when the art set lacks it).
    pub(super) fn size_of(&self, name: &str) -> Vec2 {
        size_of(self.hud, name).unwrap_or(Vec2::ZERO)
    }
    /// Absolutely positioned node at reference position `(x, y)`.
    pub(super) fn abs(&self, x: f32, y: f32, size: Vec2) -> Node {
        let snap = |at: f32, len: f32| (px(at, self.s), Val::Px(crate::panels::snap(at + len, self.s) - crate::panels::snap(at, self.s)));
        let ((left, width), (top, height)) = (snap(x, size.x), snap(y, size.y));
        Node { position_type: PositionType::Absolute, left, top, width, height, ..default() }
    }
}

#[allow(deprecated)] // Interaction, see pointer.rs
fn button_states(mut q: Query<(&States, &Interaction, &mut ImageNode, &mut Node), Or<(Changed<Interaction>, Added<States>)>>) {
    for (states, i, mut img, mut node) in &mut q {
        states.art[state_index(i)].show(&mut img, &mut node, states.s);
    }
}
#[allow(deprecated)] // Interaction, see pointer.rs
fn state_index(i: &Interaction) -> usize {
    match crate::pointer::of(i) {
        Pointer::Off => 0,
        Pointer::Over => 1,
        Pointer::Down => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets_dir;

    #[test]
    #[ignore = "needs imported assets"]
    fn every_class_has_its_hud_icons() {
        // Class names differ from the icon art (Ship_Navy_ManOWar -> Navy_Man_O_War); the WOT icon name resolves them all.
        let comps: std::sync::Arc<serde_json::Value> = crate::data::hud_json().expect("hud/hud.json; run tools/build_assets.sh");
        let lib = crate::Library::load(assets_dir());
        for class in lib.classes.iter().filter(|c| c.name.starts_with("Ship_")) {
            let data = HudData { comps: comps.clone(), skin: crate::sprites::skin_of(&class.race) };
            for bar in ["ShipBar", "WeaponBar"] {
                assert!(size_of(&data, &class.icon(bar)).is_some(), "{} lacks {}", class.name, class.icon(bar));
            }
        }
    }
}
