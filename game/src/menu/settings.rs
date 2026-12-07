//! Sound and display options (`Settings`, saved as `settings.json` in the user folder) and the values code reads from them.
use bevy::prelude::*;

/// One adjustable option of the Sound / Display screens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Setting {
    /// Volume channels (retail Volume Overall / Music / Effect / Crew Dialogue), stepped by 10% and wrapping.
    Master,
    Music,
    Effects,
    Dialogue,
    /// Video mode (windowed / fullscreen), effect detail (low / medium / high), render background, flag waving.
    Fullscreen,
    /// Not retail: vsync on / off, anti-aliasing (off / SMAA / MSAA 4x).
    Vsync,
    AntiAlias,
    Detail,
    Background,
    Flags,
    RestoreDisplay,
    /// Single Player menu toggle: Normal -> Hard -> Easy.
    Difficulty,
    /// Not retail: Display screen, whether the console key opens the developer console (rules/console.rs).
    Console,
    /// Not retail: Graphics screen. The Remaster look, the quality preset, one cost group, or restoring those.
    /// Comfort is not one of these: it is [`ComfortToggle`] on its own page.
    Remaster,
    Quality,
    Group(GraphicsGroup),
    RestoreGraphics,
    /// Not retail: Comfort screen. One toggle, or restoring all five to on.
    Comfort(ComfortToggle),
    RestoreComfort,
}

/// Not retail: one cost group of the render profile (`render::graphics::BLOCKS`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum GraphicsGroup {
    Lighting = 0,
    Volumes = 1,
    Particles = 2,
    Crew = 3,
    Screen = 4,
}

impl GraphicsGroup {
    pub const ALL: [Self; 5] = [Self::Lighting, Self::Volumes, Self::Particles, Self::Crew, Self::Screen];
    /// The `settings.json` key, and the label the Graphics page shows.
    pub fn key(self) -> &'static str {
        match self {
            Self::Lighting => "lighting",
            Self::Volumes => "volumes",
            Self::Particles => "particles",
            Self::Crew => "crew",
            Self::Screen => "screen",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Lighting => "Lighting & shadows",
            Self::Volumes => "Volumes",
            Self::Particles => "Particles & smoke",
            Self::Crew => "Crew, sails, deck life",
            Self::Screen => "Screen effects",
        }
    }
}

/// Not retail: how expensive one graphics group is. High is the profile as authored.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GraphicsLevel {
    Low,
    Medium,
    #[default]
    High,
}

impl GraphicsLevel {
    fn next(self) -> Self {
        match self {
            Self::Low => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Low,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "low" | "Low" => Self::Low,
            "medium" | "Medium" => Self::Medium,
            _ => Self::High,
        }
    }
    pub fn label(self) -> &'static str {
        self.name()
    }
}

/// Not retail: the Graphics page's Quality row. Custom is derived, when the five groups are not all the same.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphicsQuality {
    Low,
    Medium,
    High,
    Custom,
}

/// Not retail: one Comfort-page toggle. On leaves the profile as authored. Off writes zero to the keys that toggle owns
/// (`render::comfort`). The `settings.json` name is [`ComfortToggle::key`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum ComfortToggle {
    Shake = 0,
    Fringe = 1,
    Vignette = 2,
    Bloom = 3,
    Flashes = 4,
}

impl ComfortToggle {
    pub const ALL: [Self; 5] = [Self::Shake, Self::Fringe, Self::Vignette, Self::Bloom, Self::Flashes];

    pub fn key(self) -> &'static str {
        match self {
            Self::Shake => "shake",
            Self::Fringe => "fringe",
            Self::Vignette => "vignette",
            Self::Bloom => "bloom",
            Self::Flashes => "flashes",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Shake => "Camera shake",
            Self::Fringe => "Colour fringing",
            Self::Vignette => "Vignette",
            Self::Bloom => "Bloom",
            Self::Flashes => "Screen flashes",
        }
    }
}

impl GraphicsQuality {
    fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Custom => "custom",
        }
    }
    /// The level a click on Quality sets every group to. Custom, like High, starts the cycle at Low.
    fn next_level(self) -> GraphicsLevel {
        match self {
            Self::Low => GraphicsLevel::Medium,
            Self::Medium => GraphicsLevel::High,
            Self::High | Self::Custom => GraphicsLevel::Low,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Custom => "Custom",
        }
    }
}

/// Sound and display options, saved as `settings.json` in the user folder. PROVISIONAL: the retail sound channel/detail options
/// and texture/model detail have no remake equivalent; effect detail scales particle emission (Low 50%, Medium 75%, High 100%).
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Settings {
    pub master: u8,
    pub music: u8,
    pub effects: u8,
    pub dialogue: u8,
    pub fullscreen: bool,
    pub vsync: bool,
    /// 0 off, 1 SMAA, 2 MSAA 4x.
    pub aa: u8,
    pub detail: u8,
    pub background: bool,
    pub flags: bool,
    /// 0 Easy, 1 Normal (retail default), 2 Hard: scales shell damage between the player's and computer ships.
    pub difficulty: u8,
    /// The developer console may be opened with its key (backquote by default) / F12. Off by default.
    pub console: bool,
    /// The console's `fps` command: the frame-rate counter is shown. Off by default.
    pub fps: bool,
    /// The player's name in network games (#750 decision 6: at most `lobby::MAX_NAME` characters, no leading space). Empty: the
    /// lobby shows "Player N".
    pub player_name: String,
    /// The Relay option: the relay internet games go through (`host:port`, #833; `--relay` overrides it). None (no `relay` key in
    /// `settings.json`): the release's default (`commands::net::default_relay`). Empty: off, local network games only, and the game
    /// contacts no relay. No address is built into the game.
    pub relay: Option<String>,
    /// The Graphics page's Remaster switch. None (no `graphics.remaster` key) and `Some(false)` are Classic: a new player,
    /// and any launch with no graphics entry, does not load the Remaster look. `Some(true)` turns that mod on at the next start.
    pub remaster: Option<bool>,
    /// Cost of each [`GraphicsGroup`], Low / Medium / High. High is the profile as authored. Quality on the page is derived
    /// from these (all the same, or Custom).
    pub graphics: [GraphicsLevel; 5],
    /// Comfort toggles, in [`ComfortToggle`] order. True is on: the profile key stays as authored. False writes zero to
    /// the keys that toggle owns, at the next battle. All true is the default and is not written.
    pub comfort: [bool; 5],
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            master: 10,
            music: 10,
            effects: 10,
            dialogue: 10,
            fullscreen: false,
            vsync: true,
            aa: 1,
            detail: 2,
            background: true,
            flags: true,
            difficulty: 1,
            console: false,
            fps: false,
            player_name: String::new(),
            relay: None,
            remaster: None,
            graphics: [GraphicsLevel::High; 5],
            comfort: [true; 5],
        }
    }
}
pub(super) static CHANNELS: [std::sync::atomic::AtomicU8; 4] =
    [std::sync::atomic::AtomicU8::new(10), std::sync::atomic::AtomicU8::new(10), std::sync::atomic::AtomicU8::new(10), std::sync::atomic::AtomicU8::new(10)];
pub(super) static DETAIL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
pub(super) static AA: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
pub(super) static VSYNC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// The anti-aliasing option: 0 off, 1 SMAA, 2 MSAA 4x.
pub fn anti_alias() -> u8 {
    AA.load(std::sync::atomic::Ordering::Relaxed)
}
/// The vsync option.
pub fn vsync() -> bool {
    VSYNC.load(std::sync::atomic::Ordering::Relaxed)
}
pub(super) static CONSOLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The "Developer Console" option (`--console`, `PROCYON_CONSOLE` and debug builds turn the console on without it).
pub fn console_setting() -> bool {
    CONSOLE.load(std::sync::atomic::Ordering::Relaxed)
}
pub(super) static FPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether the frame-rate counter is shown (the console's `fps`; saved in `settings.json`).
pub fn fps_setting() -> bool {
    FPS.load(std::sync::atomic::Ordering::Relaxed)
}
pub(super) static DIFFICULTY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
/// The difficulty option: 0 Easy, 1 Normal, 2 Hard.
pub fn difficulty() -> u8 {
    DIFFICULTY.load(std::sync::atomic::Ordering::Relaxed)
}
/// Volume factor 0..1 of a channel (`Setting::Music`, `Effects` or `Dialogue`) times the master volume, for code that spawns
/// sounds or sets a playing sound's volume. Not Bevy's global volume: that only reaches sounds when they start.
pub fn volume(c: Setting) -> f32 {
    let i = match c {
        Setting::Music => 1,
        Setting::Effects => 2,
        Setting::Dialogue => 3,
        _ => 0,
    };
    let level = |i: usize| CHANNELS[i].load(std::sync::atomic::Ordering::Relaxed);
    mix(level(0), (i > 0).then(|| level(i)))
}
/// Master level times a channel level (0..10 each; no channel: the master alone), as a 0..1 factor.
fn mix(master: u8, channel: Option<u8>) -> f32 {
    master as f32 / 10.0 * channel.map_or(1.0, |c| c as f32 / 10.0)
}
/// Particle emission factor of the effect detail option.
pub fn detail_scale() -> f32 {
    [0.5, 0.75, 1.0][DETAIL.load(std::sync::atomic::Ordering::Relaxed).min(2) as usize]
}
/// Longest relay address the Relay option keeps.
pub const MAX_RELAY: usize = 256;

/// A relay address as the Relay option keeps it: no spaces, at most [`MAX_RELAY`] characters.
pub fn clean_relay(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).take(MAX_RELAY).collect()
}

/// The Relay option after the box was typed into: `text` cleaned (`clean_relay`), or None when that is the release's `default`, so
/// the default is not written and a later release's default still reaches the player.
pub fn typed_relay(text: &str, default: Option<&str>) -> Option<String> {
    let relay = clean_relay(text);
    (Some(relay.as_str()) != default).then_some(relay)
}

impl Settings {
    pub(super) fn path() -> Option<std::path::PathBuf> {
        Some(crate::campaign::user_dir()?.join("settings.json"))
    }
    pub fn load() -> Self {
        Self::from_json(&Self::path().and_then(|p| crate::data::try_json(&p)).unwrap_or_default())
    }
    /// Out-of-range numbers clamp to the option's maximum (a plain `as u8` would wrap 256 to 0); wrong types fall back to the default.
    fn from_json(v: &serde_json::Value) -> Self {
        let d = Self::default();
        let n = |k: &str, def: u8, max: u8| v[k].as_u64().map_or(def, |x| x.min(max as u64) as u8);
        let b = |k: &str, def: bool| v[k].as_bool().unwrap_or(def);
        Settings {
            master: n("master", d.master, 10),
            music: n("music", d.music, 10),
            effects: n("effects", d.effects, 10),
            dialogue: n("dialogue", d.dialogue, 10),
            fullscreen: b("fullscreen", d.fullscreen),
            vsync: b("vsync", d.vsync),
            aa: n("aa", d.aa, 2),
            detail: n("detail", d.detail, 2),
            background: b("background", d.background),
            flags: b("flags", d.flags),
            difficulty: n("difficulty", d.difficulty, 2),
            console: b("console", d.console),
            fps: b("fps", d.fps),
            // A hand-edited name is cleaned as a typed one would be.
            player_name: crate::menu::net_menu::clean_name(v["player_name"].as_str().unwrap_or_default(), crate::commands::net::lobby::MAX_NAME),
            relay: v["relay"].as_str().map(clean_relay),
            remaster: v["graphics"]["remaster"].as_bool(),
            graphics: graphics_levels(&v["graphics"]),
            comfort: comfort_flags(&v["comfort"]),
        }
    }
    pub(crate) fn save(&self) {
        let Some(p) = Self::path() else { return };
        if let Err(e) = crate::data::write_atomic(&p, &serde_json::to_string_pretty(&self.to_json()).unwrap_or_default()) {
            warn!("could not save settings: {e}");
        }
    }
    /// What `settings.json` holds.
    fn to_json(&self) -> serde_json::Value {
        let mut v = serde_json::json!({"master": self.master, "music": self.music, "effects": self.effects, "dialogue": self.dialogue,
            "fullscreen": self.fullscreen, "vsync": self.vsync, "aa": self.aa, "detail": self.detail, "background": self.background, "flags": self.flags, "difficulty": self.difficulty, "console": self.console, "fps": self.fps, "player_name": self.player_name});
        // Left out while it is the release's default, so a later release's default reaches the player.
        if let Some(relay) = &self.relay {
            v["relay"] = serde_json::Value::String(relay.clone());
        }
        if let Some(graphics) = self.graphics_json() {
            v["graphics"] = graphics;
        }
        if let Some(comfort) = self.comfort_json() {
            v["comfort"] = comfort;
        }
        v
    }
    /// One click on an option: volumes step +10% (wrapping to 0), detail cycles, toggles flip.
    pub fn step(&mut self, s: Setting) {
        let up = |v: &mut u8| *v = if *v >= 10 { 0 } else { *v + 1 };
        match s {
            Setting::Master => up(&mut self.master),
            Setting::Music => up(&mut self.music),
            Setting::Effects => up(&mut self.effects),
            Setting::Dialogue => up(&mut self.dialogue),
            Setting::Fullscreen => self.fullscreen = !self.fullscreen,
            Setting::Vsync => self.vsync = !self.vsync,
            Setting::AntiAlias => self.aa = (self.aa + 1) % 3,
            Setting::Detail => self.detail = (self.detail + 1) % 3,
            Setting::Background => self.background = !self.background,
            Setting::Flags => self.flags = !self.flags,
            Setting::Difficulty => self.difficulty = (self.difficulty + 1) % 3,
            Setting::Console => self.console = !self.console,
            Setting::RestoreDisplay => {
                let d = Self::default();
                (self.fullscreen, self.vsync, self.aa, self.detail, self.background, self.flags) = (d.fullscreen, d.vsync, d.aa, d.detail, d.background, d.flags);
            }
            Setting::Remaster => self.toggle_remaster(self.remaster_on()),
            Setting::Quality => self.graphics = [self.graphics_quality().next_level(); 5],
            Setting::Group(g) => self.graphics[g as usize] = self.graphics[g as usize].next(),
            Setting::RestoreGraphics => self.restore_graphics(),
            Setting::Comfort(t) => self.comfort[t as usize] = !self.comfort[t as usize],
            Setting::RestoreComfort => self.comfort = [true; 5],
        }
    }
    /// (label, value) rows a view shows for the Sound or Display screen.
    pub fn rows(&self, display: bool) -> Vec<(Setting, &'static str, String)> {
        let pct = |v: u8| format!("{}%", v as u32 * 10);
        let on = |b: bool| if b { "On" } else { "Off" }.to_string();
        if display {
            vec![
                (Setting::Fullscreen, "Video Mode", if self.fullscreen { "Fullscreen" } else { "Windowed" }.into()),
                (Setting::Vsync, "VSync", on(self.vsync)),
                (Setting::AntiAlias, "Anti-Aliasing", ["Off", "SMAA", "MSAA 4x"][self.aa.min(2) as usize].into()),
                (Setting::Detail, "Effect Detail", ["Low", "Medium", "High"][self.detail.min(2) as usize].into()),
                (Setting::Background, "Render Background", on(self.background)),
                (Setting::Flags, "Flag Waving", on(self.flags)),
                (Setting::Console, "Developer Console", on(self.console)),
            ]
        } else {
            vec![
                (Setting::Master, "Volume Overall", pct(self.master)),
                (Setting::Music, "Volume Music", pct(self.music)),
                (Setting::Effects, "Volume Effect", pct(self.effects)),
                (Setting::Dialogue, "Volume Crew Dialogue", pct(self.dialogue)),
            ]
        }
    }
    /// Rows of the Graphics page. Remaster is off until the player turns it on.
    pub fn graphics_rows(&self) -> Vec<(Setting, &'static str, String)> {
        let on = |b: bool| if b { "On" } else { "Off" }.to_string();
        let mut rows = vec![(Setting::Remaster, "Remaster look", on(self.remaster_on())), (Setting::Quality, "Quality", self.graphics_quality().label().to_string())];
        for group in GraphicsGroup::ALL {
            rows.push((Setting::Group(group), group.label(), self.graphics[group as usize].label().to_string()));
        }
        rows
    }
    /// Whether this launch should load the Remaster look. Missing and false are Classic.
    pub fn remaster_on(&self) -> bool {
        self.remaster == Some(true)
    }
    /// A click on the Remaster row. `shown` is the value the row was displaying.
    pub fn toggle_remaster(&mut self, shown: bool) {
        self.remaster = Some(!shown);
    }
    pub fn graphics_quality(&self) -> GraphicsQuality {
        let first = self.graphics[0];
        if self.graphics.iter().all(|level| *level == first) {
            match first {
                GraphicsLevel::Low => GraphicsQuality::Low,
                GraphicsLevel::Medium => GraphicsQuality::Medium,
                GraphicsLevel::High => GraphicsQuality::High,
            }
        } else {
            GraphicsQuality::Custom
        }
    }
    /// The five levels, in [`GraphicsGroup`] order, for the profile merge.
    pub fn graphics_levels(&self) -> [GraphicsLevel; 5] {
        self.graphics
    }
    fn restore_graphics(&mut self) {
        self.graphics = [GraphicsLevel::High; 5];
        self.remaster = Some(false);
    }
    /// `graphics` in `settings.json`, or nothing while it is the default (no Remaster choice, every group High).
    fn graphics_json(&self) -> Option<serde_json::Value> {
        let authored = self.graphics.iter().all(|level| *level == GraphicsLevel::High);
        if self.remaster.is_none() && authored {
            return None;
        }
        let mut g = serde_json::Map::new();
        if let Some(on) = self.remaster {
            g.insert("remaster".into(), serde_json::Value::Bool(on));
        }
        let quality = self.graphics_quality();
        if !authored {
            g.insert("quality".into(), serde_json::Value::String(quality.name().into()));
            if quality == GraphicsQuality::Custom {
                for group in GraphicsGroup::ALL {
                    g.insert(group.key().into(), serde_json::Value::String(self.graphics[group as usize].name().to_lowercase()));
                }
            }
        }
        Some(serde_json::Value::Object(g))
    }

    /// Whether this comfort toggle is on. Missing from `settings.json` is on.
    pub fn comfort_on(&self, toggle: ComfortToggle) -> bool {
        self.comfort[toggle as usize]
    }

    /// The toggles that are off, by their `settings.json` / profile-list name. Empty when every toggle is on.
    pub fn comfort_off(&self) -> Vec<&'static str> {
        ComfortToggle::ALL.into_iter().filter(|t| !self.comfort_on(*t)).map(ComfortToggle::key).collect()
    }

    /// Rows of the Comfort page. Every toggle starts on.
    pub fn comfort_rows(&self) -> Vec<(Setting, &'static str, String)> {
        ComfortToggle::ALL.into_iter().map(|t| (Setting::Comfort(t), t.label(), if self.comfort_on(t) { "On" } else { "Off" }.to_string())).collect()
    }

    /// `comfort` in `settings.json`, or nothing while every toggle is on. Only an off toggle is written, so a later
    /// default still reaches a key the player has not touched.
    fn comfort_json(&self) -> Option<serde_json::Value> {
        if self.comfort.iter().all(|on| *on) {
            return None;
        }
        let mut c = serde_json::Map::new();
        for toggle in ComfortToggle::ALL {
            if !self.comfort_on(toggle) {
                c.insert(toggle.key().into(), serde_json::Value::Bool(false));
            }
        }
        Some(serde_json::Value::Object(c))
    }
}

/// Comfort flags of a `comfort` object. A missing key, or anything that is not `false`, is on.
fn comfort_flags(c: &serde_json::Value) -> [bool; 5] {
    let mut on = [true; 5];
    for toggle in ComfortToggle::ALL {
        if c.get(toggle.key()).and_then(serde_json::Value::as_bool) == Some(false) {
            on[toggle as usize] = false;
        }
    }
    on
}

/// Levels of a `graphics` object. A Low / Medium / High preset sets every group; Custom, or no preset, reads each group
/// (a missing group is High). An unknown preset is High and ignores the group keys.
fn graphics_levels(g: &serde_json::Value) -> [GraphicsLevel; 5] {
    let mut levels = [GraphicsLevel::High; 5];
    match g["quality"].as_str() {
        Some("low") => [GraphicsLevel::Low; 5],
        Some("medium") => [GraphicsLevel::Medium; 5],
        Some("high") | None if g.as_object().is_none_or(|o| !o.keys().any(|k| GraphicsGroup::ALL.iter().any(|group| group.key() == k))) => levels,
        Some("custom") | None => {
            for group in GraphicsGroup::ALL {
                if let Some(name) = g[group.key()].as_str() {
                    levels[group as usize] = GraphicsLevel::parse(name);
                }
            }
            levels
        }
        Some(_) => levels,
    }
}

/// The Graphics page's Remaster choice applied to the installed mods. Missing and false are Classic, so the Remaster mod
/// is off; only `Some(true)` leaves it on. Returns whether `installed` changed.
pub fn sync_remaster(installed: &mut [crate::modding::Installed], choice: Option<bool>) -> bool {
    let on = choice == Some(true);
    let Some(m) = installed.iter_mut().find(|m| m.id == super::mods::REMASTER) else { return false };
    if m.enabled == on {
        return false;
    }
    m.enabled = on;
    true
}

/// Reads the saved Remaster choice and, when it differs, updates the mod list and `mods.json` before the overlay is built.
pub fn apply_saved_remaster(installed: &mut [crate::modding::Installed]) {
    if !sync_remaster(installed, Settings::load().remaster) {
        return;
    }
    if let Some(dir) = crate::campaign::user_dir() {
        crate::modding::save_enabled_in(&dir, installed);
    }
}

/// Pushes the options into the running app: volume levels, window mode, detail.
pub(super) fn apply_settings(settings: Res<Settings>, vtime: Res<Time<Virtual>>, mut window: Query<&mut Window, With<bevy::window::PrimaryWindow>>) {
    if !settings.is_changed() {
        return;
    }
    for (i, v) in [settings.master, settings.music, settings.effects, settings.dialogue].into_iter().enumerate() {
        CHANNELS[i].store(v, std::sync::atomic::Ordering::Relaxed);
    }
    DETAIL.store(settings.detail, std::sync::atomic::Ordering::Relaxed);
    DIFFICULTY.store(settings.difficulty, std::sync::atomic::Ordering::Relaxed);
    CONSOLE.store(settings.console, std::sync::atomic::Ordering::Relaxed);
    FPS.store(settings.fps, std::sync::atomic::Ordering::Relaxed);
    AA.store(settings.aa, std::sync::atomic::Ordering::Relaxed);
    VSYNC.store(settings.vsync, std::sync::atomic::Ordering::Relaxed);
    let present = crate::present_mode(crate::profiling(), vtime.relative_speed());
    let mode = if settings.fullscreen { bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Current) } else { bevy::window::WindowMode::Windowed };
    for mut w in &mut window {
        if w.mode != mode {
            w.mode = mode;
        }
        if w.present_mode != present {
            w.present_mode = present;
        }
    }
}

#[cfg(test)]
#[test]
fn master_volume_scales_every_channel_and_zero_mutes() {
    assert_eq!(mix(10, Some(10)), 1.0);
    assert_eq!(mix(5, Some(4)), 0.2);
    assert_eq!(mix(0, Some(10)), 0.0);
    assert_eq!(mix(7, None), 0.7);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_of_range_numbers_clamp_instead_of_wrapping() {
        // 256 and 300 would wrap to 0 and 44 through `as u8`; a negative or fractional value is not an unsigned integer: default.
        let s = Settings::from_json(&serde_json::json!({"master": 256, "music": 300, "effects": 11, "dialogue": -1, "aa": 4294967296u64, "detail": 1.5}));
        let d = Settings::default();
        assert_eq!((s.master, s.music, s.effects, s.dialogue, s.aa, s.detail), (10, 10, 10, d.dialogue, 2, d.detail));
        assert_eq!(Settings::from_json(&serde_json::json!({"master": 7})).master, 7);
    }

    #[test]
    fn the_player_name_is_read_as_a_typed_one_would_be() {
        assert_eq!(Settings::from_json(&serde_json::json!({"player_name": "  Bartholomew"})).player_name, "Bartholome");
        assert_eq!(Settings::from_json(&serde_json::json!({})).player_name, "", "an older settings file has none");
        assert_eq!(Settings::from_json(&serde_json::json!({"player_name": 5})).player_name, "");
    }

    /// #833 phase D: no `relay` key is the release's default, an empty one is off, and saving keeps that difference.
    #[test]
    fn the_relay_option_tells_the_default_from_off() {
        assert_eq!(Settings::from_json(&serde_json::json!({})).relay, None, "unset: the release's default");
        assert_eq!(Settings::from_json(&serde_json::json!({"relay": ""})).relay.as_deref(), Some(""), "empty: off");
        assert_eq!(Settings::from_json(&serde_json::json!({"relay": " relay.example.org:47625 "})).relay.as_deref(), Some("relay.example.org:47625"));
        assert_eq!(Settings::from_json(&serde_json::json!({"relay": 7})).relay, None, "a wrong type is unset");
        assert_eq!(Settings::from_json(&serde_json::json!({"relay": "x".repeat(400)})).relay.map(|r| r.len()), Some(MAX_RELAY));
        for relay in [None, Some(String::new()), Some("relay.example.org:47625".to_string())] {
            let s = Settings { relay: relay.clone(), ..Settings::default() };
            assert_eq!(Settings::from_json(&s.to_json()).relay, relay, "saved and read back");
        }
        assert!(Settings::default().to_json().get("relay").is_none(), "the default is not written");
    }

    /// Typing that leaves the box on the release's default (a space, a letter typed and taken back) keeps the option unset.
    #[test]
    fn typing_the_default_relay_keeps_it_unset() {
        let default = Some("relay.example.org:47625");
        assert_eq!(typed_relay("relay.example.org:47625 ", default), None);
        assert_eq!(typed_relay("relay.example.org:4762", default).as_deref(), Some("relay.example.org:4762"));
        assert_eq!(typed_relay("", default).as_deref(), Some(""), "emptied: off");
        assert_eq!(typed_relay("", None).as_deref(), Some(""), "no default: emptied is still off");
        assert_eq!(typed_relay("mine:1", None).as_deref(), Some("mine:1"));
    }

    #[test]
    fn graphics_defaults_are_not_written_and_round_trip() {
        let d = Settings::default();
        assert!(d.to_json().get("graphics").is_none(), "no graphics entry: the profile stays as authored and the Mods screen decides");
        assert_eq!(d.graphics_quality(), GraphicsQuality::High);
        assert!(!d.remaster_on(), "no entry: classic");
        assert_eq!(d.graphics_rows()[0].2, "Off");
        assert_eq!(d.graphics_rows().len(), 7);

        let mut s = d.clone();
        s.toggle_remaster(false);
        s.step(Setting::Group(GraphicsGroup::Lighting));
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.remaster, Some(true));
        assert_eq!(back.graphics, s.graphics);
        assert_eq!(back.graphics_quality(), GraphicsQuality::Custom);
        assert_eq!(back.graphics_rows()[1].2, "Custom");

        s.step(Setting::Quality);
        assert!(s.graphics.iter().all(|level| *level == GraphicsLevel::Low), "a preset sets every group");
        assert_eq!(Settings::from_json(&s.to_json()).graphics, [GraphicsLevel::Low; 5]);

        let preset = Settings::from_json(&serde_json::json!({"graphics": {"quality": "medium", "lighting": "low"}}));
        assert!(preset.graphics.iter().all(|level| *level == GraphicsLevel::Medium), "a preset wins over a stray group key");
        let one = Settings::from_json(&serde_json::json!({"graphics": {"crew": "low"}}));
        assert_eq!(one.graphics[GraphicsGroup::Crew as usize], GraphicsLevel::Low);
        assert_eq!(one.graphics[GraphicsGroup::Lighting as usize], GraphicsLevel::High);
        let unknown = Settings::from_json(&serde_json::json!({"graphics": {"quality": "ultra", "lighting": "low"}}));
        assert!(unknown.graphics.iter().all(|level| *level == GraphicsLevel::High));
        assert_eq!(Settings::from_json(&serde_json::json!({"graphics": {"remaster": false}})).remaster, Some(false));
        assert_eq!(Settings::from_json(&serde_json::json!({"graphics": {"remaster": "yes"}})).remaster, None);

        let mut restored = Settings { remaster: Some(true), ..Settings::default() };
        restored.graphics[GraphicsGroup::Volumes as usize] = GraphicsLevel::Low;
        restored.step(Setting::RestoreGraphics);
        assert_eq!(restored.remaster, Some(false));
        assert!(restored.graphics.iter().all(|level| *level == GraphicsLevel::High));
    }

    #[test]
    fn the_remaster_choice_updates_the_mod_only_when_it_is_set() {
        use crate::modding::Installed;
        let mut mods = vec![Installed { id: super::super::mods::REMASTER.into(), enabled: true, ..Installed::default() }];
        assert!(sync_remaster(&mut mods, None) && !mods[0].enabled, "no entry: classic, even if the mod was ticked");
        assert!(!sync_remaster(&mut mods, None), "already classic");
        assert!(sync_remaster(&mut mods, Some(true)) && mods[0].enabled);
        assert!(!sync_remaster(&mut mods, Some(true)), "already on: nothing to write");
        assert!(sync_remaster(&mut mods, Some(false)) && !mods[0].enabled);
        let mut other = vec![Installed { id: "speed".into(), enabled: true, ..Installed::default() }];
        assert!(!sync_remaster(&mut other, Some(true)) && other[0].enabled, "another mod is not the Remaster look");
    }

    #[test]
    fn comfort_defaults_are_not_written_and_round_trip() {
        let d = Settings::default();
        assert!(d.to_json().get("comfort").is_none(), "all on: the profile stays as authored");
        assert!(d.comfort_off().is_empty());
        assert_eq!(d.comfort_rows().len(), 5);
        assert!(d.comfort_rows().iter().all(|(_, _, value)| value == "On"));

        let mut s = d.clone();
        s.step(Setting::Comfort(ComfortToggle::Bloom));
        s.step(Setting::Comfort(ComfortToggle::Flashes));
        let saved = s.to_json();
        assert_eq!(saved["comfort"]["bloom"], serde_json::json!(false));
        assert_eq!(saved["comfort"]["flashes"], serde_json::json!(false));
        assert!(saved["comfort"].get("shake").is_none(), "an on toggle is not written");
        let back = Settings::from_json(&saved);
        assert_eq!(back.comfort, s.comfort);
        assert!(!back.comfort_on(ComfortToggle::Bloom) && back.comfort_on(ComfortToggle::Shake));

        s.step(Setting::RestoreComfort);
        assert!(s.comfort.iter().all(|on| *on));
        assert!(s.to_json().get("comfort").is_none());

        let odd = Settings::from_json(&serde_json::json!({"comfort": {"fringe": false, "bloom": "no"}}));
        assert!(!odd.comfort_on(ComfortToggle::Fringe));
        assert!(odd.comfort_on(ComfortToggle::Bloom), "a value that is not false stays on");
        assert_eq!(Settings::from_json(&serde_json::json!({})).comfort, [true; 5]);

        let mut kept = Settings::default();
        kept.step(Setting::Comfort(ComfortToggle::Shake));
        kept.step(Setting::RestoreGraphics);
        assert!(!kept.comfort_on(ComfortToggle::Shake), "restoring graphics does not turn comfort back on");
    }
}
