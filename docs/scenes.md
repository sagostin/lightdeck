# Scenes and the autopilot

The **Scenes** screen is where a show's scenes are made, edited and played:

- **The autopilot bar** (top): switch the autopilot on, see which part of the track it hears, and hold a section by hand.
- **Your scenes** (left): click one to edit it; **Recall** plays it and **Stop** takes it off.
- **The selected scene** (right): its pads and autopilot tags, the blocks it's built from, and the rig in that scene. The same space shows **+ From template or AI…** and the autopilot **Settings**.

A scene is a **state of the whole rig** that one press switches to: every group in a look, with the routes you want running on top. For example, *Node mode*: pars on node hop to the kick with the wash routes off, lasers on a look tagged "node" with their rotation route on, fog off. Recall it from here, Live, or a pad or key, and every fixture changes together.

![The Scenes screen: the autopilot bar on top, the scene list on the left, and the selected scene on the right, with its blocks above the fixture groups it uses](images/scenes.png)

## The rig in this scene

Under its blocks, the scene page lists the parts of the rig the scene uses: **Whole rig** (routes aimed at everything), fixture groups, then fixtures that aren't in a group. **Show the whole rig** lists the rest too. For each one:

- **Look**: a saved look the fixtures sit in while the scene plays, picked from their fixture types' looks (from the pattern browser), listed under the pattern each was made on. Fixtures without that look are left alone.
- **Blocks**: the routes built from the scene's blocks. They're always on in this scene.
- **Routes**: the other routes aimed at it. Each is **On**, **Off** or **Leave** (stays as it was when the scene starts). On a playing scene, On and Off work straight away. Routes built for other scenes go off by themselves, so they're only listed with the whole rig.
- **Set values**: channel values captured from the rig, with **clear**.

Routes left alone **carry over** from whatever played before, so the same scene can look different each time. The page names them, and **Turn off in this scene** switches them all off for it.

Looks and set values sit **underneath** the routes. Routes still play on top (a rotation or strobe route over a laser look), and nothing needs releasing: the next scene takes over. That's the difference from a [preset](control.md#presets), whose values are manual overrides that win over routes until released.

**Capture the rig as it is now** is the quick way to make a scene: set things up live (switch routes on the Routes or Live screen, set channels on Patch, try looks in the pattern browser), then click it. The scene saves which routes are on and every value set by hand (plus the looks and values of the scene playing, if that's another one), gives those channels back so the scene holds them, and starts playing. Capture again to update it.

## Making scenes

- **+ New scene** starts a scene with one block (Colour hits). Set looks and routes for the rig, **Capture**, or add blocks.
- **+ From template or AI… → From a template** builds several scenes at once (below) for you to review and add. Template scenes are block scenes, so you edit them afterwards like any other.
- **+ From template or AI… → Ask the AI → New scenes** writes scenes from a description (below).

Scenes made by an AI design, or older shows, switch routes rather than having blocks. **Add blocks** on their page lets you build more for them.

**Duplicate** copies a scene to try a variation. The copy has its own blocks and routes, so editing it doesn't change the original. It starts with no pads and no autopilot tags, so the autopilot won't play it until you tag it.

### Blocks

Blocks build routes for a scene, so you don't need to make them on the Routes screen first. Each block drives something in time with the music. For each one, set:

- **speed**: slow, medium or fast. This sets wave length, fade and decay times, strobe rate, how often lasers change, and fog cooldown;
- **what it drives**: all colour fixtures, half A or B (two of your groups, or alternate fixtures), one of your groups, lasers or fog machines;
- **what triggers it**: a band's hits, every beat or every bar, or a level (energy, overall level, a band's level) for *Brightness follows*;
- **colours**: the calm or hot palette for the genre, or any of your palettes;
- **which looks** for lasers: any, calm or peak (your best-matching tag), or a specific tag;
- **Sections…**: when it plays and what changes per section (see [Sections](#sections)).

| Block | Drives | What it does |
|---|---|---|
| Colour hits | Colour fixtures | Each hit steps to the next palette colour at full brightness; rings out from the focus point |
| Colour changes | Colour fixtures | Colour moves on each hit (each bar by default) and leaves brightness to other blocks |
| Wave | Colour fixtures | A band of colour moves across the room with the beat |
| Sparkle | Colour fixtures | Random fixtures twinkle in palette colours |
| Flash on hit | Colour fixtures | Brightness jumps on each hit and fades back |
| Strobe | Colour fixtures | A strobe burst after each hit |
| Node hop | Colour fixtures | One fixture flashes per hit, hopping to a neighbour |
| Brightness follows | Colour fixtures | Brightness follows energy, overall level or a band's level |
| Laser looks | Lasers | Changes to a saved look, picked by tag |
| Fog burst | Fog | A short burst every few bars, at most one per 30–90 s depending on speed |

Blocks your rig can't drive (lasers without saved looks, no fog machine) are greyed out and skipped, with a note saying why. Each block becomes one route (more with per-section changes), named after the block and the scene, and grouped under the scene's name on the Routes screen. Edit them through the blocks; changes made to a block scene's routes on the Routes screen are replaced the next time its blocks change.

### Recalling and pads

**Recall** on a scene (here, on Live, or from a pad or key) turns its routes on and switches off routes built for other scenes. Routes you made by hand and set to **Leave** stay as they are. One scene plays at a time: the last one's looks and hand-set values go with it. A pad set to **While held** or **Toggle** goes back to the scene before when you let go or press it again. **+ MIDI pad** and **+ Key** on a scene add a control that recalls it and start Learn: press the pad or key. **Stop** ends the scene and the routes it turned on, and if the autopilot is running it pauses, as when you pick a scene. A scene put on by a held or toggled pad goes back to the one before instead.

## Sections

LightDeck hears four parts of a track, bar by bar (see [how it decides](#how-the-autopilot-hears-the-music)):

| Section | What it is |
|---|---|
| **Breakdown** | Quiet, or the kick has dropped out (intros, breakdowns, outros) |
| **Groove** | The steady main part with a kick |
| **Build** | Loudness rising towards a drop |
| **Drop** | The kick and bass come back after a break, or the music jumps in loudness |

Sections are used in three separate ways. They work together, and only the first one needs the autopilot:

| | Set on | What it does | Needs the autopilot on? |
|---|---|---|---|
| **Scene tags** ("Autopilot plays it in") | Each scene | Which scenes the autopilot may **switch to** for each section | Yes |
| **Block sections** (a block's **Sections…**) | Each block | What a scene **does** in each section: a block plays only in some sections, or with different settings in some | No: works for any scene that's playing, however it was picked |
| **Limits per section** (autopilot **Settings**) | The whole show | A brightness cap, and whether strobe and fog may run, in each section | No |

### Block sections: one scene that follows the track

Open a block's **Sections…**:

For laser looks, tick **follow the section** on a Laser looks block (or on a [Look route](routes.md#looks)) and tag your looks `breakdown` / `groove` / `build` / `drop` in the pattern browser: the route then picks looks for the section playing, and changes look when the section changes.

- **Plays in**: untick sections where the block should stay quiet. A strobe block that plays only in **Drop**, a slow wave that plays only in **Breakdown**.
- **Different in a section**: change the block's speed, sound, colours or laser looks for one section, and leave the rest as "same". For example, a Laser looks block on calm looks, but **peak looks, fast** in the drop; Colour hits on calm colours, but **hot colours** in the build and drop.

So one *Main* scene can carry a whole track: colour hits all the time, sparkle in the groove, energy-following brightness in the build, strobe and peak lasers in the drop. You can still have separate scenes and let the autopilot switch between them, or mix the two.

Under the hood a block with per-section changes becomes one route per changed section plus one for the rest, and each route runs only in its sections. Routes you make on the Routes screen can be limited to sections the same way, and AI designs use this too.

### Fades

A scene fades in while the one before it keeps running underneath, so chases and beats carry on through the change. In autopilot **Settings → Fades between scenes**:

| Setting | Default | |
|---|---|---|
| When the autopilot switches | 1 bar | Switches made in a drop cut instead |
| When you pick a scene | 1 s | Also when you stop one. Scenes tagged only *Drop*, and pads you hold (*While held*), cut |

**Fades in** on a scene's page gives that scene its own time, or a cut, whoever picks it (a pad you hold still cuts).

Brightness, colours and pan/tilt fade. Patterns, gobos, colour wheels and strobes can't be part-way, so they swap halfway through. Fog, and a strobe that stops, change at once. A channel you move during a fade is yours straight away, and Blackout never waits. Presets of hand-set values don't fade.

### Limits per section

Autopilot **Settings → Limits per section** sets, for each section, a **brightness cap** (applied like the master fader), and whether **strobe** routes and route-driven **fog** may run. They apply to every scene, autopilot on or off. Manual control is never limited: a fog pad you hold still fogs. **Suggested limits** gives strobe only in builds and drops, fog only in drops, and dimmer breakdowns; **No limits** clears them.

### Holding a section

The detection can miss a drop, or you may want the drop look early. **Hold a section** on the autopilot bar (or a pad with the *Hold a section* action, best as *While held*) plays as if that section were heard: block sections and limits switch at once, and the autopilot (when on) switches scenes on the next bar, even in silence. Click it again, or let go of the pad, to go back to what's heard.

## Autopilot

The autopilot plays your scenes for you. It switches to a scene tagged for the section it hears, on the bar, or straight away for a drop.

1. **Tag scenes**: on each scene, pick the sections under **Autopilot plays it in**. A scene can have several; untagged scenes are never picked (good for a blackout or test scene). Templates and AI designs come tagged. **Guess untagged scenes** (in Settings) tags them from their names ("Drop", "Chill", "Build up"…) or, failing that, from what they switch on.
2. **Switch it on** with **Off/On** on the autopilot bar, the switch next to the scenes on Live, or a pad or key with the *Autopilot on/off* action.

The bar shows what it hears, a loudness meter, the last 32 bars coloured by section, the scene playing and for how many bars, and why it last switched. Recall any scene yourself and the autopilot follows you, then pauses for a while (**resume** ends the pause early). It doesn't switch during silence.

### Steer it while it plays

These are on Live and on the autopilot bar. For pads and keys, use the *Steer the autopilot* action.

- **Next** goes to another scene straight away: one for the same section, or the nearest there is. It stays for that section, then the autopilot carries on. Next also ends a pause.
- **Stay** keeps the scene playing until you press it again. You can still press Next or pick scenes; it stays on those too. The dim before a drop is off meanwhile.
- **Not a drop** (or **build**, or **breakdown**) is for when it hears wrong. It goes back to the scene before, if that suits, and doesn't hear the same thing again for 8 bars. A real drop after a break still counts. For a drop it *missed*, hold the section instead.
- **Coming up** shows the next scene, in how many bars if the section goes on, and the scene for the section that usually follows. Scenes are picked ahead, so that's what will play. The ones played most recently wait their turn.

**Energy** turns the whole show down or up without editing scenes:

| Energy | Scenes change | Brightness | Strobe | |
|---|---|---|---|---|
| Chilled | Half as often | 60% | Off | Drops play groove scenes, if there are any |
| Easy | Less often | 80% | Only in drops | |
| **Normal** | As set below | As set up | As set up | |
| High | More often | As set up | As set up | |
| Full-on | Twice as often | As set up | As set up | Grooves play build scenes too |

Brightness and strobe follow the energy whatever plays, autopilot on or off, on top of the [limits per section](#limits-per-section). More energy never lifts a limit. The energy is saved with the project.

### When it switches

In **Settings → When to switch scenes**:

| Setting | Default | |
|---|---|---|
| Stay at least | 8 bars | A scene plays at least this long |
| A drop cuts in after | 2 bars | A drop can replace the scene sooner than that |
| Change scene anyway after | 32 bars | Move to another scene for the same section, for variety (0 = never) |
| …and at the start of a phrase | Every 8 bars | Those changes wait for the phrase to end, where the music usually changes too |
| After you pick a scene, wait | 60 s | How long it holds off after you recall a scene yourself |
| Before a drop, dim to | 40% | In a build, the lights fade over the last bar of a phrase and come back as the drop lands, or just after the beat if there isn't one (100% = off) |

**Phrases** are counted from what gives them away: a drop, or the kick stopping or coming back. Until then they follow the beat clock's bars, so **Set the 1** helps. The bar shows where you are ("Bar 5 of 8"). A new section never waits for a phrase, only changes for variety do.

LightDeck can't know which phrase ends in the drop, so a build longer than one phrase dips at each of them. The dim works only while the autopilot is on, not paused, and no section is held.

If no scene is tagged for a section, it uses the nearest one: a drop with no drop scene uses a build scene, a groove with no groove scene a breakdown scene, and so on. The bar says which sections have no scene.

### How the autopilot hears the music

Every beat, LightDeck listens to the kick (the band that detects kick drums, or else the first one on the [Audio](audio.md) screen), the low end, the highs and the overall loudness. It compares them with this music's own usual levels and kick pattern over the last few minutes, so quiet rooms, input gain and half-time beats don't matter.

- The kick or the bass has been gone for more than a bar: **breakdown**. A one-bar fill doesn't count.
- The highs or the loudness climb bar after bar: **build**. It takes about two or three bars to be sure.
- Kick and bass come back after a break, or everything gets clearly louder: **drop**, usually within a beat, and the autopilot doesn't wait for the next bar.
- A steady beat is a **groove**, however loud. A drop turns into one when it quietens down, after 16 bars, or after 32 if it's louder than the music before it.

If the next track is quieter and mixed differently, it can sound like a breakdown for about 15 bars; **hold a section** if you need to. After 8 seconds of silence, it starts afresh. Section detection always runs, so block sections and limits follow the music even with the autopilot off.

## Templates

**+ From template or AI… → From a template**, pick a template and optionally a genre, then **Build scenes**.

| Template | Scenes | Autopilot tags |
|---|---|---|
| Club night | Warm-up (slow wave, hi-hat sparkle), Build (colour each bar, energy lifts brightness), Drop (kick colour hits, snare strobe, peak laser looks, fog burst), Breakdown (lights breathe with vocals, drifting colour) | Warm-up: breakdown, groove · Build · Drop · Breakdown |
| Party | Groove (kick colour steps, sparkle), Peak (fast rings, node hop, strobe, fog) | Groove: everything but drops · Peak: drop |
| Chill / lounge | Glow and Drift: long fades and slow waves; no strobe or fog | Glow: breakdown · Drift: the rest |
| Test my rig | One scene: every group flashes on the kick, colour changes each bar, lasers change look. For checking patching and detection | none |

Templates read the rig:

- **Colour fixtures** are fixtures with brightness or colour channels, apart from lasers and fog. They're targeted with your fixture groups where those fit, and call-and-response effects use two of your groups as halves.
- **Lasers** are fixtures with saved looks. Templates use looks tagged `chill` or `peak` when you have them, otherwise any look.
- **Fog** gets short bursts on the drop, at most every 45 seconds.
- **Focus points** make waves and colour hits ripple out from the first focus point.
- **Genre** picks the palettes and, if you keep it in the review, the detection tuning. Drum & bass gets a slower strobe, and Ambient removes strobe entirely.

## Asking the AI

**+ From template or AI… → Ask the AI** has two jobs. Both need an AI provider (set one up on the **AI** screen).

![Asking the AI for new scenes: a brief, a genre, and the proposed scenes for review](images/scenes-add.png)

- **New scenes**: describe the night and pick a genre. The AI proposes detection tuning, palettes, routes grouped into scenes, and the scenes, tagged for the autopilot and using per-section routes where it suits (strobe only on drops, say).
- **Set up the autopilot**: the AI looks at what each of your scenes switches on and suggests scene tags, when to switch, and limits per section. You see the changes and **Apply** them; **Undo suggestion** puts things back.

## What the AI knows about your rig

The AI receives a description of the show and never the audio:

- Fixtures with their channel types and positions, fixture groups, rooms and focus points.
- Each fixture type's saved looks: tags, look sets and your rated looks.
- Detection bands, palettes, and existing routes, presets and controls.

The better that information is, the better the design. Before generating:

- **Name your groups** for how you'd talk about them ("Front pars", "Back wash", "Laser").
- **Add focus points**, such as the dance floor or DJ booth, so effects can ripple out from them.
- **Tag your laser looks** (`chill`, `peak`, `static`…) in the pattern browser. Look routes pick looks by tag.
- **Mark blocked values** on fixture types. [Limits](rooms-and-patch.md) still apply to everything the AI makes.

## Reviewing and adding

Templates and AI designs show what they'll add, with a checkbox per item; clicking a section heading ticks or unticks the whole section. LightDeck checks every reference first: unknown fixtures, groups and palettes are fixed or removed, routes that wouldn't reach any fixture are skipped, and anything fixed or skipped is listed.

**Add to show** adds what's ticked and opens the first new scene. Only the starting scene's routes are on. **Replace earlier generated designs** first removes routes and scenes from previous designs (templates or AI). Your own work is never removed. **Undo apply** puts the show back as it was before the last **Add to show**.

To refine an AI design, type a change under it, such as "fewer strobes", "laser only on drops" or "slower warm-up", and click **Refine**. The AI revises it and keeps the parts you didn't mention.

After adding scenes, map your controller with [Controller setup](control.md#controller-setup) on the Control screen: it maps what the show actually has, so a rig without a fog machine gets no fog pad.

## Genre presets

Tuning detection for a genre is on the [Audio](audio.md#tuning-for-a-genre) screen. The genre chosen when adding scenes styles the palettes, and the AI's design, for that music.

| Genre | BPM | Detection changes |
|---|---|---|
| House | 118–128 | Steady kick, softer snare, adds a Clap band |
| Techno | 125–140 | Tight kick, quick hats, vocals turned down |
| Trance | 132–142 | Adds a Lead synth band, vocals up |
| Drum & bass | 165–178 | Snare leads, short gaps for fast breaks, faster bass release |
| Dubstep / bass | 138–150 | Half-time snare, adds a Sub-bass band, bass level up |
| Hip-hop / R&B | 80–100 | Longer gaps, vocals up |
| Reggaeton / Latin | 88–102 | Dembow snare, adds a Clap band |
| Pop / Top 40 | 95–130 | Vocals up, balanced drums |
| Rock / live band | 100–170 | Real drums: lower cymbal sensitivity (Hi-hat renamed Cymbals) |
| Ambient / chill | 60–110 | Low sensitivity overall, slow release |

Each genre is a complete set: every band it uses with all its settings, created if missing. Your other bands, frequency ranges, gains, names and colours are kept unless you choose otherwise. Every value stays editable on the [Audio](audio.md) screen.

Each genre is a complete set: every band it uses with all its settings, created if missing. Your other bands, frequency ranges, gains, names and colours are kept unless you choose otherwise.

## AI cost and privacy

Each generation, refinement or autopilot suggestion is one request to your provider. With Claude models, LightDeck lets the model think before answering and allows up to 32,000 output tokens, so a design costs more than a fixture interpretation. The request contains the show description above, including fixture names and positions. It never contains audio or your API key, which goes only in the request header.
