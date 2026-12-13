//! Mission presentation: speech and HUD widgets, event effects, music and the NIS camera.

use super::*;
use bevy::math::ops;

/// What the mission's and the skirmish map's scripts show over the battle this frame, kept by [`screen`]; the views draw it (the
/// retail layout's `screens.messages`). Each text is `None` while it is not shown.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct MissionScreen {
    /// Gameplay speech at the docked talking head (speech `head` 1 outside cutscenes): the subtitle over the battle, a mission's or
    /// a skirmish map script's.
    pub speech: Option<String>,
    /// Any line spoken while the cutscene bars are up (kept for layouts older than `top` and `bottom`).
    pub cutscene: Option<String>,
    /// A line at the floating talking head at the top left (speech `head` 0, cutscene or not).
    pub top: Option<String>,
    /// A line at the floating talking head at the bottom right (speech `head` 1 while the cutscene bars are up).
    pub bottom: Option<String>,
    /// The floating talking head's speaker portrait (a sprite name), while `top` or `bottom` shows.
    pub portrait: Option<String>,
    /// The speech event's own text colour (RGBA, the TWT `Text Color`), if it has one.
    pub speech_colour: Option<[f32; 4]>,
    /// The mission's hint line, while the battle HUD shows.
    pub hint: Option<String>,
    /// On a campaign map, the victory points this battle earned and the campaign total (none outside the retail campaign): the
    /// Game Summary shows them in place of its winners header.
    pub points: Option<(u32, Option<u32>)>,
    /// The cutscene bars at the top and the bottom.
    pub bars: bool,
    /// Not retail: how black `OP Fade` makes the picture, 0..1.
    pub fade: f32,
    /// Mission one's opening: the line playing (empty between lines); `None` outside the opening.
    pub briefing: Option<String>,
}

/// A looping effect created by 'Create/Release Event Effect', keyed by point set + effect name.
#[derive(Component)]
pub(in crate::rules) struct EventFx(String);

/// 'Create/Release Event Effect': removes the effect's old copies and, when `on`, plays it at every point of the set.
pub(in crate::rules) fn event_effect<'a>(
    commands: &mut Commands,
    existing: impl Iterator<Item = (Entity, &'a EventFx)>,
    lib: Option<&crate::fx::FxLib>,
    points: &serde_json::Value,
    set: &str,
    name: &str,
    on: bool,
) {
    let key = format!("{set}/{name}");
    for (e, f) in existing {
        if f.0 == key {
            commands.entity(e).despawn();
        }
    }
    if let Some(lib) = lib.filter(|_| on) {
        for p in points[set].as_array().into_iter().flatten() {
            let at = Transform::from_translation(game_to_bevy(&p["pos"]));
            if let Some(e) = crate::fx::spawn(commands, lib, name, None, at, at, false) {
                commands.entity(e).insert((EventFx(key.clone()), Scenario));
            }
        }
    }
}

#[derive(Component)]
pub(super) struct MusicFade {
    cur: f32,
    to: f32,
    rate: f32,
    kill: bool,
}

/// Portrait sprite for a speech line by speaker prefix. PROVISIONAL: one fixed expression per speaker.
fn speaker_portrait(line: &str) -> Option<&'static str> {
    let who = line.strip_prefix("M01").unwrap_or(line);
    [("AMELIA", "Amelia_Happy"), ("JIM", "Jim_Stoic"), ("ONYX", "Onyx_Stoic")].into_iter().find(|(p, _)| who.starts_with(p)).map(|x| x.1)
}

/// Keeps [`MissionScreen`] from the battle's script, and hands the docked talking head's line portrait to it (`panels::Talk`).
pub fn screen(
    mut out: ResMut<MissionScreen>,
    mut talk: ResMut<crate::panels::Talk>,
    mission: Option<Res<BattleScript>>,
    (run, campaign_points): (Option<Res<crate::campaign::CampaignRun>>, Res<crate::campaign::CampaignPoints>),
    battle: Option<Res<crate::scenario::Battle>>,
) {
    let next = match &mission {
        Some(mission) => {
            let campaign = crate::scenario::Battle::campaign(battle.as_deref());
            let (next, head) = mission_screen(mission, campaign.then(|| campaign_total(run.as_deref(), campaign_points.total)));
            talk.set_if_neq(crate::panels::Talk(head));
            next
        }
        None => MissionScreen::default(),
    };
    if *out != next {
        *out = next;
    }
}

/// The campaign total the Game Summary shows on a campaign map: only the retail campaign's missions count toward it, so a tutorial
/// or a mod's mission has none.
fn campaign_total(run: Option<&crate::campaign::CampaignRun>, total: u32) -> Option<u32> {
    run.filter(|r| crate::campaign::is_campaign(&r.mission)).map(|_| total)
}

/// A script's screen, and the portrait the docked talking head shows. The speech event's `head` picks where a line goes (#913,
/// docs/re/hud.md "Talking heads"): 0 the floating head at the top left; 1 the docked portal on the main bar, or the floating head
/// at the bottom right while the cutscene bars are up. `campaign`: on a campaign map, the campaign total (if any) for the Game
/// Summary's points.
fn mission_screen(mission: &BattleScript, campaign: Option<Option<u32>>) -> (MissionScreen, Option<String>) {
    let sc = &mission.script;
    let opening = mission.opening.as_ref();
    let speaking = opening.is_none() && !sc.subtitle.is_empty();
    let cutscene = speaking && sc.nis;
    let (top, docked) = (speaking && sc.head() == 0, speaking && sc.head() == 1 && !sc.nis);
    let bottom = cutscene && !top;
    let portrait = sc.face().map(String::from).or_else(|| sc.speaking.as_ref().and_then(|s| speaker_portrait(&s.0)).map(|p| format!("TalkingHead_Character_{p}")));
    let line = |on: bool| on.then(|| sc.subtitle.clone());
    let screen = MissionScreen {
        speech: line(docked),
        cutscene: line(cutscene),
        top: line(top),
        bottom: line(bottom),
        portrait: portrait.clone().filter(|_| top || bottom),
        speech_colour: sc.speech_colour(),
        hint: Some(sc.hint.clone()).filter(|h| !h.is_empty() && !crate::panels::cinematic(Some(mission)) && !super::console::hud_hidden()),
        points: campaign.map(|total| (sc.score, total)),
        bars: sc.nis && opening.is_none(),
        fade: sc.fade_alpha(),
        briefing: opening.map(|o| o.line.clone()),
    };
    (screen, portrait.filter(|_| docked))
}

pub(super) fn music(
    mut commands: Commands,
    assets: Res<AssetServer>,
    time: Res<Time>,
    mission: Option<ResMut<BattleScript>>,
    mut playing: Query<(Entity, &mut MusicFade, Option<&mut AudioSink>), With<crate::audio::Music>>,
) {
    let Some(mut mission) = mission else { return };
    let dt = time.delta_secs();
    for c in std::mem::take(&mut mission.script.music) {
        for (e, mut fade, _) in &mut playing {
            if c.fade_out <= 0.0 {
                commands.entity(e).try_despawn();
            } else {
                fade.to = 0.0;
                fade.rate = fade.cur.max(0.05) / c.fade_out;
                fade.kill = true;
            }
        }
        if crate::rules::refs::is_no_music(&c.file) {
            continue;
        }
        let vol = c.vol * 0.5; // PROVISIONAL scale of the script's 0..1 volume (the skirmish uses 0.35)
        let start = if c.fade_in > 0.0 { 0.0 } else { vol };
        let looped = !c.file.starts_with("TRANS_");
        let settings = if looped { PlaybackSettings::LOOP } else { PlaybackSettings::DESPAWN };
        commands.spawn((
            Scenario,
            crate::audio::Music,
            MusicFade { cur: start, to: vol, rate: if c.fade_in > 0.0 { vol / c.fade_in } else { 1.0 }, kill: false },
            AudioPlayer::new(assets.load(crate::audio::sound(&c.file))),
            settings.with_volume(Volume::Linear(start * crate::menu::volume(crate::menu::Setting::Music))),
        ));
    }
    for (e, mut fade, sink) in &mut playing {
        let step = fade.rate * dt;
        fade.cur = if fade.cur < fade.to { (fade.cur + step).min(fade.to) } else { (fade.cur - step).max(fade.to) };
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(fade.cur * crate::menu::volume(crate::menu::Setting::Music)));
        }
        if fade.kill && fade.cur <= 0.001 {
            commands.entity(e).despawn();
        }
    }
}

/// Script presentation switches: 'NIS Zoom' field of view, the star map's open state for the rules and the tutorial's
/// 'Pause when starmap opens'. PROVISIONAL: zoom eases linearly at the action's Speed (radians per second).
pub(super) fn presentation(
    mut mission: ResMut<BattleScript>,
    real: Res<Time<Real>>,
    mut vtime: ResMut<Time<Virtual>>,
    map: Query<(), With<crate::starmap::Starmap>>,
    mut proj: Query<&mut Projection, With<Camera3d>>,
    mut paused_by_map: Local<crate::panels::PauseClaim>,
    players: Option<Res<crate::commands::Players>>,
) {
    const DEFAULT_FOV: f32 = std::f32::consts::FRAC_PI_4;
    let sc = &mut mission.script;
    sc.starmap_open = !map.is_empty();
    // In a match the star map never pauses the battle (the other machines play on), as the in-game menu does not.
    if sc.starmap_open && sc.starmap_pause && crate::gametime::pausable(players.as_deref()) {
        paused_by_map.claim(&mut vtime);
    } else if !sc.starmap_open {
        paused_by_map.release(&mut vtime);
    }
    let (want, rate) = sc.zoom.filter(|_| sc.nis).unwrap_or((DEFAULT_FOV, 0.5));
    for mut p in &mut proj {
        if let Projection::Perspective(pp) = &mut *p {
            let step = rate * real.delta_secs();
            if (pp.fov - want).abs() > 1e-4 {
                pp.fov = if pp.fov < want { (pp.fov + step).min(want) } else { (pp.fov - step).max(want) };
            }
        }
    }
}

/// Camera during a script NIS: attached to a unit, flying a path, or orbiting the focus; smoothed (PROVISIONAL, native controller not decoded).
pub(super) fn nis_camera(
    mission: Res<BattleScript>,
    time: Res<Time>,
    orbit: Res<Orbit>,
    units: Query<(&Transform, Option<&Ship>), Without<Camera3d>>,
    mut cam: Single<&mut Transform, (With<Camera3d>, With<crate::MainCamera>)>,
    mut travelled: Local<f32>,
) {
    let sc = &mission.script;
    if !sc.nis || mission.opening.is_some() {
        *travelled = 0.0;
        return;
    }
    let dt = time.delta_secs();
    // Script::step resolves the camera's unit specs (ships, whales, bases) to entities.
    let unit = |e: Option<Entity>| units.get(e?).ok().map(|(t, s)| (t.translation, s.map_or(0.0, |s| s.heading)));
    let c = &sc.cam;
    let (want, look) = if let Some((_, d, yz, xy)) = &c.attach {
        let Some((p, hd)) = unit(c.attach_e) else { return };
        let off = Quat::from_rotation_y(hd + xy.to_radians()) * Quat::from_rotation_x(-yz.to_radians()) * Vec3::new(0.0, 0.0, *d);
        (p + Vec3::Y * 3.0 + off, p + Vec3::Y * 3.0)
    } else {
        // 'NIS Focus camera on Point' names a point set (its first point), as Teleport does.
        let focus = unit(c.focus_e).map(|u| u.0).or_else(|| Some(game_to_bevy(&sc.point_sets[c.focus_point.as_deref()?].get(0)?["pos"])));
        let Some(focus) = focus else { return };
        let pos = match &c.path {
            Some((name, _, vel)) => {
                *travelled += vel * dt;
                let pts = path_points(&sc.paths, name);
                let mut left = *travelled;
                let mut at = pts.first().copied().unwrap_or(cam.translation);
                for pair in pts.windows(2) {
                    let len = pair[0].distance(pair[1]);
                    if left <= len {
                        at = pair[0].lerp(pair[1], left / len.max(0.001));
                        break;
                    }
                    left -= len;
                    at = pair[1];
                }
                at
            }
            None => focus + Quat::from_rotation_y(orbit.yaw) * Quat::from_rotation_x(-orbit.pitch) * Vec3::new(0.0, 0.0, orbit.dist.max(45.0)),
        };
        (pos, focus)
    };
    cam.translation = cam.translation.lerp(want, 1.0 - ops::exp(-2.5 * dt));
    if cam.translation.distance_squared(look) > 0.01 {
        cam.look_at(look, Vec3::Y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mission(data: serde_json::Value) -> BattleScript {
        BattleScript::new("synthetic", data.clone(), crate::rules::Script::new(&data, serde_json::json!({})))
    }

    /// Not retail: `OP Fade` darkens the cover to black at the middle of its time and clears it at the end.
    #[test]
    fn the_cover_is_black_at_the_middle_of_a_fade_and_clear_again_at_its_end() {
        let data =
            serde_json::json!({"rules": [{"name": "fade", "Run Once": true, "conditions": [{"Type": "World Initialize"}], "actions": [{"Type": "OP Fade", "Seconds": 4.0}]}]});
        let mut m = mission(data);
        let mut at = |dt: f32| {
            m.script.step(&[], dt, false);
            mission_screen(&m, None).0.fade
        };
        assert!(at(0.01) < 0.01, "just started");
        assert!((at(1.0) - 0.5).abs() < 0.01, "a quarter of the way: half black");
        assert!((at(1.0) - 1.0).abs() < 0.01, "the middle: black");
        assert!((at(1.0) - 0.5).abs() < 0.01, "on the way back");
        assert_eq!(at(1.0), 0.0, "over: the picture is clear");
    }

    #[test]
    fn gameplay_speech_goes_under_the_battle_and_to_the_talking_head_and_a_cutscene_line_to_a_floating_head() {
        let mut m = mission(serde_json::json!({"rules": []}));
        m.script.subtitle = "Ahoy".into();
        m.script.speaking = Some(("JIMLINE01".into(), 3.0));
        let (screen, head) = mission_screen(&m, None);
        assert_eq!((screen.speech.as_deref(), screen.cutscene, screen.bars), (Some("Ahoy"), None, false));
        assert_eq!(head.as_deref(), Some("TalkingHead_Character_Jim_Stoic"));
        m.script.nis = true;
        let (screen, head) = mission_screen(&m, None);
        assert_eq!((screen.speech, screen.cutscene.as_deref(), screen.bottom.as_deref(), screen.bars, head), (None, Some("Ahoy"), Some("Ahoy"), true, None));
        assert_eq!(screen.portrait.as_deref(), Some("TalkingHead_Character_Jim_Stoic"));
        let mut opening = crate::briefing::Opening::default();
        opening.line = "Mister Hawkins.".into();
        m.opening = Some(opening);
        let (screen, _) = mission_screen(&m, None);
        assert_eq!((screen.cutscene, screen.bars, screen.briefing.as_deref()), (None, false, Some("Mister Hawkins.")), "the opening has its own letterbox");
    }

    /// #913: the speech event's `head` picks the talking head: 0 the floating head at the top left, cutscene or not; 1 the docked
    /// portal, or the floating head at the bottom right while the cutscene bars are up; without one, 1.
    #[test]
    fn the_speech_events_head_picks_the_top_left_head_the_docked_portal_or_the_bottom_right_head() {
        let media = serde_json::json!({"speech": {"FAR": {"head": 0, "face": "TalkingHead_Character_Silver"}, "NEAR": {"head": 1, "face": "TalkingHead_Character_Jim_Stoic"}}});
        let data = serde_json::json!({"rules": []});
        let mut m = BattleScript::new("synthetic", data.clone(), crate::rules::Script::new(&data, media));
        m.script.subtitle = "Ahoy".into();
        let mut say = |event: &str, nis: bool| {
            m.script.speaking = Some((event.into(), 3.0));
            m.script.nis = nis;
            let (s, docked) = mission_screen(&m, None);
            (s.top.is_some(), s.bottom.is_some(), s.speech.is_some(), s.portrait, docked)
        };
        let silver = Some("TalkingHead_Character_Silver".to_string());
        let jim = Some("TalkingHead_Character_Jim_Stoic".to_string());
        assert_eq!(say("FAR", false), (true, false, false, silver.clone(), None), "head 0: top left, the docked portal stays shut");
        assert_eq!(say("FAR", true), (true, false, false, silver, None), "head 0 in a cutscene: top left too");
        assert_eq!(say("NEAR", false), (false, false, true, None, jim.clone()), "head 1: the docked portal");
        assert_eq!(say("NEAR", true), (false, true, false, jim, None), "head 1 in a cutscene: bottom right");
        assert_eq!(say("NOHEAD", false), (false, false, true, None, None), "no head: the docked portal");
    }

    /// #939 step 8: speech shows on every map, and only a campaign map gives the Game Summary its points (earned, and the total of
    /// the retail campaign only).
    #[test]
    fn speech_shows_on_every_map_and_a_campaign_map_gives_the_summary_its_points() {
        let mut m = mission(serde_json::json!({"rules": []}));
        m.script.subtitle = "Ahoy".into();
        m.script.score = 12;
        let (skirmish, _) = mission_screen(&m, None);
        assert_eq!((skirmish.speech.as_deref(), skirmish.points), (Some("Ahoy"), None));
        let (campaign, _) = mission_screen(&m, Some(Some(184)));
        assert_eq!(campaign.points, Some((12, Some(184))));
    }

    #[test]
    fn only_a_retail_campaign_mission_shows_the_campaign_total() {
        let run = |m: &str| crate::campaign::CampaignRun { mission: m.into(), ship: None };
        assert_eq!(campaign_total(Some(&run("mission04")), 184), Some(184));
        assert_eq!(campaign_total(Some(&run("tutorial")), 184), None);
        assert_eq!(campaign_total(Some(&run("my_test_map")), 184), None);
        assert_eq!(campaign_total(None, 184), None);
    }
}
