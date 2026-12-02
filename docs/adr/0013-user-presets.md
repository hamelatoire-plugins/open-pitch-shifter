---
status: accepted (built)
---

# User presets are JSON files in a per-user folder, handled by a module every plugin copies

Users can save the current settings as a preset of their own, load it later from the same menu as the factory presets ([ADR 0011](0011-factory-presets-in-the-editor.md)), and delete it. All of it is in `src/user_presets.rs`, which has nothing specific to Open Pitch Shifter: the plugin passes in its name, its CLAP ID, the parameters a preset leaves alone (`presets::KEPT`) and its factory presets. Every Hamelatoire plugin copies that file unchanged, since the plugins share no crate. The design is the one [Open Lo-fi's ADR 0016](https://github.com/hamelatoire-plugins/open-lofi/blob/main/docs/adr/0016-user-presets.md) records; this ADR notes only what differs here.

## Where the files go

One file per preset, `<name>.json`, in:

| System  | Folder                                                    |
| ------- | --------------------------------------------------------- |
| Windows | `Documents\Hamelatoire\Open Pitch Shifter\Presets`        |
| Linux   | `~/Documents/Hamelatoire/Open Pitch Shifter/Presets` (the XDG documents folder, else `~/.local/share`) |
| macOS   | `~/Library/Audio/Presets/Hamelatoire/Open Pitch Shifter/Presets` |

The plugin name is `Plugin::NAME` ("Open Pitch Shifter"). The editor's Folder button opens the folder in the file manager.

## The file

```json
{
  "format": 1,
  "plugin": "com.hamelatoire.pitch-shifter",
  "name": "Fat Harmony",
  "values": { "pitch": 7.0, "fine": 0.0, "grain": 60.0, "jitter": 0.0, "correlate": 1.0, "mix": 0.5, "midi": 0.0, "root": 60.0 }
}
```

`values` holds every parameter by its `#[id]`, in plain units, as in the factory presets (ADR 0011). A file is skipped when it isn't valid JSON, has a newer `format` or is for another plugin's CLAP ID.

## Behaviour

- Loading goes through the host, one gesture per parameter. The MIDI control and the root note (`presets::KEPT`) are saved in the file but left where they are on loading, so a preset can be picked while a keyboard is playing it.
- The selected user preset's name is a `#[persist = "user-preset"]` field, so the menu still shows it after the editor or the project is reopened. The menu shows the user preset's name while every parameter matches it, then the factory preset that matches, then "Custom".
- Save and Delete ask first; saving over an existing file asks before replacing it. A file is written to a temporary file and renamed, so a failed write never leaves half a preset.
- All file access is on the GUI thread. The audio thread never touches it, so `process` stays real-time safe.

## Considered Options

The options are the ones Open Lo-fi's ADR 0016 weighed: the host's own preset system (it differs per host and format), normalized values (a range change would silently change every saved preset), one file for all presets (one bad write loses them all), a shared crate (the plugins are separate repositories), and an application-support or config folder (hidden from most users).

## Consequences

- Changing `Plugin::NAME` moves the presets folder; don't, or move the files.
- A fix to `src/user_presets.rs` is made in Open Lo-fi first and copied to every plugin.
- The `user-preset` persist key and the CLAP ID in each file are permanent, like the parameter IDs (AGENTS.md).
