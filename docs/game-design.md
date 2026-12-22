# Iron Meridian: Game Design Document

*Working title. Personal project, not for public release. Living document: decisions get updated here as they change.*

---

## 1. Vision

A real-time strategy game in a dieselpunk alternate 1930s. It takes the faction identity of Command & Conquer, the asymmetry of StarCraft, the economic depth of Age of Empires and the squad-and-cover combat of Dawn of War. Later it adds Battlezone's "step into the war yourself" commander mode. It is built on a custom engine meant to look stunning on high-end PCs.

**One-line pitch:** *Three rival technologies fight over a world that took a different turn in 1919. You command the war from above, and when it matters you take the controls yourself.*

## 2. Design pillars

Every feature is judged against these. If a feature fails a pillar, it is cut or reworked.

1. **Decisions over chores.** Skill comes from positioning, timing, composition and map control, not clicks per minute. Anything repetitive is automated or removed.
2. **Factions that play differently.** Each faction has its own economy mechanic, its own way of moving across the map and its own win pattern, not just different stats.
3. **Readable at a glance.** Any unit can be identified by its silhouette at game camera height. Effects never hide the battlefield. Readability beats detail.
4. **Fight over the map.** Territory and capture points pull armies out to fight. Turtling and single all-in rushes are weak by design.
5. **Spectacle that serves play.** The graphics budget goes to things that make combat read better and feel heavier: smoke, muzzle flash, deforming terrain, lighting. It never goes to visual noise.

## 3. What we learned from the classics

| Source | We keep | We fix |
|---|---|---|
| Command & Conquer | Strong faction personality, fast readable fights, a harvester-style economy | Tank rushes winning games, poor pathfinding |
| StarCraft | Real asymmetry, clear silhouettes, replays, skill ceiling | Interface-management skill (APM) as the main skill, harshness for new players |
| Age of Empires | Economy depth, civilisation flavour, the counter triangle | Idle-worker chores, slow openings, samey factions |
| Dawn of War | Squads, cover, morale, capture points, synced kill animations | DoW2's very small unit counts (for some players) |
| Battlezone | Being the commander on the ground | Awkward mode switching, weak AI for the units you aren't driving |

## 4. Setting

**An alternate history split off in 1919.** The Great War ended without a settlement. Three technologies, and the powers built around them, now compete for the resources that run them.

One world, three tech paths. This keeps the art coherent while each faction still looks very different.

### Factions

| | **Diesel Bloc** | **Ether Union** | **Steam Old Guard** |
|---|---|---|---|
| Motto | "Ten more by Friday." | "Be elsewhere." | "Mended, and returned to duty." |
| Who they are | War factories that never stopped, and became a country | The engineers who left, and took the electricity with them | The old empire, still turning up for work |
| Fantasy | Industrial mass, armour, artillery | Fragile, fast, advanced: arc weapons, shields, teleport relays | Old empire, brass and steam, airships, hard to kill |
| Real-world references | Soviet and German heavy industry, interwar tank prototypes | Art Deco, Tesla-era electrical engineering, Streamline Moderne | Victorian and Edwardian engineering, landships, dreadnoughts |
| Shape language | Blocky, wedges, low and wide | Curves, vertical fins, glass and coils | Round, riveted, tall smokestacks |
| Economy mechanic | **Refineries.** Raw fuel is harvested, then refined. Slow to start, then snowballs. | **Power grid.** Pylons generate power and set where you can build. Cut the grid and production stalls. | **Salvage.** Wrecks from both sides are reclaimed. Rewards fighting and field repair. |
| Play style | Slow, unstoppable pushes; strong in long games | Hit-and-run, map control, flanking via relays | Attrition, veterancy (survivors grow stronger), repairing in the field |
| Weakness | Mobility, early game | Losing the grid, losing units it can't afford to lose | Burst damage, needs fights to happen |

### Identities

Each side's screens, posters and signs come from one kind of period print. Players should know whose screen it is from across the room.

| | **Diesel Bloc** | **Ether Union** | **Steam Old Guard** |
|---|---|---|---|
| Print | Factory poster: flat ink, halftone, crooked cards | Art Deco airbrush: glow, rays, arches | Banknote engraving: fine lines, borders, laurels |
| Colours | Soot `#17160f`, Sulphur `#f2c511`, Newsprint `#efe6cc`, Olive `#6f7440` | Aubergine `#1b0d2e`, Violet `#5a2a86`, Plasma `#f0a6cb`, Pearl `#ffeef2`, Arc mint `#9dffe6` | Prussian `#12344a`, Brass `#d9a441`, Vellum `#f3ead2`, Mahogany `#6b4527` |
| Letters | Dela Gothic One, Archivo Narrow | Limelight, Josefin Sans | Diplomata SC, IM Fell Double Pica, IM Fell English SC |
| Emblem | A fuel drop in an octagonal nut | A pylon throwing rays | A crowned wheel in laurel |
| The battle screen is built around | The production line | The power grid | Salvage and veterans |
| How they fight | One road, one column, everything on it | Quick, thin and on your flank | By refusing to leave |
| Loses to | Anyone who hits early, or goes around | One broken pylon | One very large bang |

A fourth faction (occult or biomechanical) is a parked idea, considered only after the first three are fun and balanced.

## 5. Core gameplay

### Core loop
Secure territory, gain income, build and upgrade forces, fight for more territory, until victory.

### Resources
- **Fuel:** the shared main resource, gathered by each faction in its own way (see the economy mechanics above).
- **Command Points:** come from holding capture points on the map. They fund advanced units and abilities, which drives map control.
- **Supply cap:** the army-size limit, raised by holding territory rather than by building supply depots. This makes territory matter more.

Workers are automated: idle workers find their own work, and rally and gather loops are set once.

### Units
- **Infantry squads** (Dawn of War style): one unit made up of several soldiers. They have morale, use cover, can be reinforced in the field, and gain veterancy.
- **Vehicles and walkers:** the main fighting force and the stars of the art. Armour is directional, so hits to the front, side and rear do different damage.
- **Aircraft:** limited in number. Airships and fighters are strong but costly to keep.
- **Commander unit:** one hero vehicle per player. It has strong abilities and is the unit you will later possess (section 7).

Target scale: about 100–200 controllable units per player, and up to around 2,000 simulated entities on a map (including projectiles and wrecks).

### Combat systems
- **Counter triangle:** infantry beat artillery and support, vehicles beat infantry, anti-armour beats vehicles, with each faction having its own twist.
- **Cover:** light and heavy cover, provided by terrain, buildings and wrecks. Cover can be destroyed.
- **Morale:** suppression slows squads and breaks their formation. Units with broken morale retreat instead of dying to the last man.
- **Destructible, deforming terrain:** shell craters become new cover. Buildings collapse.
- **Line of sight and fog of war:** height gives a vision advantage, and smoke blocks vision.

### Maps
- Capture points spread across the map, with a few high-value objectives such as an oil field, a rail junction or a power station.
- Ground types, terrain height and choke points matter.
- Game modes: skirmish against AI, then multiplayer (1v1 and 2v2), then a campaign.

## 6. Controls and UX

- Unlimited selection, smart control groups, and orders that queue with Shift.
- **Grid hotkeys**: the same key layout for every unit. All keys can be rebound from day one.
- Formation move, attack-move, retreat (squads fall back to the nearest base), and a shared reinforce key.
- Inputs respond within one frame. Feedback (sound, visual pulse) is immediate.

## 7. The hybrid mode: Commander Possession (Phase 5)

- At any time you can take direct control of your commander unit in third or first person, steering, aiming and firing yourself.
- While you are on the ground, your army runs its last orders and its AI. You can give a short list of quick orders through a radial menu.
- **The architecture supports this from day one:** every unit takes input from a controller, which can be either the AI or the player.
- Balance rule: a possessed commander should be *better* in a skilled player's hands, but never so strong that you must stay in it. The RTS layer stays the main game.

## 8. UI direction

Aim: as responsive and slick as Amplitude Studios' interfaces, adapted for an RTS.

- **In a match:** a thin HUD around the screen edges: minimap, command card, selection panel, resources. Other information appears on the battlefield itself (health bars, order lines, capture rings).
- **Outside a match** (menu, faction select, tech tree, campaign map, army builder, post-match stats): the full treatment, with layered panels, motion and depth.
- **Tooltips inside tooltips:** hover a term inside a tooltip to open its explanation.
- **Motion:** every panel and widget animates in and out with springs and easing (150–250 ms). Animations never delay an input taking effect.
- **Faction skins:** every side shares one layout (resources on top, map bottom left, the selection along the bottom, groups bottom right) and dresses it in its own print, as in section 4.
- **Red only ever means the enemy or danger**, on every side's screen.

## 9. Art direction

- **Look: real surfaces, exaggerated shapes.** Metal, mud, cloth and light are as real as we can make them. What tells a unit apart is oversized: the gun, the turret, the helmet, the exhausts. Chosen from four looks compared in `art/concepts/looks`.
  - Exaggerate one or two things on each unit, by a quarter to a half. Everything else keeps its real proportions.
  - Detail is made of things with a purpose: bolts hold plates, cables run to lamps, dirt gathers where it would.
  - Not toys or tabletop pieces: no bases, no tilt-shift blur, no clean plastic.
- **Scale comes from the horizon.** Wrecks of giant machines lie far off on every map, much bigger than anything that fights there.
- **Readability rules** (checked by tooling):
  - every unit passes a silhouette test at game camera height
  - every unit has a team-colour mask
  - the brightness range of effects is capped so they never hide units
- **Infantry read by squad and outline.** Vehicles, walkers and buildings get the finest detail.
- **Each faction's palette:** 3–5 colours plus a team-colour slot, written down in its style guide.

### Art pipeline
1. **Historical moodboards → written style guide → Blender blockouts → AI concept passes** (blockout depth and line images fed through ControlNet in ComfyUI).
2. **2D production made with AI** in local ComfyUI: icons, UI art, portraits, textures. A small style model (LoRA) is trained on the approved outputs so the style stays consistent.
3. **3D production:**
   - Units: scripts that build each one in Blender from shared shapes and paints, then bake it down to a mesh, bones and textures (`art/figures`).
   - Props and buildings: image-to-3D, then retopology and re-baking.
   - Environment: CC0 assets (Poly Haven, ambientCG, Kenney, Quaternius).
4. **Animation:** Mixamo or Quaternius bases for infantry. Procedural motion for vehicles (treads, suspension, recoil, turret tracking).
5. **VFX:** made in our own in-engine particle editor.

## 10. Audio (placeholder)

- Diesel engines, steam hiss and electrical crackle tell you which faction you hear, even off-screen.
- Unit voice lines (AI text-to-speech is acceptable).
- Music: era-flavoured: industrial percussion, brass, early electronics.

## 11. Scope and phases

| Phase | Goal | Done when |
|---|---|---|
| 0. Design | This document and the architecture document | Pillars, factions and loop agreed |
| 1. Engine skeleton | Window, Vulkan, camera, terrain, fixed-tick simulation, ECS | You can fly over 3D terrain at 144+ fps |
| 2. RTS prototype | Select, move, attack, flow-field pathfinding, placeholder cubes | **Moving and fighting with units feels good** |
| 3. Core loop | Economy, building, production, capture points, skirmish AI | A full match against the AI is playable |
| 4. Vertical slice | Diesel Bloc at final quality: art, VFX, audio, renderer features | One screenshot that sells the game |
| 5. Expand | Factions 2 and 3, lockstep multiplayer, commander possession | Playable alpha |
| 6. Content | Campaign, maps, balance, polish | "Done" |

**Rule: grey boxes until Phase 2 is fun.** No production art before that.

## 12. Open design questions

- Exact unit roster for each faction (started in Phase 3).
- Campaign structure: linear missions, or a strategic map between battles?
- How much micro does the commander's ability set demand?
- Win conditions besides destroying the enemy (for example a victory-point tug of war, as in DoW and Company of Heroes).
