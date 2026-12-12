# Armed volcano islands (Island_Volcano_01..07)

Sources: the retail island world objects, the gun and bullet definitions they name, and the skirmish map files (Diablo Straight, Mousetrap) and missions 4, 7, 8 that place them.

- Each volcano has one to six lob mounts of the same gun (about one shot every 28 s, one shell per burst, muzzle speed 50, ranges 150 effective / 170 long / 200 maximum, wide yaw arc). Counts: volcano 1 has 6, 2 has 4, 7 has 4, 4 has 2, 3, 5 and 6 have 1. Volcano 1's six and volcano 4's two sit at one point.
- The shell is a lobbed magma bolt: lifetime 30 s, blast radius 40 growing over about 0.6 s, damage by material (wood 50-70, reinforced wood 40-60, iron 30-40, cloth 50-70, stone 1, dragon scale 5-15).
- The island has one 999-hit-point wooden section and an unset core strength (a placeholder, not a real value), so it behaves as indestructible in practice.
- The sound is `Volcano_Magma_FIRE01`; the island also hums a looping ambience (`docs/data-format.md`, island_sounds).

## Island and volcano AI (#955)

Ranges. Every range test below, and every captain's scan, measures the surface distance (centre distance less both bounding radii)
and accepts "less than or equal" (`geom::in_range`; the sight test moves onto it with #954); the one exception is the volcano's candidate test, a
centre distance. A body's bounding radius is its collision sphere's: the four armed asteroids set one in their collision data (10,
6.3, 6.5, 4.05); every other object takes half the diagonal of the box around all its model's vertices. That gives the volcanoes
R = 162.32, 113.01, 69.89, 130.11, 74.28, 70.35, 68.15 (volcanoes 1 to 7), as the import has them. The scan range of an island or base
is its class's default sight value (`Class::sight`): 3000 for most bases and dragon islands; 2000 for Island01-14, the icy islands,
the moon rock and Queen's Palace; 1000 for the dock buoy and the two medium armed asteroids; 500 for the large and small armed asteroids.
PROVISIONAL here: the remake centres a sphere without its own on the model box's centre, not on the object's position.

Think. Each island, base and volcano AI thinks every 0.5 s of game time (every 16th 0.033 s tick, the ships' `ThinkClock`), after a
start delay of 0.05 s x (its creation number mod 10, counted per AI kind: islands, volcanoes). PROVISIONAL: the remake counts only armed
islands. Neither AI tests its own visibility: a hidden island or volcano still thinks and fires (hiding only takes it out of
collision and out of other scans).

Islands and bases. The stance comes only from the map's `Setup Island`: Stance_Aggressive, Stance_Neutral, Stance_Dummy; without the
field the setup sets Aggressive (the default of an island no setup touches); any other text (the "AI STANCE" placeholder every shipped
plain island and volcano carries, mission 2's empty field, Defensive, a typo) means no scan at all, so the island never has a target and
never fires. Volcanoes have no stance. One think:
- Dummy clears the target (and every gun's) and stops. Otherwise nothing at all when no gun is alive.
- Neutral: candidates are ships, islands and bases, and dragons that hold this island as their target. Aggressive: ships, islands and
  bases, with no such test. Both keep the candidates hostile to the island's owner (the relation test, #940), drawn, not a fully
  cloaked ship its owner does not know, and alive (no nebula line test, as a captain's scan); the nearest within the scan range becomes the target, replacing the held one (with
  none, the held target stays: it is not dropped for distance). PROVISIONAL: a held target that is gone or dead is dropped.
- Then, with a held target: one that has turned friendly is cleared; else a friendly ship on the line from the island to it (the
  segment against friendly ships' bounding spheres) holds fire until the next think; else every gun takes the target and fires on its
  own range, arc and reload. PROVISIONAL: the guns skip a held target that is hidden or fully cloaked from the owner.
- Shot error: U(-1, 1) x 0.5 x the range band's deviation x F, F from the setup's 'Gunnery Level': Green 0.7, Average 0.4, Elite 0.1;
  missing, the "CREW SKILL LEVEL" placeholder or any other name 1.0. An island or base no setup touches has F = 0 (no error), in
  campaign and skirmish alike.

Since islands are candidates, an Aggressive base shoots at a hostile island or base in range, and a Neutral one answers an island that
targets it. A torpedo launcher given an island or base (a captain's or the player's target) fires at it like any gun, and the torpedo
flies to the island's position.

Volcanoes, every think, from the battle's random stream (one draw per value): candidates are ships of every owner within 4R of its
centre by centre distance (no inner limit), with no relation and no alive test; only the drawn test and the cloak test apply (a
volcano's owner is NO PLAYER, which knows no cloaked ship, so a fully cloaked ship is never a candidate; one still cloaking is). With
none, one draw u: u <= 0.01 aims at a ring point and fires, else nothing. With candidates, one draw picks one uniformly (not the
nearest), a second draw v: v <= 0.25 aims at that ship's position, else at a ring point. A ring point: one draw gives the radius
r = R + 3R x w, then a random direction (three draws uniform in -1..1, normalised); the offset is r times the direction's horizontal
part (so it may land inside R) from the centre, at height 0. To fire, the aim point goes to every gun of bank 0, each told to fire
when possible (the request lapses after 5 s, docs/re/gunnery.md#fire-request-time-out); each fires by its own reload once its turret
is on the point. Banks are numbered by the first appearance of the mount's bank label, so volcanoes 1, 2 and 7 (mounts on 6, 4 and 4
banks) only ever fire their first mount; volcano 4's two mounts share bank 0 and both fire; 3, 5 and 6 have one. The class's sight
value (400) plays no part. A volcano never stops firing. PROVISIONAL here: the gun still fires only at a point within its maximum range
(200) from the mount, as every gun does; whether the original's lob gun skips that test for a volcano is not settled, and with it most
ring points (out to 4R) are never fired at.

Remake: a volcano no `Setup Island` touches (every retail skirmish volcano and most mission ones) is NO PLAYER's and cannot be boarded,
so no captain takes it for a target. Its shells fight for its owner; like any shot they damage every island section they meet, whoever
owns it (#950), and burst where they come down through the aimed height. A volcano a `Setup Island` names (mission 8's island 355)
takes its owner, gunnery and combat strength like any base. The one armed base that stops firing with the stance table is mission 11's
pirate base (object 389, `Base_PirateMP_3`): its setup gives the placeholder.

## Armed asteroids (Asteroid_Large_Armed, Asteroid_Small_Armed)
From the retail data (not yet measured in play): the pirate asteroids of mission 11 (32 large ones along the "Armed Asteroid Belt") and
Convoy Raid (16 large ones) are island objects, not rocks: the island AI and custom info, the static-object collision, race pirate. A large one has two
guns, a 195-hit-point section and a core of 185; a small one has one gun and a 50-hit-point section. The importer now exports them like the bases
(`tools/export_bases.py`), so the setup rule of a mission (owner, gunnery level, stance, combat strength) arms them like any island. Mission 11 owns them
to the "Armed Asteroids" player, hides them until a speech line and allies that player with the human's ships for a while; Convoy Raid's belong to the
pirate base's player and fight for its side.
Mission 11 hides the asteroids until a speech line and reveals them with "Set Group/Unit Visibility"; hidden, they still think and fire
(#955), but collide with nothing. Gunnery level, stance and owner come from the setup rule like any island.
Damage (#950, movement.md "One hit routine"): a large or small armed asteroid's one section is vital to its survival, so once that section
is gone every further hit bleeds its core; at 0 it breaks up and leaves like a sinking ship and counts as a kill. Unchecked against play.
