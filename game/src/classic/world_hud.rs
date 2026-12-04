//! World-anchored HUD: the objective navigation indicator under the player's ship, the lob marker, the end line and the loading
//! cover. The ship-name banners and the target chevrons are `content/`'s retail layout (`world.labels`, `world.target`), drawn by
//! `layout/`.
use bevy::prelude::*;

use crate::panels::{LayoutRing, cinematic, message_text_size};
use crate::sprites::Fonts;
use crate::{Library, PlayerShip, Ship};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, navigation.after(crate::camera).before(crate::sky).in_set(crate::battle::BattleActive).run_if(not(resource_exists::<LayoutRing>)))
        .add_systems(Update, lob_marker.run_if(in_state(crate::menu::Screen::Battle)).run_if(resource_exists::<crate::combat::LobAim>))
        .add_systems(Update, end_line.run_if(in_state(crate::menu::Screen::Battle)).run_if(resource_exists::<Fonts>))
        .add_systems(Update, loading_cover);
}

#[derive(Component)]
struct LobMarker(crate::combat::LobKind, bool);

/// The armed lob bank's ground marker: a flat retail mesh (one per weapon, plus a "no firing solution" twin) lying on the sea at
/// the point under the mouse. PROVISIONAL: drawn at the mesh's own size (about 7 radius, the data says `LobIcon WorldSpace Radius` 10)
/// and on the plane itself (the data's `Z Plane Offset: LobIcon` is -3; the retail draw call ignores both).
fn lob_marker(mut commands: Commands, assets: Res<AssetServer>, aim: Res<crate::combat::LobAim>, mut shown: Query<(Entity, &LobMarker, &mut Transform)>) {
    let Some(a) = aim.0 else {
        for (e, ..) in &shown {
            commands.entity(e).despawn();
        }
        return;
    };
    if let Ok((e, m, mut tf)) = shown.single_mut() {
        if (m.0, m.1) == (a.kind, a.solution) {
            tf.translation = a.point;
            return;
        }
        commands.entity(e).despawn();
    }
    let weapon = ["GRAVCHARGE", "NOVAMORTAR", "STARMORTAR"][a.kind.index()];
    let twin = if a.solution { "" } else { "_HAS_NO_FIRING_SOLUTION" };
    commands.spawn((
        LobMarker(a.kind, a.solution),
        crate::Scenario,
        Transform::from_translation(a.point),
        Visibility::default(),
        crate::data::scene(&assets, &format!("LOBTARGET_{weapon}{twin}.glb")),
    ));
}

#[derive(Component)]
struct EndLineText;

/// The retail game-over line ("Game Lost!  Exiting...") in white, centred on the window while a decided skirmish winds down.
/// PROVISIONAL: size (one reference-footage frame: about 16 px of 1080) and the exact vertical centre.
fn end_line(
    mut commands: Commands,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    fonts: Res<Fonts>,
    line: Res<crate::scenario::EndLine>,
    mut shown: Query<(Entity, &mut Text, &mut TextFont), With<EndLineText>>,
) {
    let size = message_text_size(&window);
    let Some(id) = line.0.as_deref() else {
        for (e, ..) in &shown {
            commands.entity(e).despawn();
        }
        return;
    };
    if let Ok((_, _, mut f)) = shown.single_mut() {
        f.font_size = FontSize::Px(size);
    } else if let Some(font) = fonts.0.get("Immi14") {
        // the string table is read once, when the line appears
        let text = crate::menu::text_of(crate::menu::strings(), id);
        let node = Node { position_type: PositionType::Absolute, top: Val::Percent(49.0), left: Val::Px(0.0), width: Val::Percent(100.0), ..default() };
        commands.spawn((crate::Scenario, EndLineText, font.text(&text, size / font.size, Color::WHITE), TextLayout::justify(Justify::Center), node, GlobalZIndex(170)));
    }
}

#[derive(Component)]
struct LoadingCover;

/// Not retail: the cover over a loading battle (`loading.rs`), black with one word, above the HUD. PROVISIONAL: it stands in for
/// retail's loading screen, whose layout is not specified yet.
fn loading_cover(
    mut commands: Commands,
    loading: Option<Res<openprocyon::loading::Loading>>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    fonts: Option<Res<Fonts>>,
    shown: Query<Entity, With<LoadingCover>>,
) {
    match (loading.is_some(), shown.iter().next()) {
        (false, Some(cover)) => commands.entity(cover).despawn(),
        (true, None) => {
            let node = Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            };
            let mut cover = commands.spawn((LoadingCover, node, BackgroundColor(Color::BLACK), GlobalZIndex(1000)));
            if let Some(font) = fonts.as_ref().and_then(|f| f.0.get("Immi14")) {
                cover.with_child(font.text("Loading...", message_text_size(&window) / font.size, Color::WHITE));
            }
        }
        _ => {}
    }
}

#[derive(Component)]
struct Navigation {
    arrow: bool,
}

fn navigation(
    mut commands: Commands,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    ships: Query<(Entity, &Transform, &Ship, Has<PlayerShip>)>,
    fleets: Res<crate::ship::Fleets>,
    mission: Option<Res<crate::campaign::Mission>>,
    skirmish: Option<Res<crate::rules::skirmish::SkirmishScript>>,
    mut indicators: Query<(&Navigation, &mut Transform, &mut Visibility), Without<Ship>>,
) {
    if indicators.is_empty() {
        for (arrow, part) in [(false, "COMPASS"), (true, "ARROW")] {
            let mut root = commands.spawn((
                crate::Scenario,
                Navigation { arrow },
                Visibility::Hidden,
                Transform::default(),
                crate::data::scene(&assets, &format!("SELECTION_INDICATOR_{part}_SMALL.glb")),
            ));
            if !arrow {
                // PROVISIONAL backing fill: the native indicator render state is not decoded.
                let mesh = meshes.add(Circle::new(5.2)); // PROVISIONAL: eyeballed against footage
                let material = materials.add(StandardMaterial {
                    base_color: Color::srgba(0.02, 0.22, 0.38, 0.8),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                });
                root.with_children(|c| {
                    c.spawn((Mesh3d(mesh), MeshMaterial3d(material), Transform::from_xyz(0.0, -4.2, 0.0).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))));
                });
            }
        }
    }
    let Some((_, tf, ship, _)) = ships.iter().find(|s| s.3) else {
        for (_, _, mut v) in &mut indicators {
            *v = Visibility::Hidden;
        }
        return;
    };
    let primary_tf = tf;
    // With no objective point, or 'NO OBJECTIVE POINT', the arrow is not shown. Decoded; the arrow's own routine is PROVISIONAL.
    let goal = crate::panels::objective_goal(mission.as_deref(), skirmish.as_deref(), &fleets);
    for (indicator, mut transform, mut vis) in &mut indicators {
        let selected = fleets.selected.and_then(|e| ships.get(e).ok());
        let (tf, ship) = if !indicator.arrow { selected.map_or((primary_tf, ship), |(_, t, s, _)| (t, s)) } else { (primary_tf, ship) };
        vis.set_if_neq(if cinematic(mission.as_deref()) || crate::rules::console::hud_hidden() || (indicator.arrow && goal.is_none()) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        transform.translation = tf.translation;
        // The ring's radius is the ship's radius times its WOT fraction. PROVISIONAL: the small indicator's own radius (the compass mesh
        // measures 5.9) is taken as the ring's.
        let class = &lib.classes[ship.class];
        transform.scale = Vec3::splat(class.radius * class.ring / COMPASS_RADIUS);
        transform.rotation = if indicator.arrow { Quat::from_rotation_y(navigation_heading(tf.translation, goal.unwrap_or(tf.translation))) } else { Quat::IDENTITY };
    }
}

/// Outer radius of `SELECTION_INDICATOR_COMPASS_SMALL` in model units.
const COMPASS_RADIUS: f32 = 5.9;

fn navigation_heading(ship: Vec3, goal: Vec3) -> f32 {
    let d = goal - ship;
    crate::geom::heading_of(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets_dir;
    use crate::panels::banner_height;
    #[test]
    #[ignore = "needs imported assets"]
    fn banners_clear_the_sails_of_large_and_small_ships() {
        let lib = Library::load(assets_dir());
        for name in ["Ship_Navy_Cutter", "Ship_Navy_ManOWar", "Ship_Pirate_Barque"] {
            let class = &lib.classes[lib.index(name)];
            assert!(class.sections.iter().all(|s| banner_height(class) >= s.max.y + 2.0));
        }
        assert!(banner_height(&lib.classes[lib.index("Ship_Navy_ManOWar")]) > banner_height(&lib.classes[lib.index("Ship_Navy_Cutter")]));
    }
    #[test]
    fn objective_arrow_points_from_ship_to_goal() {
        let pos = Vec3::new(100.0, 0.0, -30.0);
        for direction in [Vec3::NEG_Z, Vec3::Z, Vec3::X, Vec3::NEG_X] {
            let q = Quat::from_rotation_y(navigation_heading(pos, pos + direction * 50.0));
            assert!((q * Vec3::NEG_Z).distance(direction) < 0.00001);
        }
    }
}

#[cfg(test)]
mod banner_tests {
    use crate::panels::{banner_alpha, banner_tint};
    use bevy::prelude::*;

    #[test]
    fn a_banner_fades_in_within_150_units_of_the_camera_and_out_beyond_in_one_second() {
        assert_eq!(banner_alpha(0.0, 150.0, 0.25), 0.25);
        assert_eq!(banner_alpha(0.9, 10.0, 0.5), 1.0);
        assert_eq!(banner_alpha(1.0, 150.1, 0.25), 0.75);
        assert_eq!(banner_alpha(0.1, 400.0, 0.5), 0.0);
    }
    #[test]
    fn a_ships_banner_wears_its_map_players_colour_unless_the_rules_name_one() {
        let green = crate::scenario::PlayerColor(Color::srgb(0.0, 0.5, 0.0));
        assert_eq!(banner_tint(true, None, Some(&green)), green.0);
        assert_eq!(banner_tint(false, None, None), Color::srgb(0.1, 0.25, 0.95), "without a player colour: the old red/blue");
        let ms = crate::campaign::MissionShip { banner: "Banner BlueTeam".into(), ..default() };
        assert_eq!(banner_tint(true, Some(&ms), Some(&green)), Color::srgb(0.1, 0.25, 0.95), "the script's banner type wins");
    }
}
