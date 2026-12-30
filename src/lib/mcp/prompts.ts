// Ready-made requests to paste into an AI client that's connected to LightDeck.
export const PROMPTS = {
  show: `Use the lightdeck tools to set up a show from the sketch I'm attaching. Start by reading the show that's open.
The space: [size, ceiling height, what each area is]
The lights: [make, model and DMX mode of each, where they are; attach the manual's channel chart]
The music and mood: [e.g. house; green and gold; calm in the lounge]
I want scenes for warm-up, build, drop and breakdown, each area with its own character. Check it when you're done, then tell me the DMX address to set on each light and anything you assumed.`,
  chart: `Use the lightdeck tools to add a fixture type from the DMX chart I'm attaching. Make a mode for each channel mode in the chart, tag built-in auto and sound programs and reserved ranges as blocked, and tell me about anything the chart leaves unclear.
The fixture: [make and model]`,
  retag: (type: string) => `Use the lightdeck tools to improve the fixture type "${type}" in the open project. Check what each channel does and the labels and tags of its value ranges, especially blocked, off, static, dynamic and large_projection. Ask me for the manual if you need it, and tell me what you changed.`,
  scenes: `Use the lightdeck tools to add scenes to the show that's open. Read the show and the scene blocks first.
What I want: [e.g. a Friday club night that starts mellow and peaks around midnight, laser on drops only]
The music: [genre]
Cover breakdown, groove, build and drop, and set the autopilot up to suit.`,
  autopilot: `Use the lightdeck tools to set up the autopilot for the scenes I have. Look at what each scene switches on, tag it with the parts of a track it suits, and choose how often to switch and what's allowed in each part. Tell me what you changed and why.
The night: [music and mood]`,
};
