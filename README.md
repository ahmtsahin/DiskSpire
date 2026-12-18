# DiskSpire

<!-- source-only -->
<p align="center">
  <img src="media/diskspire-overview.gif" width="100%" alt="A game download grows into a 100 GB skyscraper. Purple arcs connect four copies of a file. A cleanup preview turns buildings into parks without deleting files.">
</p>
<!-- /source-only -->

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

## Live City

<!-- source-only -->
![A travel album grows into a neighborhood as 1,200 files are unpacked. The Harbor and Mountains folders get their own towers.](media/build-replay.gif)

*Watch a ZIP file turn into a neighborhood. This 14-second clip condenses the built-in ZIP simulation and adds custom camera framing and labels. Press <kbd>B</kbd> then <kbd>2</kbd> to try it without scanning your drive.*
<!-- /source-only -->

- **Watch a download.** Press <kbd>V</kbd> to start [Live City](GUIDE.md#live-city-and-build-replay). Wait for the first reading, then start a download into that folder. Press <kbd>B</kbd> after a change to replay it.
- **See what grew.** Press <kbd>T</kbd> in a replay to compare two moments. In the explorer, the same key lets you [compare two saved scans](GUIDE.md#compare-two-dates) from the last 30 days.

Want to see a skyscraper rise first? Press <kbd>B</kbd> then <kbd>1</kbd> on the welcome screen for a simulated **100 GB game download**. The demolition at the end turns buildings into parks and leaves your files untouched.

## What else can I check?

Start with a folder (<kbd>O</kbd>) or a drive (<kbd>D</kbd>). Press <kbd>F1</kbd> for the [city guide](GUIDE.md#city-guide) or <kbd>Esc</kbd> to leave a tool.

| Find files and folders | Try this |
|---|---|
| Which files are over 1 GB? | <kbd>K</kbd> → [Search](GUIDE.md#explore-your-scan) → `>1GB`. Add `unused:6m` to filter by recorded access and modification dates. |
| Can I filter by name, type or date? | Try `ext:zip,iso age:180d` for ZIP and ISO files unchanged for 180+ days. Add a name to narrow the results. |
| Are these files identical? | <kbd>U</kbd> → [Duplicates](GUIDE.md#explore-your-scan) → **Check contents** for a byte-by-byte comparison. |
| Do I have resized copies of a photo? | <kbd>U</kbd> → [Similar photos](GUIDE.md#similar-photos) → **Compare local images**. Inspect each pair side by side. |
| Where is a matching file? | Press <kbd>Enter</kbd> on a search result or duplicate to find it in the city, then <kbd>E</kbd> to open its folder. |
| How big would an archive be unpacked? | Select it and press <kbd>I</kbd>. [Archive City](GUIDE.md#archive-city) shows the declared sizes without extracting anything. |

| Track disk usage | Try this |
|---|---|
| Why does my drive look fuller than the scan? | <kbd>M</kbd> opens [Missing GB](GUIDE.md#missing-gb) to compare file sizes with allocated space and account for hard links. |
| How much space does the system use? | <kbd>M</kbd> → [System storage](GUIDE.md#system-storage). Check the trash, snapshots or deleted files still held open by apps, depending on your OS. |
| What changed since last week? | Browse the 30-day timeline or press <kbd>T</kbd> to [compare two scans](GUIDE.md#compare-two-dates) of the same folder. |
| Can I replay a download or install? | Press <kbd>V</kbd> to watch a folder in [Live City](GUIDE.md#live-city-and-build-replay). After a change, press <kbd>B</kbd> for **Build Replay**. |
| What caused a sudden jump? | In Live City or a replay, press <kbd>T</kbd> to [compare two moments](GUIDE.md#compare-two-moments-in-a-replay) or select **Largest jump**. |
| Can I get a warning when a folder grows? | <kbd>J</kbd> → **Track this folder**. Set a [growth threshold](GUIDE.md#growth-alerts) and enable desktop notifications if you want them. |
| Can scans run with the app closed? | <kbd>P</kbd> → [Scheduled scans](GUIDE.md#scheduled-scans). Pick up to eight local folders to scan when idle and plugged in. |
| How much free space might I have left? | Press <kbd>Y</kbd> for a [forecast](GUIDE.md#explore-your-scan) 7, 30 or 90 days ahead. Scan on at least four different days. |

| Review cleanup and share results | Try this |
|---|---|
| Which folders might be old caches? | <kbd>C</kbd> opens **Caches**. Add candidates aged 30+ days to the [cleanup list](GUIDE.md#scans-and-cleanup) for review. |
| Can I preview a cleanup? | Press <kbd>A</kbd> to add an item, <kbd>Q</kbd> to open the list and <kbd>Space</kbd> to see buildings turn into parks. No files move. |
| How much space would I actually gain? | **Review** estimates what you’d gain if you emptied the trash. Backups on the same drive can offset the savings. |
| Can I restore something I cleaned up? | Clear the cleanup list, then press <kbd>Z</kbd> → [Undo Vault](GUIDE.md#undo-vault) → **Review** → **Restore**. |
| Can I export the largest files and duplicates? | <kbd>X</kbd> → [Reports](GUIDE.md#csv-and-pdf-reports) → **CSV** or **PDF**. Names, paths and duplicate verification are optional. |
| Can I share the animation? | <kbd>S</kbd> saves a five-second preview in the explorer or a [full replay](GUIDE.md#live-city-and-build-replay) in Live City. MP4 export requires FFmpeg. |

<details>
<summary><strong>More controls, scan settings and offline demos</strong></summary>

- **Try the demos.** Press <kbd>F2</kbd> in the explorer to return to the sample city. Press <kbd>B</kbd> for the [game, ZIP and npm demos](GUIDE.md#live-city-demo). During playback, pause with <kbd>Space</kbd>, drag the timeline or change speed.
- **Navigate.** <kbd>L</kbd> toggles the list. <kbd>Enter</kbd> opens a folder, <kbd>Backspace</kbd> goes up and <kbd>F5</kbd> rescans the original location.
- **Change the view.** Press <kbd>2</kbd> for a top view, <kbd>G</kbd> to fly over the city or <kbd>0</kbd> to recenter. <kbd>N</kbd> changes the lighting, <kbd>H</kbd> hides the controls and <kbd>F11</kbd> toggles full screen.
- **Adjust performance.** Press <kbd>P</kbd> to choose graphics quality (including **Eco**), scan speed and [language](GUIDE.md#localization). You can also enable automatic clips after cleanup.
- **Check protected NTFS data on Windows.** Press <kbd>D</kbd> and choose [MFT (admin)](GUIDE.md#scan-methods-on-windows) beside an eligible drive for a separate size estimate in **Missing GB**.
- **Manage backups.** Use [Undo Vault](GUIDE.md#undo-vault) to set a storage limit, move or reconnect the vault and review interrupted backups.
- **Automate exports.** The [command line](GUIDE.md#useful-options) can count files, generate reports and record timed replays.

</details>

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
