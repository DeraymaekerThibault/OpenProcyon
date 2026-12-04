//! Classic (retail) in-game HUD: the speed plate of the `game-speed` mod, as a tree of Bevy UI nodes (the main bar, the compass
//! corner, the weapon panel, the talking head, the ship bar and the commands window are drawn from `content/`'s retail layout,
//! `data/hud/retail.json`, by `layout/`; stage 3 moves the rest there). Behaviour (clicks, gauge values, contacts, talking-head state)
//! is in the shared `panels.rs`.
//!
//! Sprites come from the retail `hud.hdt` (`hud/hud.json`) in the art set of the player's faction (`HudData::skin`). Sizes are in the
//! 640x480 reference pixels of that data, multiplied by `window height / REF_H` when the tree is built; the tree is rebuilt when the ship,
//! faction or window size changes. Every node edge is rounded to whole physical pixels (`panels::snap`). The speed plate stands
//! beside the main bar's box, read from the composed bar's `hud/bar/<skin>.json` (`BarLayouts`).
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::panels::{HudRoot, HudSet, Solid, hud_scale, px};
use crate::pointer::Pointer;
use crate::sprites::{HudData, IDLE, Sprite, offset, size_of, sprite, sprite_state};
use crate::{PlayerShip, Ship};

/// The composed main bar of an art set (`hud/bar/<skin>.json` next to its `.png`): the image holds every part's idle art, the parts
/// are the boxes the dynamic pieces sit on. Reference pixels.
/// The composed main bar of one faction (`hud/bar/<skin>.json`): its size and the parts on it, in reference pixels.
#[derive(serde::Deserialize, Default, Debug, PartialEq)]
#[serde(from = "RawBar")]
struct BarLayout {
    size: Vec2,
    parts: Vec<BarPart>,
}
#[derive(Debug, PartialEq)]
struct BarPart {
    sprite: String,
    x: f32,
    size: Vec2,
}
/// The file's fields (`width` and `height` beside the parts); unknown fields are allowed.
#[derive(serde::Deserialize)]
struct RawBar {
    width: f32,
    height: f32,
    parts: Vec<RawPart>,
}
#[derive(serde::Deserialize)]
struct RawPart {
    sprite: String,
    x: f32,
    width: f32,
    height: f32,
}
impl From<RawBar> for BarLayout {
    fn from(r: RawBar) -> Self {
        let parts = r.parts.into_iter().map(|p| BarPart { sprite: p.sprite, x: p.x, size: Vec2::new(p.width, p.height) }).collect();
        Self { size: Vec2::new(r.width, r.height), parts }
    }
}
/// The bars read so far, by skin.
#[derive(Resource, Default)]
struct BarLayouts(Vec<(String, std::sync::Arc<BarLayout>)>);

impl BarLayouts {
    fn get(&mut self, skin: &str) -> std::sync::Arc<BarLayout> {
        if let Some((_, layout)) = self.0.iter().find(|(s, _)| s == skin) {
            return layout.clone();
        }
        let layout = BarLayout::load(skin);
        self.0.push((skin.to_string(), layout.clone()));
        layout
    }
}

impl BarLayout {
    fn path(skin: &str) -> String {
        format!("hud/bar/{}", skin.to_lowercase())
    }
    /// The skin's bar. A file that does not read is reported by `data::load_asset` (file, mod, line and column); the retail file
    /// stands in for it, and with none the bar is empty (nothing drawn) rather than a crash. The HUD systems read it through
    /// `BarLayouts`, once per skin.
    fn load(skin: &str) -> std::sync::Arc<Self> {
        std::sync::Arc::new(crate::data::load_asset::<BarLayout>(&format!("{}.json", Self::path(skin)), "the main bar is not drawn").unwrap_or_default())
    }
    /// The layout as the code read it before it was typed: `Value` walking with a panic per missing field.
    #[cfg(test)]
    fn untyped(value: &serde_json::Value) -> Self {
        let num = |v: &serde_json::Value, key: &str| v[key].as_f64().unwrap_or_else(|| panic!("HUD bar: `{key}` must be a number")) as f32;
        let parts = value["parts"]
            .as_array()
            .expect("HUD bar needs parts")
            .iter()
            .map(|p| BarPart { sprite: p["sprite"].as_str().expect("HUD bar part needs a sprite").to_string(), x: num(p, "x"), size: Vec2::new(num(p, "width"), num(p, "height")) })
            .collect();
        Self { size: Vec2::new(num(value, "width"), num(value, "height")), parts }
    }
}

/// Idle / hover / pressed art of a button, swapped by its own `Interaction` (`s`: the scale it was built at).
#[derive(Component, Clone)]
pub(super) struct States {
    art: [Sprite; 3],
    s: f32,
}
pub fn plugin(app: &mut App) {
    app.init_resource::<BarLayouts>().add_systems(
        Update,
        (
            build.before(HudSet).after(crate::sprites::choose_skin).run_if(in_state(crate::menu::Screen::Battle)).run_if(crate::panels::classic_draws(|l| l.battle && !l.classic)),
            (overlay, button_states).after(HudSet),
            // The shared `panels::chat_scroll` moves the list this builds.
            chat_panel.after(HudSet).before(crate::panels::chat_follow).run_if(crate::panels::classic_draws(|l| l.chat)),
            name_plate.after(HudSet).run_if(crate::panels::classic_draws(|l| l.plate)),
        ),
    );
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

/// The root of the tree `build` makes (a layout's battle screen has a `HudRoot` of its own beside it).
#[derive(Component)]
struct ClassicRoot;

/// (Re)builds the whole HUD tree.
#[allow(deprecated)] // Interaction, see pointer.rs
fn build(
    mut commands: Commands,
    assets: Res<AssetServer>,
    hud: Res<HudData>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    fonts: Option<Res<crate::sprites::Fonts>>,
    player: Single<&Ship, With<PlayerShip>>,
    old: Query<Entity, With<ClassicRoot>>,
    mut last: Local<Option<(usize, &'static str, u32)>>,
    speed: Option<Res<crate::panels::SpeedControl>>,
    mut bars: ResMut<BarLayouts>,
) {
    let s = hud_scale(&window);
    let player = *player;
    let key = (player.class, hud.skin, window.height() as u32);
    if last.as_ref() == Some(&key) && !old.is_empty() {
        return;
    }
    *last = Some(key);
    for e in &old {
        commands.entity(e).despawn();
    }
    let c = Ctx { assets: &assets, hud: &hud, s };

    let root = commands
        .spawn((
            crate::Scenario,
            HudRoot,
            ClassicRoot,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
            GlobalZIndex(10),
        ))
        .id();

    // The main bar is drawn by the retail layout (`bar`); the speed plate stands beside its box.
    let bar_w = bars.get(hud.skin).size.x;
    if speed.is_some() {
        speed_plate(&mut commands, &c, fonts.as_deref(), root, (window.width() / s + bar_w) / 2.0);
    }
}

/// The selected secondary ship's name on its plate.
#[derive(Component)]
struct PlateText;
/// Not retail: the game-speed control (only with `SpeedControl`, from the `game-speed` mod), a tooltip-backdrop plate beside the main bar's right end between round slower /
/// faster buttons (the front-end Prev / Next art at 30 px, which only the Navy set has).
#[allow(deprecated)] // Interaction, see pointer.rs
fn speed_plate(commands: &mut Commands, c: &Ctx, fonts: Option<&crate::sprites::Fonts>, root: Entity, bar_right: f32) {
    use crate::panels::{SpeedButton, SpeedLabel};
    let h = c.size_of("ToolTipBackdrop_Center").y;
    let (w, b) = (110.0, 30.0);
    let plate = commands.spawn((Node { top: Val::Auto, bottom: px(6.0, c.s), ..c.abs(bar_right + 6.0, 0.0, Vec2::new(w, h)) }, ChildOf(root))).id();
    let (x0, x1) = (b / 2.0, w - b / 2.0);
    if let Some(art) = crate::sprites::slice(c.assets, "tooltip", c.hud.skin, "nocursor") {
        commands.spawn((art, c.abs(x0, 0.0, Vec2::new(x1 - x0, h)), ChildOf(plate), Solid, Interaction::None, FocusPolicy::Block));
    }
    let menu = HudData { comps: c.hud.comps.clone(), skin: crate::sprites::MENU_SKIN };
    let arrows = Ctx { hud: &menu, ..*c };
    for (button, name, x) in [(SpeedButton::Slower, "FrontEnd_Prev_Button", 0.0), (SpeedButton::Faster, "FrontEnd_Next_Button", w - b)] {
        if let (Some(art), Some(states)) = (arrows.sprite(name), arrows.states(name)) {
            let (mut img, node) = c.put_box(&art, x, (h - b) / 2.0, Vec2::splat(b));
            img.image_mode = NodeImageMode::Stretch;
            commands.spawn((button, img, node, states, ChildOf(plate), Solid, Interaction::None, FocusPolicy::Block));
        }
    }
    let Some(font) = fonts.and_then(|f| f.0.get("UniversBold14")) else { return };
    let label = Node { justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..c.abs(b, 0.0, Vec2::new(w - 2.0 * b, h)) };
    commands.spawn((label, ChildOf(plate))).with_children(|p| {
        p.spawn((SpeedLabel, font.text("", c.s, Color::srgb(0.25, 0.12, 0.03))));
    });
}

/// Name plate of a selected secondary ship (the HUD then hides the controls that only work on the command ship).
fn name_plate(
    mut commands: Commands,
    assets: Res<AssetServer>,
    hud: Res<HudData>,
    fonts: Option<Res<crate::sprites::Fonts>>,
    model: Res<crate::panels::FleetHud>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    roots: Query<Entity, With<HudRoot>>,
    mut plate: Query<(&mut Visibility, &ChildOf), With<crate::panels::SelectedName>>,
    mut plate_text: Query<&mut Text, With<PlateText>>,
) {
    let Some(root) = roots.iter().next() else { return };
    let s = hud_scale(&window);
    let c = Ctx { assets: &assets, hud: &hud, s };
    let plate_live = plate.iter().any(|(_, p)| p.parent() == root);
    if !plate_live {
        // Name plate of a selected secondary ship (the HUD then hides the controls that only work on the command ship).
        // `ShipName_HUDComponent_Backdrop_*` of the player's art set, text `ShipName_HUDComponent_Text_Offset_From_Backdrop_TopLeft`
        // below its top. PROVISIONAL: top-centre placement, the art set (player's, not the selected ship's) and the font.
        let skin = match hud.skin {
            "Pirate" | "Procyon" => hud.skin,
            _ => "Navy",
        };
        let part = |p: &str| format!("ShipName_HUDComponent_Backdrop_{p}_{skin}");
        let row = Node { position_type: PositionType::Absolute, top: px(4.0, s), left: Val::Px(0.0), right: Val::Px(0.0), justify_content: JustifyContent::Center, ..default() };
        let row = commands.spawn((crate::panels::SelectedName, row, Visibility::Hidden, ChildOf(root))).id();
        let text_y = offset(&hud, "ShipName_HUDComponent_Text_Offset_From_Backdrop_TopLeft").y;
        for side in ["Left", "Center", "Right"] {
            let Some(art) = c.sprite(&part(side)) else { continue };
            let sz = art.size;
            let mut img = art.image_node();
            img.image_mode = NodeImageMode::Stretch;
            let mut node = Node::default();
            art.own().place(&mut node, s, UiRect::DEFAULT);
            if side == "Center" {
                // The centre stretches with the name: its width is the text, at least the art's own.
                (node.width, node.min_width) = (Val::Auto, px(sz.x, s));
                node.justify_content = JustifyContent::Center;
            }
            let piece = commands.spawn((img, node, ChildOf(row))).id();
            if let Some(font) = fonts.as_deref().and_then(|f| f.0.get("UniversBold14")).filter(|_| side == "Center") {
                // The offset goes on the text: padding would also move the plate art (images fill the content box).
                let dark = Color::srgb(0.25, 0.12, 0.03);
                commands.spawn((PlateText, font.text("", s, dark), Node { margin: UiRect::top(px(text_y, s)), ..default() }, ChildOf(piece)));
            }
        }
    }
    for mut text in &mut plate_text {
        text.set_if_neq(Text::new(model.name.clone()));
    }
    for (mut v, _) in &mut plate {
        v.set_if_neq(if model.shown && !model.direct && !model.name.is_empty() { Visibility::Inherited } else { Visibility::Hidden });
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

use crate::panels::{ChatList, ChatPanel, ChatThumb};

const CHAT_SIZE: Vec2 = Vec2::new(crate::panels::CHAT_SIZE[0], crate::panels::CHAT_SIZE[1]);

/// Builds the panel while the log is open and rebuilds it whenever a line is added, so it shows the newest line (scrolled to the bottom).
/// PROVISIONAL: the open and close animation is not drawn; the list wraps with the engine's text layout, not the original's.
#[allow(deprecated)] // Interaction, see pointer.rs
fn chat_panel(
    mut commands: Commands,
    assets: Res<AssetServer>,
    hud: Res<HudData>,
    log: Res<crate::panels::ChatLog>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    fonts: Option<Res<crate::sprites::Fonts>>,
    roots: Query<Entity, With<HudRoot>>,
    old: Query<Entity, With<ChatPanel>>,
    mut built: Local<Option<(Entity, bool, usize, u32)>>,
    mut bars: ResMut<BarLayouts>,
) {
    let Some(root) = roots.iter().next() else { return };
    let key = (root, log.open, log.lines.len(), window.height() as u32);
    if *built == Some(key) {
        return;
    }
    *built = Some(key);
    for e in &old {
        commands.entity(e).despawn();
    }
    let Some(font) = fonts.as_ref().and_then(|f| f.0.get("Univers10")).filter(|_| log.open) else { return };
    let s = hud_scale(&window);
    let c = Ctx { assets: &assets, hud: &hud, s };
    let layout = bars.get(hud.skin);
    // Same strip as the fleet-commands bar, which it replaces while open.
    let top = offset(&hud, "MainBarExtension_TopLeft_Offset_From_MainBar_TopLeft").y;
    let h_bar = c.size_of("FormationBar_LeftDetail").y.max(c.size_of("FormationBar_RightDetail").y);
    let (w, h) = (CHAT_SIZE.x, CHAT_SIZE.y);
    let node = Node { bottom: px(layout.size.y - top - h_bar, s), ..c.abs((window.width() / s - w) / 2.0, 0.0, CHAT_SIZE) };
    let panel = commands.spawn((ChatPanel, Node { top: Val::Auto, ..node }, GlobalZIndex(20), Interaction::None, FocusPolicy::Block, Solid, ChildOf(root))).id();
    let (tl, br) = (c.size_of("ChatBar_TopLeft"), c.size_of("ChatBar_BottomRight"));
    let cols = [(0.0, tl.x), (tl.x, w - tl.x - br.x), (w - br.x, br.x)];
    let rows = [("Top", 0.0, tl.y), ("Center", tl.y, h - tl.y - br.y), ("Bottom", h - br.y, br.y)];
    for (row, y, rh) in rows {
        for ((x, cw), col) in cols.into_iter().zip(["Left", "Center", "Right"]) {
            if let Some(art) = c.sprite(&format!("ChatBar_{row}{col}")) {
                let (mut img, node) = c.put_box(&art, x, y, Vec2::new(cw, rh));
                img.image_mode = NodeImageMode::Stretch;
                commands.spawn((img, node, ChildOf(panel)));
            }
        }
    }
    let list_area = Vec2::new(w - tl.x - 26.0, h - 2.0 * 14.0);
    let list = Node { overflow: Overflow::scroll_y(), flex_direction: FlexDirection::Column, ..c.abs(tl.x + 2.0, 14.0, list_area) };
    commands.spawn((ChatList, list, ScrollPosition(Vec2::new(0.0, 1.0e6)), ChildOf(panel))).with_children(|l| {
        for line in &log.lines {
            let [r, g, b, a] = line.colour;
            l.spawn((font.text(&line.text, s, Color::srgba(r, g, b, a)), Node { flex_shrink: 0.0, margin: UiRect::bottom(px(4.0, s)), ..default() }));
        }
    });
    let thumb = Node { width: px(7.0, s), height: px(20.0, s), border_radius: BorderRadius::all(px(3.5, s)), ..c.abs(w - 15.0, 14.0, Vec2::new(7.0, 20.0)) };
    let travel = CHAT_SIZE.y - 2.0 * crate::panels::CHAT_LIST_MARGIN - crate::panels::CHAT_THUMB_H;
    let at = ChatThumb { top: crate::panels::CHAT_LIST_MARGIN * s, travel: travel * s };
    commands.spawn((at, thumb, BackgroundColor(Color::srgb(0.05, 0.12, 0.3)), ChildOf(panel)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets_dir;

    #[test]
    #[ignore = "needs imported assets"]
    fn the_layouts_bar_terms_read_the_boxes_the_classic_loader_reads() {
        for skin in crate::hud_layout::SKINS {
            let bar = BarLayout::load(skin);
            assert!(!bar.parts.is_empty(), "{skin}");
            assert_eq!(crate::sprites::bar_box_in(skin, ""), Some((Vec2::ZERO, bar.size)), "{skin}");
            for p in &bar.parts {
                assert_eq!(crate::sprites::bar_box_in(skin, &p.sprite), Some((Vec2::new(p.x, 0.0), p.size)), "{skin} {}", p.sprite);
            }
        }
    }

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

    fn bar_files() -> Vec<std::path::PathBuf> {
        let mods = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
        let mut roots = vec![assets_dir().to_path_buf()];
        roots.extend(std::fs::read_dir(mods).into_iter().flatten().flatten().map(|m| m.path()));
        let mut files: Vec<_> = roots
            .iter()
            .flat_map(|r| std::fs::read_dir(r.join("hud/bar")).into_iter().flatten().flatten().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        files.dedup();
        files
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn typed_bar_layouts_equal_the_untyped_reader_on_retail_and_mod_data() {
        let files = bar_files();
        assert!(files.len() >= 3, "retail has a bar per faction: {files:?}");
        for f in files {
            let typed: BarLayout = crate::data::load(&f).unwrap_or_else(|e| panic!("{e}"));
            let old = BarLayout::untyped(&crate::data::read_json(&f));
            assert_eq!(typed, old, "{}", f.display());
        }
    }

    #[test]
    fn a_bad_bar_file_is_an_error_naming_the_file_and_never_a_panic() {
        let dir = std::env::temp_dir().join(format!("procyon-bar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let good = r#"{"width": 800, "height": 120, "extra": 1, "parts": [{"sprite": "A", "x": 1, "width": 2, "height": 3, "more": true}]}"#;
        std::fs::write(dir.join("good.json"), good).unwrap();
        let ok: BarLayout = crate::data::load(&dir.join("good.json")).unwrap();
        assert_eq!((ok.size, ok.parts.len(), ok.parts[0].size), (Vec2::new(800.0, 120.0), 1, Vec2::new(2.0, 3.0)));
        for (name, text) in [
            ("syntax", "{"),
            ("no_parts", r#"{"width": 1, "height": 1}"#),
            ("no_sprite", r#"{"width": 1, "height": 1, "parts": [{"x": 0, "width": 1, "height": 1}]}"#),
            ("text", r#"{"width": "1", "height": 1, "parts": []}"#),
        ] {
            let path = dir.join(format!("{name}.json"));
            std::fs::write(&path, text).unwrap();
            let e = crate::data::load::<BarLayout>(&path).unwrap_err().to_string();
            assert!(e.contains(&format!("{name}.json")), "{e}");
            // the loader the game uses: reported, the base file stands in when there is one, otherwise the bar is empty
            assert_eq!(crate::data::load_or_base::<BarLayout>(&path, Some(&dir.join("good.json")), "x").map(|l| l.parts.len()), Some(1), "{name}");
            assert_eq!(crate::data::load_or_base::<BarLayout>(&path, None, "x"), None, "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn every_faction_has_the_bar_parts_it_needs() {
        let comps: std::sync::Arc<serde_json::Value> = crate::data::hud_json().expect("hud/hud.json; run tools/build_assets.sh");
        for skin in ["Navy", "Pirate", "Procyon"] {
            let data = HudData { comps: comps.clone(), skin };
            for part in &BarLayout::load(skin).parts {
                assert!(size_of(&data, &part.sprite).is_some(), "{skin} lacks {}", part.sprite);
            }
        }
    }
}
