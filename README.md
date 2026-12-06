# Open Pitch Shifter

A pitch shifter for any sound, in VST3 and CLAP formats (plus Audio Unit on macOS), written in
Rust with [nice-plug](https://codeberg.org/RustAudio/nice-plug) and egui.

<img src="docs/screenshots/plugin.png" alt="Open Pitch Shifter shifting a plucked tone a fifth up: a large +6.64 readout, a five-second graph of the waveform with the shift stepping between a fifth, an octave and a fourth down, and the Pitch, Fine, Grain size, Jitter and Mix knobs" width="720">

- Shifts voices, instruments, chords, drums or a whole mix by up to **two octaves** either way:
  **Pitch** in semitones and **Fine** in cents.
- **Grain size** from 10 to 200 ms: short grains keep drums and plucks tight, long grains keep
  held notes and pads smooth.
- **Correlate** lines each grain up with the one before, so held notes don't flutter. Turn it
  off and use **Jitter** for a looser, chorus-like shift.
- **MIDI** control: hold a note and the sound shifts by its distance from the **Root** note, on
  top of the knobs, so a keyboard or a MIDI clip can play it as a melody.
- **Mix** of the shifted sound with the original, for harmonies and doubling.
- **Factory presets**: Octave Up, Octave Down, Sub Octave Blend, Fifth Above, Fourth Below,
  Third Above, Detune Doubler, Octave Shimmer, Tiny Voice, Giant Voice and Glitch Grains. They
  set the knobs and the mix and leave the MIDI control and root note where they are. The menu
  shows a preset's name until a knob moves.
- **User presets**: save the current settings under a name of your own, load them from the same
  menu as the factory presets, and delete them. Each one is a JSON file in
  `Documents/Hamelatoire/Open Pitch Shifter/Presets` (`~/Library/Audio/Presets/Hamelatoire/...`
  on macOS). The menu's Folder button opens it. See [ADR 0013](docs/adr/0013-user-presets.md).
- A large readout of the shift with its ratio and interval, and a graph of the last five
  seconds of the waveform with the shift drawn over it. Drag the readout up or down to change
  the pitch (hold Shift for cents) and double-click it to reset.
- The latency (about 8 to 110 ms, 40 ms at the default grain size) is reported to the host,
  which keeps the shifted sound in time with the other tracks.
- Mono or stereo. Drag the corner to resize the window. Drag a knob up or down to turn it, hold
  Shift for fine steps, and double-click to reset it.

## How it works

`src/shifter.rs` cuts the input into overlapping grains, starting one every half grain, and
plays each one back at the new speed with a raised-cosine fade, so the crossfaded grains form
a steady, transposed sound. With Correlate on, each grain may start a little earlier or later,
wherever it best matches the grain before, which avoids the cancellation that makes plain
granular shifters flutter. Everything is allocated before playback starts, so the audio thread
never allocates.

Decisions behind the design, and the alternatives that were turned down, are recorded in
[`docs/adr/`](docs/adr). Check there before changing how something works. An ADR marked
`proposed` isn't built on `main` yet.

## Building

```sh
cargo xtask bundle pitch_shifter --release
```

This writes `target/bundled/PitchShifter.vst3` and `PitchShifter.clap`. On Windows, copy them to
`C:\Program Files\Common Files\VST3` and `C:\Program Files\Common Files\CLAP`, or use the
installer below.

Every push to `main` and every pull request is built for Windows, Linux and macOS (universal:
Apple Silicon and Intel) by `.github/workflows/build.yml`. The bundles are attached to each run
as artifacts. A pull request that only changes the website or documentation (`site/`, `docs/`,
`.claude/`, `.github/workflows/pages.yml` or any `.md` file) skips the build steps, so its
required checks pass at once.

The macOS build also has `PitchShifter.component`, an Audio Unit for Logic, GarageBand and other
hosts that only load Audio Units. It's the CLAP wrapped with
[clap-wrapper](https://github.com/free-audio/clap-wrapper), with the CLAP inside it, so it works
on its own. To build it on a Mac, run `./au/build.sh` after
`cargo xtask bundle-universal pitch_shifter --release`. CI checks it with Apple's `auval`.

The macOS builds aren't signed, so macOS blocks them at first. After copying them to
`~/Library/Audio/Plug-Ins/VST3`, `~/Library/Audio/Plug-Ins/CLAP` and
`~/Library/Audio/Plug-Ins/Components`, clear the quarantine flag with
`xattr -dr com.apple.quarantine` on each bundle.

There's also a standalone app:

```sh
cargo run --release --bin pitch-shifter-standalone -- --input-device ""
```

An empty `--input-device` lists the available inputs. Pass one of the names to shift it. If
WASAPI complains about the buffer size, pass `--sample-rate` and `--period-size` to match the
interface, such as `--sample-rate 44100 --period-size 1024`. The standalone can't report its
latency, so its output is late by the grain size's latency.

### Installing on Windows with the wizard

Download `open-pitch-shifter-<version>-windows-setup.exe` from the
[latest release](https://github.com/hamelatoire-plugins/open-pitch-shifter/releases/latest) and run
it. It asks for administrator rights, then has a checkbox for each format: VST3 goes to
`C:\Program Files\Common Files\VST3` and CLAP to `C:\Program Files\Common Files\CLAP`. Run it
again to update. The installer isn't signed, so SmartScreen may warn about it. Choose
"More info", then "Run anyway".

To build the installer yourself, install [Inno Setup](https://jrsoftware.org/isinfo.php) 6,
bundle the plugin, then run `installer/windows/build.ps1`:

```powershell
cargo xtask bundle pitch_shifter --release
./installer/windows/build.ps1
```

It writes the installer to `target/installer/`.

### Installing on macOS with the installer

Download `open-pitch-shifter-<version>-macos.pkg` from the
[latest release](https://github.com/hamelatoire-plugins/open-pitch-shifter/releases/latest) and open it.
Choose **Customize** to untick formats. The plugin (universal: Apple Silicon and Intel) goes to
`/Library/Audio/Plug-Ins/VST3`, `.../CLAP` and `.../Components` (the Audio Unit),
so the installer asks for an administrator password. Open a newer one to update.

The package isn't signed or notarized yet, so macOS refuses to open it at first:

- **macOS 15 Sequoia and later:** click **Done**, open **System Settings → Privacy & Security**,
  scroll down to the message about the package and click **Open Anyway**, then confirm with your
  password.
- **macOS 14 and earlier:** Control-click (or right-click) the package in Finder, choose
  **Open**, then **Open** again in the dialog.

Plugins installed by the package aren't quarantined, so they load without the `xattr` step the
zip needs. If you copied the plugin to `~/Library/Audio/Plug-Ins` before, delete that copy so
your host doesn't list it twice. macOS has no uninstaller for packages: to remove the plugin,
delete its bundles from the folders above, then forget its receipts:

```sh
pkgutil --pkgs | grep com.hamelatoire.open-pitch-shifter
sudo pkgutil --forget com.hamelatoire.open-pitch-shifter.vst3   # and .clap, .au
```

To build the package yourself on a Mac, bundle the plugin and the Audio Unit as above, then run
`./installer/macos/build.sh`. It writes the package to `target/installer/`. See
[ADR 0012](docs/adr/0012-macos-installer-with-pkgbuild.md).

### Installing on Linux with a package

Each release has a package for each distribution family, from the
[latest release](https://github.com/hamelatoire-plugins/open-pitch-shifter/releases/latest):

- Debian and Ubuntu: `open-pitch-shifter-<version>-linux-amd64.deb`, with `sudo apt install ./<file>`
- Fedora: `open-pitch-shifter-<version>-linux-x86_64.rpm`, with `sudo dnf install ./<file>`
- Arch: `open-pitch-shifter-<version>-linux-x86_64.pkg.tar.zst`, with `sudo pacman -U ./<file>`

The plugins go to `/usr/lib/vst3/PitchShifter.vst3` and `/usr/lib/clap/PitchShifter.clap`, where
hosts look by default. Installing needs root. Remove the plugin with the same package manager:
`sudo apt remove open-pitch-shifter`, `sudo dnf remove open-pitch-shifter` or
`sudo pacman -R open-pitch-shifter`.

Without root, copy the bundles into `~/.vst3` and `~/.clap` from the zip instead. Then your host
may list the plugin twice if the package is installed too.

To build the packages yourself, bundle the plugin, then run `./installer/linux/build.sh`. It
builds whichever of `dpkg-deb`, `rpmbuild` and `makepkg` is installed, and writes to
`target/installer/`. Run `makepkg` as a normal user. See
[ADR 0014](docs/adr/0014-linux-packages.md).

## Tests

```sh
cargo test --lib
```

The tests run synthetic tones and noise through the shifter. They check that no shift passes
the input through exactly (with Correlate on and off), that shifts up to two octaves land
within 8 cents of the target, that Correlate keeps the level within 1.5 dB, that every grain
size shifts and changing it leaves no gap, that the latency matches the grain size, that the
dry signal is delayed to match, that processing never allocates, and that every preset names
real parameters in range, is recognised once applied and shifts a tone without NaNs.

## Releases

To publish a [release](https://github.com/hamelatoire-plugins/open-pitch-shifter/releases), add a
label to the pull request before merging it:

| Label           | Example         |
| --------------- | --------------- |
| `release:patch` | 0.1.4 → 0.1.5   |
| `release:minor` | 0.1.4 → 0.2.0   |
| `release:major` | 0.1.4 → 1.0.0   |

A merge without one of these labels publishes nothing. The release has the VST3 and CLAP
bundles for Windows, Linux and macOS attached, the Audio Unit in the macOS zip, the Windows and macOS
installers, and the Linux packages (.deb, .rpm and Arch). To publish a specific version, push a tag such as `v0.2.0`. See
[ADR 0008](docs/adr/0008-release-label-on-the-pull-request.md).

After a release, run `/update-website` in Claude Code. The skill in
`.claude/skills/update-website/` compares the site in `site/` with what the release contains,
then opens a pull request for whatever is out of date.

## Licence

GPL-3.0-or-later; see `COPYING`.
