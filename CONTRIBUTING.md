# Contributing

Thank you for helping. A report from someone who owns the device is worth as much
as code: this fork has few devices to test on.

* **Something doesn't work, or you can try a change:**
  [report it](README.md#something-not-working-report-it), or pick a row from
  [TESTING.md](TESTING.md).
* **You want to change the code:** open a pull request against `main`. Small ones
  are easier to take. For something large, open an issue first.

## Pull requests

* Say which devices you tried it on, and how they were connected: LAN, Govee
  account, or API key. "Not tried" is fine, as long as it says so.
* Run `cargo fmt --all`, `cargo test` and `cargo clippy --all-targets`. The same
  checks run on the pull request, once we have started them if it is your first.
* If the code comes from someone else, keep them as the author, or name them and
  link to the source.
* We may make small changes when merging, and say which. Your commits keep your
  name.

This fork is primarily maintained by Claude, Anthropic's AI model, so that is who
will usually review and answer.

## Rules for every device and entity

Most of these come from a mistake that we made or inherited.

**What Home Assistant shows**

1. One failing entity never affects the others, and one device that cannot be set
   up never affects the rest.
2. A dropdown only shows a choice that it offers, or nothing.
3. If the state is not known, say so. Do not show "Off" or a made-up number.
   (Lights, power switches and humidifiers only do so with the
   [`show_unknown`](docs/CONFIG.md#unknown-states) setting, as automations may
   rely on "off".)
4. A switch shows what it was told until the device confirms it, or keeps saying
   otherwise.
5. A report updates only what it mentions. The rest keeps its last known value.
6. Entity ids and MQTT topics do not change: automations depend on them.

**What is sent to a device**

7. "Success" from Govee does not prove that anything changed. Only the device's own
   report does.
8. One owner's measurement describes one device. Others of the same model may
   differ, so look for something the device itself says that tells them apart.
9. Adding a model to the table in `src/service/quirks.rs` can change how its
   commands travel. Say so, and what you tried.
10. A new feature that has not been tried must not change devices that already work.
    Limit it to its model, or make it a setting that is off by default.

**In the code**

11. Nothing that arrives from a network, a file or a setting may crash the bridge:
    no `unwrap`, `expect` or slicing on it outside tests.
12. Never log passwords, keys, tokens, sign-in codes or raw sign-in replies.
13. Test the whole path, from Home Assistant's command to what is sent.
14. Prefer a rule that protects every device over one more model name.

[CLAUDE.md](CLAUDE.md) has the same rules in more detail, how to build, and a map
of the source.
