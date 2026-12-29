# Sight range, visibility and line of sight

## Status

**Implemented (#954):** the human's interface and the computer's scans are separate tests. The interface test (§1) drives radar, star
map, world labels/reticles, world picking, context menus, Focus, Dock and the effects of unseen ships (§5); computer captains, island
and base AI, repair-dock scans and ships' guns use their own scan (§4). Script visibility and cloak rendering remain separate.

Camera visibility, gun range, script visibility, sight range and nebula occlusion are different things. Detection is not a camera-distance or radar-disk test.

Source: observed behaviour of the original game and its retail data files, described in our own words; the split and the numbers below
are from #954. Related: [docking-and-orders.md](docking-and-orders.md), [nebula-landmark.md](nebula-landmark.md), [starmap.md](starmap.md),
[cloaking.md](cloaking.md), [volcanoes.md](volcanoes.md).

## Distance rule

Every range test of a captain's scan, of an island or base AI, of the human's ship sight and of the island interface range uses
**surface distance**: the distance between the two collision bounding-sphere centres minus both radii, so a larger object is reached
from farther. This is 3D distance, so altitude matters. Scans accept a surface distance **at most** the range; the interface's tests
need it **strictly below**. The one centre-distance test is the volcano's ([volcanoes.md](volcanoes.md)).

## 1. The interface's sight test

Only the interface asks it: labels, radar, picking, the exhaust, wake, smoke, fire and carried effects of other ships, the camera
refocus, and the Dock and Focus items. The hull is drawn regardless (§5).

**Ships and animals.** With no primary ship, every object passes. A ship fully cloaked whose cloak list does not hold the human's side
(its hull is invisible to the human) does not. Otherwise the human's primary ship, then each other ship of the human's fleet (the
primary's owner), supplies a range: its current scan range (sight x lookout factor, the value its captain scans with, §3). The target
is seen when, for one of them, the surface distance is below that range and no nebula (§2) blocks the line. Allied fleets of other
players share nothing. There is no cinematic or briefing branch.

**Islands, bases and asteroids** skip the ship test. They are listed while their surface distance from the camera's focus object (the
object the camera follows, normally the selected or primary ship) is below **L = 500 + 500 x the draw-distance option** (0 gives 500,
1 gives 1000; the default is 1) and no occluder blocks the line from it. With no focus object they are always listed.

**Switches.** The list filter has two: the player's "show ship sight range" key (when on, no distance test, everything is listed; replay
playback turns it on) and a camera-based mode nothing in the game raises (off).

**Candidates.** The original gathers candidates in a sphere at the centre of the human's group of radius = the largest of (member's
distance from that centre + its scan range), or with no primary a sphere of radius 300 at the camera, plus a separate always-tested list.
The sphere always contains every member's own sight, so it never changes the result: it only bounds the work.

Remake: `environment::Sensors::sees_now`, re-tested once a second (§5). PROVISIONAL: the human's own fleet is exempt from the
cloak drop (a cloak's list loses its owner's side when it starts, [cloaking.md](cloaking.md), so the rule as read would take the
human's own cloaked ship out of its menus, picking and camera). The remake has no draw-distance option yet: `Sensors::
draw_distance` holds the retail default 1 (`scenery_range`). The "show ship sight range" key and replay's use of it are not built.

Retail ranges vary: the inspected ship catalogue includes 300, 400, 450, 500, 600, 800, 1000, 2000, 5000 and 10000 (including special/variant objects). AbandonedCamp and SmugglersCamp each specify 3000. Do not substitute one global range.

## 2. Occlusion: authored polygons, not island triangle raycasts

Occluders are islands and nebulae; each tests whether a line between two points is clear. Only the interface's tests (§1) ask them;
computer scans have no line test.

### Shipped island polygons are disabled

An island tests the horizontal game X/Y line against its authored occlusion polygon (WOT `Occlusion Polygon Point Count` and points, placed by the object's orientation and position); no polygon means clear. This is authored polygon geometry, **not the rendered mesh**.

- All **77 map-referenced scenery WOTs carrying `Occlusion Polygon Point Count`** have count **0**.
- The wider installed WOT catalogue scan also found no positive count among files carrying that field.
- Nonzero candidate point coordinates on AbandonedCamp/SmugglersCamp are unused because their count is zero.

No island mesh-based sensor blocking has been added. Physical collision/projectile blocking does not establish detection occlusion. Positive-count mod polygons are not yet exported/supported as a sensing feature.

### Nebula gate

A nebula blocks when occlusion is enabled and the two endpoints are not both inside (or both outside) the same cloud, or the line crosses its boundary polygon. Boundary and overlapping-cloud details are unverified.

The shared nebula gate:

- Obeys `Nebula Occlusion On/Off`.
- Rejects inside/outside pairs and segments crossing the boundary.
- Allows a segment wholly inside the same cloud; concave-cloud segments that exit/re-enter still block.
- Has no short-distance bypass (neither for nebulae nor for cloaked ships).
- Reads the nebulae from the battle's script, a campaign mission's or a skirmish map's alike (Border Dispute, Convoy Raid, Red Rover and Shadow Dance have occluding clouds). The crew's nebula and solar storm callouts read the same list.

Moving storms' sensor polygons still use the authored mission volumes rather than the live storm displacement. That and nested/overlapping clouds remain provisional; cloud energy/rule volumes and rendering are separate consumers.

## 3. Scan range

A ship's scan range = its WOT sight x its lookout factor. Retail saves store each computer ship's **scan range = WOT sight × its crew
factor** (a Barque's 500 as 575 / 687.5 / 737.5 with Green / Average / Elite generic crews), rewritten whenever its crew changes. Remake:
`environment::ScanFactor` (mission ships by crew level 1.15 / 1.30 / 1.40; every skirmish ship and the campaign player's ships by their
lookout post: sight x 1.125 with an empty post, x (1.075 + 0.05 x the lookout's spotting rating) with a lookout, a class with no lookout
post rated on its captain, see crew.md; scripted-map computer ships without crew data 1.35, PROVISIONAL). An island or base scans with its
class's sight.

## 4. Computer scans

Captains, island and base AI and the volcano use no sight test: candidates come from the world's lists by kind, then the filters:
relation, not script-hidden (render flag on), not fully cloaked from the scanner's side, alive; then the nearest by surface distance
within the scanner's **own** range (§3). No occlusion, no sharing with fleet mates. A captain's choice of target and its fallbacks
(a fleet mate's, an allied player's target) are in [movement.md](movement.md) "Computer captains".

Remake: `Sensors::in_scan(observer, target)` (captains' target and repair-dock scans, and the guns' contact list: a ship's guns fire
only at what its own scan reaches, PROVISIONAL); island and base AI scan in `combat::islands`, dragons in `dragons`.

`environment.rs::Sensors` is a snapshot taken each battle tick (and each frame for the interface): ship and object positions, collision
spheres, scan ranges, fleets, script/life state and cloak state. Ships use `Class::sphere`, its local centre transformed into world
space. Unarmed scenery without an exported sphere uses its world collision bounds (provisional), **not offshore dock-point distance**;
collider-free mod docks keep a dock-point bound so they remain usable.

### Script visibility

"Set Group/Unit Visibility" acts on every object of the group, ships, bases, islands and animals alike: it sets the render flag
(re-showing restarts its fade from 0, §5) and sets collision rejection to the opposite (hidden collides with nothing; shown collides
again). Every island, base, volcano and armed asteroid type names a collision part, so the switch always applies. Scans skip a hidden
object. A hidden object's own AI and guns still run, bases and islands included.

Remake: ships carry `MissionShip::visible` and a `collision::Ghost` marker; bases, islands and rocks the `Visibility` the rule sets, which
collision, scans and the island AI read; animals their own flag. Rules' unit/script visibility is never overwritten by the player's
detection: mission conditions still know about distant units.

## 5. What is drawn of an unseen ship

### The player's view: re-tested once a second, with a fade

The original keeps, for every object the interface may show, a **seen** flag and a **fade** value between 0 and 1. Both run on real
time (they go on while the game is paused or sped up).

- **Re-test.** On the first frame more than **1.0 s** after the previous re-test, every object the view holds loses its seen flag,
  then every candidate (§1) that passes the sight test (§1) is seen again. Objects that are neither seen nor fading are dropped from
  the view. A flag can force a re-test on the next frame.
- **Appearing.** An object with a collision sphere that comes into the world already in sight is seen at once with fade **1** (no
  fade-in, no wait for the re-test). An object made visible by a script starts again from fade 0.
- **Fade.** Every drawn frame the fade moves toward 1 while the object is seen and toward 0 while it is not, by **0.8 per real
  second**, held to [0, 1]. So it takes 1.25 s from 0 to 1, and as long from 1 to 0 after a loss. On a re-test frame an object that
  was in the view, or is seen again, takes no step that frame (its fade clock restarts).
- **Shown** = (seen, or fade above 0) and not script-hidden. An object therefore appears at the first re-test after it comes into
  sight (up to 1 s late) and stays shown for up to 1 s plus 1.25 s after it leaves sight.

Interface consumers (labels, reticles, radar contacts, picking, the camera refocus) and the effects below follow *shown*. The sight
test itself (Dock, Focus) is asked directly, and computer scans (§4) never read the view; neither waits for the re-test.

### Effects of a ship that is not shown

When a ship stops being shown, these of its own effects are switched off, and switched on again when it is shown:

- engine exhausts
- wakes
- damage-section smoke
- fires
- the other effects it carries (attached effects)

Not switched: one-shot effects (muzzle flashes, hits, shells).

A **line between two objects** (grapple and tow ropes) is drawn only while both ends are shown; an end with no drawable part counts as
shown.

**The hull mesh is not hidden by sight.** The ship draw only tests the camera frustum, script visibility and the model's own no-draw
flag. What makes an unseen ship look absent is the combination: no effects, no label, reticle or radar contact (§1), it cannot be
picked, and the camera leaves a focus it cannot see. At the widest battle zoom the view is about 550 units across, so a ship beyond a
typical sight range is off screen anyway.

Checked in the original: a computer Barque approaching an idle Man-O-War (sight 500) was not shown, effects off, at 583 units
centre distance and shown, effects on, at 573 units; a ship 1010-1043 units away stayed unshown for a minute, one 285 units away stayed
shown. In two approaches the fade read 0.57 and 0.67 one sample (of one per second) after the sighting and 1.0 one second later,
which fits 0.8 per second (both at most 0.8) but does not pin the rate. The rate, the 1.25 s fade-out after a loss, the instant full
fade on appearing and the rope rule are read, not checked by a value; so is the hull rule.

Remake: `environment::Sensors` keeps the player's view across snapshots (`advance_sightings`, once per frame after the snapshot,
real time): `player_sees` is *shown* as above and `sees_now` is the sight test of this frame. `mark_unseen_ship_effects` hides a
ship's non-transient effects (exhausts and their plumes and lights, smoke, fires, carried effects) and its wakes while `player_sees`
is false; the hull keeps drawing; grapple and tow lines need both ends shown. A sunk ship keeps its effects (the original's case is
not read). Not modelled: in the original an object dropped from the view while script-hidden keeps its last seen flag while it
stays out of the view.

## Validation

Unit tests (`environment::tests`, `ship::movement_tests`, `combat::islands`) cover the strict interface test and the inclusive scan,
surface versus centre distance and altitude, fleet sharing for the interface only, cloak knowledge, no primary, the island range by
draw-distance option and focus, a rule's hide and re-show, the captain's own range and its fleet and allied-player fallbacks, and hidden
bases (no scan, still firing). The `sight` smoke (`tools/smokes.sh sight`) checks the interface's contact and radar through out-of-range,
fleet-shared, unrelated-ally, cloaked and revealed states.

**Remaining:** the draw-distance option and the "show ship sight range" key, lost-contact memory, live moving-storm/overlap geometry,
and a check against original footage of the island listing distance.
