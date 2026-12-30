# Set up a show from Claude Code or opencode

LightDeck has a built-in [MCP](https://modelcontextprotocol.io) server, so an AI client on the same computer can build a show in the project you have open: rooms, fixture types, fixtures and addresses, groups, routes, scenes and controls. You describe the space and the lights, or give it a rough sketch, and watch it appear.

## Connect

![The AI screen: the switch that lets AI clients connect, the setup command to copy, and prompts to start from](images/ai.png)

1. Open **AI** and tick **Allow AI clients on this computer**. It's off until you do.
2. Pick your client, press **Copy command** and run the command once in a terminal.
3. Start a new session in the client. LightDeck has to be running.

For any other client, use the address shown (`http://127.0.0.1:47810/mcp`, streamable HTTP) with the header `Authorization: Bearer <key>`.

## Ask for a show

The **AI** screen has prompts to copy for the common jobs: a whole show, a fixture type from its manual, new scenes, and the autopilot. **Fixture types** and **Scenes** have them too.

Say what you know and attach a sketch if you have one. For example:

> Here's a sketch of my house. It's about 40 by 25 feet with 8 foot ceilings. The dance floor is bottom left, the pool room is on the right, and the DJ booth is top middle. I have six Betopper LPC018 pars in 7-channel mode, on the floor pointing up, where I've marked X; here's the channel chart from the manual. We play house. Green, blue and gold. Start a new project, and give me scenes for warm-up, build, drop and breakdown, and a line check on keys 1 to 6.

It helps to give:

- **At least one real measurement**, so the sketch can be scaled.
- **Each light's make, model and DMX mode**, or the channel chart from its manual. If a channel chart is guessed, the lights may do the wrong thing.
- **Where the lights are** and which way they point.
- **The music, the colours, and what each area should feel like.**

Areas that are open to each other work best as one room with inner walls and a focus point for each area, because effects can then travel between them.

When it finishes, check the room against your sketch, set the DMX address it gives you on each light, and save with <kbd>Cmd</kbd>+<kbd>S</kbd>.

## What it can do

| | |
|---|---|
| Look | Read the show, any one thing in full (rooms as a text drawing), the scene blocks this rig can use, and a list of problems |
| Rooms | Add and reshape rooms of any outline, inner walls, ceilings, focus points |
| Fixtures | Add types from the library, a `.qxf` or `.lightdeck-fixture` file, or a manual's chart; improve the tags on a type; make starter looks for lasers; place, aim and address fixtures; make groups |
| Safety | Add limits, or make them tighter |
| Scenes | Tune detection for a genre, add palettes, make scenes from [blocks](scenes.md) or templates |
| Autopilot | Tag scenes for the parts of a track, and set how often to switch and what's allowed in each part |
| Routes and controls | Add any [route](routes.md), detection band, scene made of routes, and MIDI or keyboard mapping |
| Projects | Start an empty project (it refuses if you have unsaved changes) |

## What stays with you

An AI client can't:

- play scenes, switch the autopilot on or change its energy, or use the master or blackout;
- switch an Art-Net output on, or change one that's sending;
- loosen or remove a safety limit, take `blocked` off a value, or delete, re-address or change the mode of a fixture that has limits;
- save the project;
- read your Zigbee and MQTT settings.

**If an output is already sending, edits reach the real lights**: new fixtures on it respond at once, and changing the scene that's playing changes what you see. Switch the output off first if that matters.

Limits only help if they're right for your laser. Check every laser look by eye before anyone is in the room; see [laser safety](fixtures.md).

## Undo

Every change is listed on the **AI** screen, and **Undo last** takes back one at a time (up to 30). If you've edited the same part of the show since, it asks first, because your changes there would go too. You can also ask the client to undo, but it can't undo past your own edits. Opening another project clears the list.

Starting a new project isn't on that list. LightDeck first puts a copy of the show in the `backups` folder of its [data folder](projects-and-settings.md#where-data-lives); open it with **Open…** to go back.

## Security

The server only listens on this computer, and only answers requests that have the key. Web pages can't use it. Anyone with the key and access to your account on this computer can edit the open show, so treat the copied command like a password. **Make a new key** cuts off every client that has the old one.

What a client reads from the show goes to the AI service that client uses.

## If it doesn't connect

- **"Couldn't use port…"** on the AI screen: another program has the port. Choose another, press **Use this port**, and run the new command in your client.
- **Unauthorized (401):** the key has changed. Remove the server from your client and run the command again.
- **"LightDeck is still starting":** wait a moment and try again.
