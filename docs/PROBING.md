# Finding out what a lamp understands

Govee's LAN API officially only switches a lamp on and off and sets its
brightness and color. Many lamps also accept, through the same API, the
packets that the Govee app sends over bluetooth (`ptReal`). That is how
this bridge controls scenes, segments and the separate lights of some
models without an API key or the cloud.

Which packets a model accepts isn't documented anywhere, and the lamp
doesn't answer them: the only way to know is to send a packet and look
at the lamp. This page describes how the support for the H16B0 and for
the separate lights of the H60B0 was worked out (by
[kaisengit](https://github.com/kaisengit), on their own lamps), so that
the same can be done for other models.

## The idea

A *probe* is a small script that sends one candidate packet at a time
and asks the person in front of the lamp what it did. The answers are
written to a file, and the next round of questions is based on them.
Three or four rounds of ten to twenty steps were enough for each feature.

`scripts/lanprobe.py` has the building blocks, and
`scripts/probe-example.py` is a round to copy:

```console
$ python3 scripts/probe-example.py --ip 192.168.1.50 --dry-run   # shows the packets, sends nothing
$ python3 scripts/probe-example.py --ip 192.168.1.50             # asks after every step
$ python3 scripts/probe-example.py --ip 192.168.1.50 --from 4    # repeats from step 4
```

It needs Python 3 and nothing else. govee2mqtt can keep running, but
don't control the lamp from Home Assistant or the app during a round.

## Where candidates come from

* **Packets of other models.** Govee reuses them. `src/lamp_parts.rs`
  and `src/lamp_painting.rs` have those that this bridge sends; the segment packets of the H7025 turned
  out to work on the H16B0 with one more mask byte.
* **Govee's scene catalog.** It is public and has the data of every
  scene of a model:
  `https://app2.govee.com/appsku/v1/light-effect-libraries?sku=<SKU>`.
  What differs between models is how that data is wrapped; see
  `ScenePrefixRules` in `src/ble.rs`.
* **Other projects**, for example
  [ha-govee-led-ble](https://github.com/teh-hippo/ha-govee-led-ble) and
  [AlgoClaw's notes](https://github.com/AlgoClaw/Govee), and for how
  scene data is wrapped per model
  [homeassistant-govee-lan-scenes](https://github.com/Coernel82/homeassistant-govee-lan-scenes),
  which says for each model what was seen on hardware. Much of what
  they list is marked as a guess, or is for another model. Treat it as a
  candidate, never as a fact.
* **A recording.** **Learn from the Govee app** on the bridge's web page shows what
  the device reports before and after a change in the app, and the commands of a
  Tap-to-Run that was saved meanwhile. Those are what the app itself sends, over
  Wi-Fi (`wifi`) and over Bluetooth (`bluetooth`). See
  [the FAQ](FAQ.md#the-govee-app-can-do-something-that-the-bridge-cant-how-can-i-help).
* **The app.** What it offers for the lamp says what must exist: if it
  can switch a ring off, there is a packet for that.

## Rules that made the answers usable

1. **One change per step.** If a step differs from a known one in two
   ways, the answer doesn't say which of them mattered.
2. **Start every step from the same look.** The example sets the lamp to
   white at 60 % and undoes segment brightness before each step. Steps
   that build on the one before say so (`reset=False`).
3. **Begin with a step that must work**, such as a plain color. If it
   does nothing, the lamp isn't reachable and the rest means nothing.
4. **Ask what is visible, not whether it worked.** "Which part is red,
   counted from where?" gets a better answer than "Is the bar red?", and
   it catches the cases nobody thought of.
5. **"Nothing happened" needs repeating.** The LAN API is UDP without an
   answer, and about 3 of 90 sends were lost during these probes. A packet
   that did nothing once was sent three more times before it was ruled
   out; one of them then worked every time.
6. **Find the layout with distinct colors.** One bit, then blocks of
   bits, each in its own color, tell which bit is which segment and in
   which direction they count. On the H16B0 the numbering doesn't follow
   the shape of the lamp.
7. **Compare with the app.** Set the same thing in the app and by packet;
   "looks like the app" is the goal, and differences are clues.
8. **Keep every run.** Each run writes a new file with the time in its
   name. Answers that only exist in a terminal are lost.
9. **Stay with packets that set a look.** Don't probe packets whose
   purpose is unknown and that might change settings of the lamp, such as
   its WiFi setup or firmware.

## From answers to code

* A part of a lamp is a row in the table of its model in
  `src/lamp_parts.rs`; a painting is in `src/lamp_painting.rs`. Each
  packet has a unit test with the exact bytes that the lamp reacted to
  (`segment_part_packets_are_pinned` and its neighbours).
* The entities follow from those tables in `src/hass_mqtt/`
  (`lamp_part.rs`, `vibrant.rs`, `enumerator.rs`). A new command topic
  goes through `src/hass_mqtt/command_routes.rs` and into
  `docs/MQTT_TOPICS.md`.
* How scenes are wrapped goes into `ScenePrefixRules` in `src/ble.rs`.
* `docs/FAQ.md` says what each model got.
* What a lamp does by itself belongs in the code as well as the packets:
  the H60B0 never lights all three of its lights, and a white sent to
  the whole lamp leaves only its lower light on. Probe the orders, not
  only the single commands.

The lamp reports only whether it is on, its brightness and its color.
Whatever else was set is known only because the bridge set it: the
entities show what was last asked for.

## What is known so far

All of these were confirmed on the device named; "relative" brightness
is that of a part relative to the lamp as a whole.

| Packet (`ptReal`) | Meaning | Confirmed on |
|---|---|---|
| `33 05 15 01 r g b 00 00 00 00 00 <mask>` | color of the segments in the mask | H7025 (2 mask bytes), H16B0 (3) |
| `33 05 15 02 <percent> <mask>` | relative brightness of segments | H7025, H16B0 |
| `33 05 15 01 ff ff ff <kelvin, 2 bytes> <r g b> <mask>` | color temperature of segments | H16B0 |
| `33 30 <part> <0/1>` | switch a part off or on | H60B0, H16B0 |
| `33 05 2c <part> 01 r g b 00 00 [mask]` | color of a part | H60B0 |
| `33 05 2c <part> 01 ff ff ff <kelvin, 2 bytes> [mask]` | color temperature of a part, 2700-6500 K | H60B0 |
| `33 05 2c <part> 02 <percent> [mask]` | relative brightness of a part | H60B0 |
| `33 05 2c 03 01 <kelvin, 2 bytes>` | color temperature of the lower light, which is white only | H60B0 |
| `33 05 2c 01 03 <percent>` | how fast the ripple light moves; 0 is still | H60B0 |
| `33 a3 <0/1>` | blend neighbouring segments ("Gradient") | H16B0 |
| `a3 ...` lines, then `33 05 04 <code, 2 bytes>` | scene data, then its selection; the H16B0 takes the catalog's data as it is, other models need it wrapped (`src/ble.rs`) | H16B0 |
| `a3 ...` lines of kind `03`, then `33 05 0a 84 03` | a painting ("Vibrant") | H16B0 |

Masks have the lowest bit first. Parts of the H60B0: 1 ripple light,
2 side light (with the mask `ff 00`), 3 lower light. Parts of the H16B0: 0 bar, 1 both rings,
2 lower ring; its segments are bits 0-7 for the bar, counted from its
bottom, 8-11 for the upper ring, which is below the bar, and 12-16 for
the lower ring. A painting of the H16B0 has 66 positions: 0-47 on the
bar, also from its bottom, 48-55 on the upper ring and 56-65 on the
lower ring.
