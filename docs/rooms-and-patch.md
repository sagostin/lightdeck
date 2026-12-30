# Rooms, patch and groups

## Rooms

![The Rooms screen: the room drawn to scale with its fixtures, where each beam lands and two focus points](images/rooms.png)

Open **Rooms** to draw the spaces you light. A project can hold several rooms.

- **New room** creates a rectangle from the width and depth you enter (metres).
- Drag the purple **corners** to reshape the walls (snaps to 10 cm).
- **Double-click a wall's length label** to add a corner in the middle of that wall; **Alt-click a corner** to remove it.
- **Ceiling** is the room's height. It decides where [aimed](#aiming-where-the-light-lands) lights land.
- **Show on Live** picks which room the Live screen shows.

### Several areas on one plan

Live shows one room at a time. To see connected spaces together, such as a dance floor and a chill room, draw them as **one room** with the outer walls as its outline, and add the walls between them:

1. Double-click the length label of the wall the inner wall starts from, then the labels on either side of the new corner, so that wall has three new corners.
2. Drag the first and third to the same spot, where the inner wall meets the outer one.
3. Drag the middle one to where the inner wall ends. Stop short of the far side to leave a doorway.

Beams stop at inner walls like at any other. Mark each area with a [focus point](#focus-points), so effects can be centred there, and make a [fixture group](#fixture-groups) for its lights, so each area can have its own routes.

Use separate rooms when the spaces aren't connected, or when you'd rather target routes by room.

### Placing fixtures

Fixtures belong to one room (or none). On the Rooms screen:

- **Place** brings a fixture from the "not in this room" list into the room.
- Drag fixtures to position them.
- Select one to set **X**, **Y**, **Height** and **Facing** exactly. Facing is the compass direction it points in on the plan.

Positions matter: **node hop** moves to the nearest fixture in 3D (height included), **Spread** palettes order colours by position, and **waves** sweep across positions.

### Aiming: where the light lands

Lights (anything but lasers and fog) can also be aimed up or down. Under **Points**, choose:

| Points | Use for |
|---|---|
| **Not set** | The default. The map draws a direction only, and effects use where the fixture hangs. |
| **Down** | Downlights and pars pointing straight at the floor. |
| **Up** | Uplights washing the ceiling. |
| **Angled** | Anything in between: set the **Tilt** (below 0 points down, above 0 up). |

Once a fixture is aimed:

- **The map draws its footprint:** the area the beam lights, traced to the floor, the ceiling (dashed outline) or the first wall in the way. It's worked out from the height, facing, tilt, beam angle and the room's **ceiling** height. A dashed line runs from the fixture to the centre of its beam, and the panel says where that is ("Lands on the floor at 3.1, 2.3 m").
- **Effects use where the light lands**, not where the fixture hangs. Waves, palette spreads and rings, falloff from a focus point, twinkle clustering and node hop all work from each beam's centre. Two pars hung side by side, one pointing down and one thrown across the room, are treated as far apart, because that's how they look.
- **Beam (°)** sets the beam angle. It defaults to the fixture type's beam angle (set on **Fixture types**, and read from QLC+ files that give a lens angle), or 25° for pars, 15° for moving heads, 60° for strobes, 120° for Zigbee bulbs and 30° for anything else.

**Aim at** a focus point turns a fixture that isn't aimed to face it. For an aimed fixture it sets both facing and tilt, so the beam's centre lands on the floor at the point (or at the point's height, for fixtures standing on the floor). **Aim every fixture here at it** (on a selected focus point) does the same for the whole room.

### Focus points

A **focus point** is a spot effects can be centred on, such as the DJ booth or the middle of the dance floor. Each has a position, height, colour and **radius** (its area of influence).

- **+ Add** in the Focus points panel creates one in the middle of the room. Drag it on the map; select it and drag the outer handle to set the radius.
- **Aim every fixture here at it** turns every fixture in the room to face it.
- Routes pick a focus point with their **from** setting (see [Routes → Focus points](routes.md#focus-points)). Deleting a focus point resets any routes that used it to the centre of their targets.

Focus points appear on the Live map too.

## Patch

![The Patch screen: every fixture with its type, mode, output, address and room, and the fixture groups below](images/patch.png)

**Patch** lists every fixture instance.

| Column | Notes |
|---|---|
| Name | Your name for it |
| Type / Mode | Fixture type and its DMX mode |
| Output | An Art-Net output, or **Zigbee** |
| Address / device | DMX start address (1–512), or the Zigbee device |
| Ch | Number of channels |
| Room | Which room it's in |
| On | Disabled fixtures are sent their off values |

A red **!** next to the address means it overlaps another fixture on the same output or runs past channel 512.

### DMX addresses

A fixture's address is its **first** channel, and it uses the ones after it too. A 7-channel par at address 1 listens to channels 1–7, so the next free address is 8. Four of them go at 1, 8, 15 and 22.

Set the same address and mode on the fixture itself. Pars set to 1, 2, 3 and 4 would read each other's channels, and give odd colours, strobing or no light. Two fixtures at the same address do exactly the same thing. The order of the cables doesn't matter.

### Channels and manual control

Select a fixture to see its channels, grouped by projector for multi-head fixtures (Shared, Projector P1, Projector P2). Each row shows the live value and what that value does.

Moving a slider takes **manual control** of the channel. It's highlighted, and routes no longer change it until you click **Release** (or **Release all**, or the *Release N manual* button in the top bar). Manual values are also what [presets](control.md#presets) save.

### Limits

Click **Limits** on any channel to restrict it. Limits apply last, after routes, presets and manual sliders:

| Limit | Effect |
|---|---|
| Lock at | Always send this value |
| Range | Clamp into min–max. **max = now** sets the top to the current value. |
| Hold at least | A new value must last this long before it can change again (stops rapid flicker) |
| Random picks need tags | **Random value** routes only choose values carrying all these tags |

Limits belong to the fixture instance, not the type, so the same laser model can be calibrated differently in each venue.

## Fixture groups

The **Fixture groups** panel on Patch creates named sets of fixtures, like *Front pars* or *Ceiling bulbs*, to use as route and control targets.

- **New group**, then **Edit members** and click fixtures to add or remove them.
- **Add all** fills a group by fixture kind or by room.
- Each group has a colour, used for its chip in the route editor.

Deleting a fixture or group removes it from every route that used it.

## Art-Net outputs

![The Art-Net screen: two outputs with their IP addresses and universes, and a coloured map of the addresses in use](images/outputs.png)

**Art-Net** lists your outputs. Each one is one DMX universe on a node.

| Field | Notes |
|---|---|
| Send | Outputs start off, so nothing is sent until you're ready |
| IP | Send directly to the node's IP rather than broadcast where possible |
| Net / Subnet / Universe | Must match the node's settings; the resulting 15-bit port address is shown |

LightDeck sends every enabled output 40 times a second. The bar shows which addresses each fixture uses. Send errors appear here and as *Art-Net error* in the top bar.
