# DiskSpire

**See what’s filling your drive.** DiskSpire turns your files and folders into a 3D city. The bigger the folder, the taller the building. Double-click a folder to explore what’s inside.

<!-- source-only -->
**[Releases and downloads](https://github.com/ahmtsahin/DiskSpire/releases)** <!-- latest-release -->
 · Windows, Linux and macOS · [Setup](GUIDE.md#run) · [Build from source](GUIDE.md#development) · [User guide](GUIDE.md)

The Windows app is unsigned, so Windows may show a warning the first time you open it. [Check your download first](GUIDE.md#run).

<details>
<summary><strong>First start on a Mac</strong></summary>

macOS blocks apps from the internet that Apple has not notarized. Move `DiskSpire.app` to Applications, then run these commands in Terminal.

```sh
xattr -dr com.apple.quarantine /Applications/DiskSpire.app
open /Applications/DiskSpire.app
```

The first command removes the download mark from DiskSpire only. [Check your download](GUIDE.md#run) before you run it.

</details>

![A travel album grows into a neighborhood as 1,200 files are unpacked. The Harbor and Mountains folders get their own towers.](media/build-replay.gif)

*Watch a ZIP file turn into a neighborhood. This 14-second clip condenses the built-in ZIP simulation and adds custom camera framing and labels. Press <kbd>B</kbd> then <kbd>2</kbd> to try it without scanning your drive.*
<!-- /source-only -->

## Why do I have four copies of this?

One 3.84 GB file turns up in four folders. That’s **11.5 GB in extra copies**. In the sample city, press <kbd>U</kbd> to see the purple lines connecting them.

[![DiskSpire connects four copies of the same ZIP file in Studio, Archive, USB and Projects.](media/duplicate-city.jpg)](media/duplicate-city.jpg)

On your own drive, choose **Duplicates → Check contents**. DiskSpire compares files byte for byte. You choose which copies to keep.

| [Do I have this photo twice?](GUIDE.md#similar-photos) | [What’s inside that ZIP?](GUIDE.md#archive-city) |
|:---:|:---:|
| [![Compare a 5.2 MB image with a smaller version](media/similar-photos.jpg)](media/similar-photos.jpg) | [![Browse an archive as a city without extracting it](media/archive-city.jpg)](media/archive-city.jpg) |
| Compare similar photos side by side, including resized copies. | Browse ZIP, 7z, TAR and ISO contents without unpacking them. |

## Explore your own drive

- **Explore a folder.** Press <kbd>O</kbd> and pick a folder like Downloads. Click a building to see its name and size. Press <kbd>F1</kbd> for the [colors and lights](GUIDE.md#city-guide).
- **Scan a drive.** Press <kbd>D</kbd> and click a drive. On Windows, [Automatic](GUIDE.md#scan-methods-on-windows) picks the scan method without asking for admin access. The stopwatch shows how long the scan took.
- **Watch a download.** Press <kbd>V</kbd> to start [Live City](GUIDE.md#live-city-and-build-replay). Wait for the first reading, then start a download into that folder. Press <kbd>B</kbd> after a change to replay it.
- **See what grew.** Press <kbd>T</kbd> in a replay to compare two moments. In the explorer, the same key lets you [compare two saved scans](GUIDE.md#compare-two-dates) from the last 30 days.

Want to see a skyscraper rise first? Press <kbd>B</kbd> then <kbd>1</kbd> on the welcome screen for a simulated **100 GB game download**. The demolition at the end turns buildings into parks and leaves your files untouched.

## What else can I check?

| Question | Open |
|---|---|
| Why does my drive look fuller than the scan? | [Missing GB and system storage](GUIDE.md#missing-gb) |
| Which files are over 1 GB? | [Search](GUIDE.md#explore-your-scan) and type `>1GB` |
| How much space might I have left in 30 days? | [Free space forecast](GUIDE.md#explore-your-scan) |
| Can I get a warning when a folder grows? | [Growth alerts](GUIDE.md#growth-alerts) and optional [scheduled scans](GUIDE.md#scheduled-scans) |
| Can I share the results? | [CSV and PDF reports](GUIDE.md#csv-and-pdf-reports) or [MP4 replay](GUIDE.md#live-city-and-build-replay) |

## What happens to my files?

DiskSpire works locally and uploads nothing. Scans, replays and demolition previews leave your files in place. [Local history](GUIDE.md#local-data-and-privacy) can include file names and paths. Scheduled scans and alerts are off by default.

[Cleanup](GUIDE.md#scans-and-cleanup) requires confirmation. DiskSpire verifies a local backup before moving an eligible item to the system trash. [Undo Vault](GUIDE.md#undo-vault) can restore that copy. Backups are unencrypted and still use disk space.

<details>
<summary><strong>For developers · Replay a real npm install</strong></summary>

On the welcome screen, press <kbd>B</kbd> then <kbd>3</kbd>. The built-in [recording](demo/README.md) shows 24,046 files appearing in `node_modules` in 25 seconds. No Node.js installation is required.

Press <kbd>T</kbd> and choose **Largest jump**. In 511 milliseconds, the folder gained 114.6 MB. The `@next` directory accounted for 92.5% of that increase.

[![The chart highlights the biggest jump in folder size and selects the corresponding building](media/growth-analysis.jpg)](media/growth-analysis.jpg)

To record your own install, watch an existing `node_modules` folder and run `npm install` from its parent. Each direct entry gets a plot, with up to 169 plots on screen. Press <kbd>S</kbd> to export an MP4 with FFmpeg. Names and paths are hidden by default.

</details>

---

Built in Rust with wgpu · [13 languages](GUIDE.md#localization) · [Command-line options](GUIDE.md#useful-options) · [MIT license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.txt)
