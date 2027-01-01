# Fixture types

A **fixture type** (profile) describes a kind of light: its channels, what each value range does, its modes, and its heads. You patch **fixtures** (instances) of a type on the [Patch](rooms-and-patch.md) screen.

Open **Fixture types** in the sidebar.

![The Fixture types screen: the types in this project on the left, and the selected laser's channels with their groups and blocked ranges](images/library.png)

## Importing from QLC+

Click **Import QLC+ .qxf** and pick one or more files. QLC+ keeps its fixtures in `~/Library/Application Support/QLC+/Fixtures/`, and its built-in library is inside the QLC+ app.

The importer:

- converts channels, value ranges, colours and modes;
- turns QLC+ **heads** into separate projectors (P1, P2…), which show up separately in Patch and Routes;
- maps QLC+ channel groups to LightDeck's (intensity, colour, pattern, beam, effect, mode…);
- adds starting tags: ranges labelled *auto* or *sound* on a mode channel, and *undefined*/*reserved* ranges, are tagged **blocked**; ranges marked lamp-off are tagged **off**; *dynamic…*, *static…* and *strobe* ranges get matching tags.

Always review the tags after importing; the heuristics are a starting point.

## From a manual, with AI

For fixtures without a QLC+ file, an [AI client](mcp.md) such as Claude Code or opencode can make the type from the manual. Connect it once, then click **✦ From a manual with AI**, **Copy prompt**, and paste it into your client along with the manual's DMX chart: a photo, a PDF, text, or an Open Fixture Library file. The type appears in the list for you to check against the real fixture.

**✦ Improve** on an existing type gives you a prompt for improving its channel types and tags. The client can't remove channels, ranges, or the `blocked` and `off` tags.

## Editing a fixture type

Select a type to edit its manufacturer, model and **kind** (laser, par, fog, moving head, strobe, zigbee, other). Under **Channels and tags**, click a channel to see its value ranges:

- **From / To / Label**: the range and what it does.
- **Colour**: shown for colour-preset ranges; effects use these to pick the nearest colour.
- **Tags**: free-form labels. Some tags have meaning to the engine:

| Tag | Effect |
|---|---|
| `blocked` | Never sent. If a route or slider asks for a blocked value, the nearest allowed value is used instead. |
| `off` | The value used for blackout and disabled fixtures. |
| anything else (`safe`, `peak`, `chill`, `large_projection`…) | Used to filter **Random value** routes and limits. |

The **group** of each channel matters too: *intensity* channels follow the master fader and blackout; *intensity* and *colour* channels are what effects drive.

**Beam** (next to the kind, for lights) is the beam angle used to draw where [aimed](rooms-and-patch.md#aiming-where-the-light-lands) fixtures of this type light. It's filled in from QLC+ files that give a lens angle. Leave it empty for the default for the kind.

**Export…** saves the fixture type, with its looks, as a `.lightdeck-fixture` file. **Import LightDeck fixture** brings types in from any of these:

- a `.lightdeck-fixture` file;
- a library export;
- a `.lightdeck` project (takes all of its types);
- a settings export (takes its library);
- JSON from older versions' **Copy JSON**.

If a type with the same id is already in the project, you choose: **Merge** it in (see below), **Add as copy**, or **Skip**.

## Fixture library

The library keeps fixture types and their looks for every project on this Mac. It's how you set up a laser's looks once and reuse them in every show.

Each project keeps **its own copy** of every type it uses. So a project file always works on its own (at a gig, offline, or sent to someone else), and changing the library never changes an existing show.

Switch the list at the top of **Fixture types** between **This project** and **Library**.

- **Save to library** (on a project's fixture type) adds it to the library, or updates the library's copy.
- **Add to this project** (on a library type) copies it into the current project.
- Each project type shows how it compares with the library, and a dot in the list means it's in the library (amber if they differ). For example: "2 looks only in the library · 1 only here · channels, tags or details differ". **Update from library** brings the library's version in.
- **Export whole library…** saves every type to one file. **Import into library** reads one back (or any of the files above).
- **New project** uses your library's version of the bundled starter types, so their looks come with them.

Copying in either direction **merges**:

- The fixture type itself (channels, ranges, tags, blocked values, modes, names) becomes the source's.
- New looks and look sets are added, and ones that exist on both sides take the source's version.
- Looks that only exist on the receiving side are **kept**. A venue's own looks survive an update from the library, and saving to the library never deletes looks other projects added there.

Per-venue calibration is not part of the fixture type, so it never goes to the library: limits (lock, range, hold, required tags), addresses and positions live on each patched fixture in the project.

Library types are edited in a project: add or open the type there, change it, then **Save to library**. The library is included in [settings export](projects-and-settings.md#app-settings).

## The pattern browser

![The pattern browser: a large value to step through, quick tags and a rating, and the looks saved so far](images/browser.png)

Lasers and effect fixtures have hundreds of values, most of which you'll never want. The pattern browser lets you step through them on the real fixture and catalogue the good ones.

1. Open a fixture type and click **Pattern browser**.
2. Pick the **channel** (e.g. *P1 Pattern*) and the patched fixture to **preview on**.
3. Step through values with `←` / `→` (hold `⇧` to jump by 10), or drag the slider.
4. Tag what you see with `1`–`7`: safe, chill, mid, peak, favourite, large projection, blocked. Type any other tag in **+ your own tag**; tags you've used before become one-click buttons.
5. Rate with `⇧1`–`⇧5`, and optionally name the value.
6. `↑` / `↓` jump between values you've already catalogued.

The catalogue on the right lists every tagged value. **Copy catalog to…** copies it to a matching channel, e.g. from P1 Pattern to P2 Pattern.

**Random value** routes pick from catalogued values first, weighted by rating, and only fall back to the channel's full range when nothing in the catalogue matches.

Preview takes manual control of the channels you touch; **Release preview** or leaving the tab releases them.

While the browser is open, it **takes over the preview fixture**: routes and the playing scene leave it alone (a **routes paused on …** tag shows this), so the fixture and every slider show only what you set there, even with the show running. Everything else keeps playing. Untick **pause routes on it** to see the fixture with the show on top, and leaving the pattern browser hands it back to the routes.

### Photographing the patterns with a webcam

`scripts/laser-scan.py` steps a laser through its patterns and photographs each one, so you (or an AI client that can see images) can name and tag them from the pictures. It runs from a copy of this repository and needs `ffmpeg`.

**Point the camera at the wall the laser lands on, from beside or behind the laser. A beam into the lens can destroy the camera.** Dim the room, keep people out of the beam, and stay by the laser's power switch.

1. Save the show and quit LightDeck, so only the scanner sends to the node. If the scan is cut off by a crash or a lost network, the node may hold its last values: use the laser's own switch.
2. Run a short test first, then the full scan (about 10 minutes):

   ```bash
   python3 scripts/laser-scan.py scan shows/my-show.lightdeck --values 0-10
   ```

3. Look through the numbered contact sheets in the new `laser-scans/` folder, and write what you see in a `notes.json` there: `[{"value": 21, "label": "Line", "tags": ["chill"], "rating": 4}]`.
4. `python3 scripts/laser-scan.py apply laser-scans/<folder> shows/my-show.lightdeck` makes a fixture file. Import it on **Fixture types** and choose **Merge**. Values you'd already catalogued stay as they are. With `--direct`, and LightDeck closed, it writes them into the show instead and keeps a copy of the files it changed.

`aim` takes one photo to check where the camera points, with the laser left alone. `cameras` lists the cameras for `--camera`. `--set p1_gallery=244` scans the animation gallery; those become looks, because the pattern needs that setting too. `--out` with an earlier folder carries on where it stopped. The scanner keeps to the show's blocked values and limits.

`motion` tests the channels that move a pattern: zoom, rotation, then position. It holds one pattern (an arrow, 75), tries still positions and both ends of each moving range, and saves `motion-01.jpg`… with a row of photos over time for each value. Position can push the beam to places the pattern scan never reached, so give it `--stay-in laser-scans/<folder>` with the camera in the same place: the laser goes off if light lands outside the area that scan covered. If lit equipment such as a mixer is at the bottom of the picture, add `--equipment-below 0.85` so its glints don't count. It only sees what the camera sees, so it doesn't replace a clear room.

### Looks: a pattern plus secondary options

Often a pattern only looks right with other settings: the beam gallery, a dynamic zoom, a rotation, a colour chase. A **look** saves them together as one option.

1. In the pattern browser, find the pattern.
2. In **Secondary options**, set the other channels on the same projector with their sliders. Tick the ones to keep; moving a slider ticks it automatically. A ticked channel is saved at the value it shows, 0 included. An unticked one isn't part of the look: it shows the fixture's live value (from routes, a scene, a pad or your sliders), and unticking gives the channel back to them. Leave on/off channels such as *P2 On/Off* unticked to switch them yourself, or tick one to make the look set it.
3. Name the look, add tags, pick sets and a rating, then click **Save look**.

To have [look routes that follow the section](routes.md#looks) use a look in some parts of a track, click **Sections** under the tags: `breakdown`, `groove`, `build`, `drop`.

Looks sit under the pattern they're built on. The panel on the right, **<channel> & looks**, lists the values you've catalogued on the channel you're browsing, with the looks built on each value folded out underneath (▾ / ▸ hides or shows them). Values your looks use but you haven't catalogued are listed too, and looks built on another channel (say the gallery, while you browse patterns) sit at the bottom under **Looks built on other channels**, grouped by value; click one of those values to browse it. Click a value to browse it, or a look to edit it. Clicking a look **edits** it: the browser switches to the look's main channel (its pattern channel), sets every channel in the look, lets go of channels the previous look set, and previews it on the fixture, and its name, tags, sets and rating load into the form, where changes save straight away. Change channels or motions, then click **Update look** to save them into it (it reads **Update look •** while there are unsaved channel changes, and **Saved** when there are none), or **Save as new** to keep both. A look belongs to the main value it was made on: if you step to another value while editing, **Update look** turns off and **Save as new** makes a look on the new value with the same secondary options, leaving the original as it was (name, tag and rating changes then go to the new look too). **Back to …** returns to the look's own value. **New look** clears the form and keeps the options set now. Click the selected look again (or **Deselect**) to deselect it: the form clears and its secondary options are unticked and handed back, while you stay on the same pattern value. Routes apply looks with the [Look action](routes.md#looks).

### Moving channels (motions)

Any channel in a look, including the pattern itself, can **move** instead of holding one value. Each secondary option has a dropdown next to its name (and the pattern has one under its slider): leave it on **Fixed**, or choose how it moves. Its settings open right under the row:

| Motion | What it does |
|---|---|
| Sweep | Glides through the ranges: there and back, up then jump, down then jump, or smooth (sine) |
| Step | Jumps through the ranges by a step size |
| Random (seeded) | Jumps to random values in the ranges. The **seed** makes it repeatable: the same seed always plays the same sequence. **New seed** tries another. |
| List of values | Plays your own list in order (**from catalogue** fills it with your catalogued values) |
| Catalogued values | Plays the catalogued values that carry the chosen tags, in order: your known patterns as an animation |
| Follow audio level | Moves through the ranges with a sound's level: **one band** (Kick, Bass, Vocals… whichever bands you set up on the Audio screen) or **the whole track** (overall level, energy, beat phase). Silent is the bottom of the range, full the top |

- **Timing:** every N **beats** (locked to the BPM), every N **seconds**, or every N **route hits** (each time the Look route fires).
- **Ranges:** you can give several, and they're played in order as if they were one long range. The chips under the ranges add a capability range in one click (e.g. *Dynamic zoom in*), or **all usable** adds every range that isn't blocked.

While any channel is moving, the browser previews the whole look live on the fixture. Saved looks keep their motions, and the Patterns tab shows moving channels with ⟳.

Because everything runs from the beat, the hit count or the seed, motions are predictable: a look plays the same way each time it's triggered.

## Patterns tab: looks, sets and defaults

The **Patterns** tab manages every look on a fixture type.

- **Looks:** each row has the name, its projector, **ⓘ** (hover for the channel list, click to show each channel's value or motion), rating and **Preview**. Tags and sets are on the second line; a set with ✓ is on. The **⋯** menu has Keep (for defaults), Duplicate, Show channels and Delete. Filter by *Yours* / *Defaults*, by set, or by search.
- **Sets:** named groups of looks such as *Chill*, *Build*, *Drop*. A look can be in several sets. Sets are matched by name, so a *Drop* set on the laser and a *Drop* set on another fixture type work together in one route.
- **Default looks:** **Generate defaults** creates starter looks from the fixture's own pattern ranges (a few values spread through each usable range, per projector), tagged `default`. **Regenerate** replaces only those, never your own looks. **Keep** turns a default into one of yours so it survives regeneration. Routes can include or leave out defaults.

## Laser safety and low ceilings

Many lasers' built-in sound modes project a full square that hits a low ceiling, and they ignore size and position channels in those modes. To keep everything below the ceiling, run the laser in **DMX manual** and let LightDeck choose patterns inside a safe area:

1. **Lock the mode.** In Patch, open the laser's *Mode* channel → **Limits** → **Lock at** a DMX-manual value (the starter show locks it at 50). The auto and sound ranges are also tagged `blocked`.
2. **Set the clipping window.** On lasers like the L2600, *P1 Out-of-bounds* in its *Blanking* range (200–255) blanks anything outside a window. Use a **Range** limit to keep it there.
3. **Clamp size and position.** Give *P1 Size X/Y* a **Range** limit inside the static range (e.g. 20–95), and give *P1 Position Y* a range that shifts the image down. Block the *dynamic move up* range with a `blocked` tag.
4. **Calibrate.** With a test pattern showing, adjust those limits until nothing reaches the ceiling. The **max = now** button sets a range's top to the current value.
5. **Catalogue safe patterns** with the pattern browser, tagging them `safe`, then give *P1 Pattern* a limit that requires the `safe` tag. Random routes then only use those.
6. Repeat for P2.

Limits apply after routes, presets and sliders, so nothing can push the laser outside them.
