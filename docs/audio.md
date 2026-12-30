# Audio detection

Open **Audio** to choose the input and tune what LightDeck listens for.

![The Audio screen: the input on the left, the detection bands on the radar and spectrum, and a card of settings for each band](images/audio.png)

## Input

- **Device**: *System default* or a specific input. Click **Refresh** after plugging something in, or **Restart** if input stops.
- **Input gain**: adjust until the level meter peaks around three quarters on loud parts.
- **Global sensitivity**: nudges the hit sensitivity of every "sudden rises" band at once. 50% is neutral.

The status line shows the device and sample rate.

## Tempo and the beat

LightDeck finds the tempo from the first two bands (Kick and Bass by default). It needs about five seconds of a clear beat, and keeps time by itself through breakdowns. **Tempo** in the Input panel shows the BPM and how sure it is:

| State | Meaning |
|---|---|
| Locked | Following the beat |
| Holding | No clear beat (a breakdown, a gap, or a new tempo being checked): keeping the last tempo |
| Set by you | Running at the tempo you tapped, halved or doubled; no clear beat heard |
| Searching | No beat found yet; runs at 120 BPM until it finds one |

The beat dots in the top bar are dimmed unless the beat is locked.

- **Tap** (also in the top bar): tap on the beat, four times or more, to set the tempo and the timing. A pause of two seconds starts again.
- **Set the 1** (also in the top bar): press on the first beat of a bar. LightDeck hears beats but not where bars start, so do this once per track if you use *Bar* routes or the autopilot.
- **½×** and **2×**: halve or double the tempo. LightDeck looks between 70 and 180 BPM, and a slow track with a busy bassline can sound the same as one twice as fast.
- **Auto**: forget your tempo and follow the music.

Your tempo is kept until the music has clearly been at a different one for about eight seconds. The buttons need the audio input running. All five can be mapped to pads and keys on the [Control](control.md) screen.

### Reacting to music on this Mac

macOS doesn't let apps record other apps' audio directly. Install a free loopback driver such as **BlackHole**, create a Multi-Output Device in *Audio MIDI Setup* that sends to both your speakers and BlackHole, set it as the system output, then pick **BlackHole** as LightDeck's input.

## Rehearse with your own tracks

Play audio files into LightDeck instead of the live input, to tune bands and routes against the music you'll use. Click **Add music…** on the Audio screen and pick one or more files (MP3, M4A, FLAC, WAV, AIFF or Ogg). A player opens at the bottom of every screen, so you can watch the room plan on **Live** or change routes while a track plays.

- **Real lights stay dark.** Art-Net and Zigbee get what the Blackout button sends, while the screen shows the full show. The top bar says **Lights dark**. Click **Real lights off** to switch them on; it goes back to off for the next rehearsal.
- **Drag the slider** to hear a drop or a breakdown again. The beat takes a few seconds to lock on after a jump.
- **Pause** holds the levels where they are, so you can look at them. Tempo and learned rhythms carry on when you resume.
- **Volume** only changes the speakers. Detection always hears the file at full level.
- **Tracks** shows the playlist. Click a name to play it, or × to remove it.
- **End** clears the playlist and goes back to the live input, which isn't heard while rehearsing.

Files usually play louder than a mic or line input, so check **Input gain** again before a gig. The playlist isn't saved with the project.

## Detection bands

Each band listens to part of the frequency spectrum and produces two **sources** for routes:

- `<band>` (shown as *Kick hit*, etc.): fires on each detected hit.
- `<band>.level` (shown as *Kick level*): a smooth 0–1 level for modulation.

The defaults are:

| Band | Ranges | Hits on | Best used as |
|---|---|---|---|
| Kick | 35–150 Hz | Kick drum | Hits. Also drives the BPM and beat clock. |
| Bass | 60–250 Hz | Level crossing | Level |
| Snare | 150–250 Hz + 1.8–5 kHz | Sudden rises | Hits |
| Vocals | 300 Hz–3 kHz | Level crossing | Level |
| Hi-hat | 6–16 kHz | Sudden rises | Hits or level |

**The first two bands drive the BPM and beat clock**, the first most of all, so keep Kick first and Bass second. Use the ‹ › buttons on a band card to reorder.

### Editing bands on the spectrum

The spectrum shows live audio from 20 Hz to 20 kHz with each band's ranges drawn over it.

- Drag a range to move it; drag its edges to resize.
- The line inside a range shows the band's current level.
- Select a band to see its **trace** below: the detector value (solid) against the trigger threshold (dashed), with a mark at each hit. Tune until the marks land on the drum you want.

### The radar

The radar shows the same bands around a circle: frequency runs clockwise from 20 Hz to 20 kHz, and loudness runs outwards.

- **Click a band** (or its name below the radar) to select it. Where bands overlap, the selected one is on top.
- **The bright ring segment is the trigger.** The band's fill reaches it when a sound is strong enough to hit, and the band flashes on each hit. Drag the segment in to trigger more easily, or out for fewer hits. This sets *Hit sensitivity*, or the level line on level-crossing bands. With the segment focused, the arrow keys work too.
- **Drag the band** to move its range, or its edges to resize it.
- **The centre** shows the BPM, the beat and whether the [beat is locked](#tempo-and-the-beat).

**Arcs closing in from outside are expected hits.** LightDeck learns which sixteenths of the bar each band usually hits, and each arc lands on the trigger ring when the next hit is due. Fainter arcs are further away or less certain. The percentage by each name is how often the expected hits have been right lately, out of all hits and expected hits.

It takes two or three bars of a clear beat to learn a pattern, and about two to forget one that stops. Halving or doubling the tempo starts again; **Set the 1** keeps what's been learned. Routes fire on real hits unless you set them to [fire on expected ones](routes.md#firing-on-expected-hits).

### Band settings

| Setting | Notes |
|---|---|
| Ranges | One or more frequency ranges, each with a **weight**. **+ Add range** adds another (Snare uses its body plus its crack). |
| On / Muted | Muted bands report no level and no hits. You can also mute bands from MIDI or a key. |
| Hits on | **Kick drum** fires on kicks and ignores bass notes (see [Kick and bass](#kick-and-bass)). **Sudden rises** detects transients (other drums). **Level crossing** fires when the level passes a line you set (bass swells, vocals coming in). |
| Band gain | Boosts or cuts this band only |
| Hit sensitivity / Hit when level passes | Kick bands: how close to the usual kick a sound must come. Sudden-rise bands: how far above its recent average the band must jump. Level bands: the threshold line. |
| Min gap between hits | Stops double triggers |
| Level release | How quickly the level falls after a peak (higher is slower and smoother) |

### Kick and bass

Bass notes share the kick's frequencies, and each new note is a sudden rise. **Kick drum** detection tells them apart by loudness: it learns how high the kick has peaked over the last ten seconds, and hits when the band jumps to near that. In the trace, the solid line is the loudness and the dashed line is the level to pass.

- **Bass notes still get through?** Lower the kick's hit sensitivity. **Kicks are missed?** Raise it.
- Bass as loud as the kick can't always be told apart.
- After a cut to a much quieter track, it can take up to ten seconds to learn the new kick. In a breakdown longer than about ten seconds, bass notes may start to count.
- To react to every bass note, use a band set to *Sudden rises*.

Shows saved by older versions switch their Kick band to this when opened, unless it was set to listen only above 100 Hz.

### Adding bands

**Add band…** offers presets (Sub-bass, Kick, Bass, Snare, Clap, Vocals, Lead synth, Hi-hat, Cymbals and air), your own saved presets, or a blank custom band.

**Save as preset** on a band card saves it for every project. Your presets appear in the Input panel, where you can delete them, and they're included when you [export settings](projects-and-settings.md#app-settings).

### Tuning for a genre

**Tune for a genre…** under Global sensitivity sets up detection for a style of music: house, techno, trance, drum & bass, dubstep, hip-hop, reggaeton, pop, rock or ambient.

A genre is a complete band set. It has every band it uses, each with its detection mode, sensitivity, minimum gap, release and level line, plus the global sensitivity. Picking one never applies straight away; it shows a preview first:

- **What changes**, band by band (for example "release: 0.85 → 0.80"), which bands are added, and the global sensitivity.
- **Missing bands are always created.** If you've deleted bands, the genre puts the ones it uses back, the same way every time.
- **Kick moves first** if it isn't already, because the first band drives the beat clock.
- **Keep my frequency ranges and gains** (on by default) leaves the ranges and gains of bands you already have alone. They depend more on your room and microphone than on the music. Your band names, colours and muted bands are always kept.
- **Your other bands** (ones the genre doesn't use) are kept, and listed with how many routes and controls use them. Tick **Remove the bands … doesn't use** to remove them; any routes that used them are switched off and flagged on the Routes screen.

Click **Apply and replace these settings** (or **Apply** if nothing is overwritten), or **Cancel**. **Undo** next to the menu puts detection, and any routes that were switched off, back. When detection already matches a genre, the menu marks it **current**.

### Removing bands

Deleting a band switches off the routes that used it. Routes whose band no longer exists are highlighted on the Routes screen with a note to pick a new sound, and the Audio screen shows how many there are. Renaming a band only changes its display name, so routes keep working.

## Other sources

Routes can also use:

| Source | Kind |
|---|---|
| Beat | Hit on every beat |
| Bar (4 beats) | Hit every fourth beat |
| Overall level | Level |
| Energy (build/drop) | Level: short-term loudness against the long-term average, high on drops |
| Beat phase | Level: ramps once per beat |

## Tips

- Bands may overlap. Kick and Bass share the low end: Kick picks out the drum, Bass follows the level.
- If Snare fires on vocals, narrow it to its crack (about 1.8–5 kHz) or lower its sensitivity.
- If the BPM reads double or half, press **½×** or **2×**. If it keeps happening, check the Kick band is catching only kicks.
