# DiskSpire user guide

[Back to the README](README.md) · [Turkish guide](KILAVUZ.md) · [MIT license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.txt)

Start with **O** to pick a folder, or press **B** on the welcome screen to try an offline demo. Choose **1** to watch a game download turn into a skyscraper, **2** to see a travel album unfold into a neighborhood, or **3** to replay a real npm install. The first two demos use simulated data.

- [Run DiskSpire](#run) · [Windows scan methods](#scan-methods-on-windows) · [Read the city](#city-guide) · [Explore your scan](#explore-your-scan)
- [Live City demo](#live-city-demo) · [Watch your own folder](#live-city-and-build-replay) · [Analyze a replay](#compare-two-moments-in-a-replay)
- [Missing GB](#missing-gb) · [Reports](#csv-and-pdf-reports) · [Growth alerts](#growth-alerts) · [Scheduled scans](#scheduled-scans) · [Compare dates](#compare-two-dates)
- [Cleanup](#scans-and-cleanup) · [Undo Vault](#undo-vault) · [Local data and privacy](#local-data-and-privacy)
- [Languages](#localization) · [Build from source](#development) · [Command-line options](#useful-options)

<!-- source-only -->
## Downloads

Check **Releases** on the project’s GitHub page. If 1.3.2 is listed, expand **Assets** and choose the archive for your system. You can also [build from source](#development).

| Platform | File |
|---|---|
| Windows x64 | `DiskSpire-1.3.2-windows-x64.zip` |
| Linux x86_64 | `DiskSpire-1.3.2-linux-x86_64.tar.gz` |
| macOS · Apple Silicon and Intel | `DiskSpire-1.3.2-macOS-universal.zip` |

Use `DiskSpire-1.3.2-SHA256SUMS.txt` to check the downloaded archive. The separately packaged source archive is `DiskSpire-1.3.2-source.zip`.
<!-- /source-only -->

## Run

| Platform | How to start | Notes |
|---|---|---|
| Windows x64 · DirectX 12 | Open the portable `DiskSpire.exe`. | Unsigned. See the note below. |
| Linux x86_64 · glibc 2.35+ · Vulkan · Wayland or X11 | Run the two commands below. | On WSLg, DiskSpire prefers X11. |
| macOS 11+ · Metal · Apple Silicon or Intel | Unzip the universal archive, move `DiskSpire.app` to Applications and follow the Mac steps below. You can also [build it on a Mac](#development). | Not notarized by Apple. See the note below. |

Windows may say that it protected your PC, because the app is new and has no paid signing certificate. Check that the archive came from the project’s releases page and that its SHA-256 value matches the published list. Then choose **More info → Run anyway**.

macOS blocks apps from the internet that Apple has not notarized. It may call DiskSpire damaged, and Terminal may answer `operation not permitted`. Check the SHA-256 value of the archive first and move `DiskSpire.app` to Applications. Then run these commands in Terminal. The first one removes the download mark from DiskSpire only. Repeat it after you download a new version.

```sh
xattr -dr com.apple.quarantine /Applications/DiskSpire.app
open /Applications/DiskSpire.app
```

On Linux, run these commands from the directory containing the archive.

```sh
tar -xzf DiskSpire-1.3.2-linux-x86_64.tar.gz
./DiskSpire-1.3.2-linux-x86_64/DiskSpire
```

On WSLg, DiskSpire prefers the local X11 display. With GPU access it tries Mesa's D3D12 driver through EGL for the interactive window. The terminal prints the selected adapter. Start without `--eco` for automatic quality. Use `WGPU_BACKEND=vulkan ./DiskSpire` to skip this bridge. Native Linux, Wayland-only sessions and offscreen exports use Vulkan. The WSLg settings apply only to the application process.

The folder picker starts in your Windows profile when launched from that directory, or in your Linux home. Mounted Windows drives appear as shortcuts such as `c` and `d`. If Vulkan runs on the CPU, the interactive view reduces geometry detail and skips shadow and reflection passes. The city renders at higher resolution once the camera settles. Text stays at window resolution. Offscreen exports keep the full rendering path.

Linux uses GTK 3 or Zenity for dialogs, `xdg-open` or `gio open` for the file manager and `gio trash` for cleanup. If the folder picker is unavailable, pass `--path "$HOME/Downloads"`. On macOS, grant access to the folders you want to scan if prompted. On both platforms the renderer requires 4× MSAA on depth and HDR textures.

When you start DiskSpire without arguments, a 5.2-second camera flight settles into a slow orbit over the sample city. The welcome panel works from the first frame. Your folders remain unscanned and the panel hides disk capacity and your home directory path. Press **O** to choose a folder or **D** to open **Drives**. On Linux and macOS, **D** also lists your home folder and `/`. To look around first, click **Explore the sample** or press **Esc**.

Click a building for details. Double-click a folder to enter it and use **Backspace** to go up. Drag to pan, right-drag to rotate and scroll to zoom. **Space** starts or resets a simulated demolition. It never runs automatically on startup. **S** saves a five-second preview clip and **P** opens settings. The explorer runs without administrative access. Only MP4 export requires FFmpeg with libx264.

## Scan methods on Windows

Press **D** to open **Drives** and click a drive row. **Automatic** is the default. It reads the directory index at the root of a fixed local NTFS drive such as `C:\`. Other locations use **Standard**. If the index scan fails, DiskSpire switches to Standard. Canceling stops the scan.

- **Choose a default.** **Settings → Scan method** saves your choice of **Automatic** or **Standard**. **Scan speed** controls the thread count separately. [Scheduled scans](#scheduled-scans) are off by default, use their own settings and never request administrator access.
- **Check the MFT total.** MFT is slower than Automatic because it runs the same folder scan and also reads the whole NTFS index. Use it when you want [Missing GB](#missing-gb) to show a total that can include protected files. With the cleanup list empty, choose **MFT (admin)** beside an eligible drive. Each scan requires approval through Windows User Account Control (UAC) with the same account. Only a helper gets admin access for one index query. **Refresh** uses your saved method. Choose **MFT (admin)** again for a new reading.

All methods open the same explorer with the full set of tools. DiskSpire uses your normal permissions to list names and run tools. The same rules apply to [history](#compare-two-dates), [growth alerts and notifications](#growth-alerts). [Missing GB](#missing-gb) shows the MFT logical total separately. It can include protected data and stays out of history and alerts.

Index sizes are estimates. Before you confirm [cleanup](#scans-and-cleanup), DiskSpire rechecks only the selected files and folders with your normal permissions. **Scan time** appears during the scan and beside the results. It excludes time spent waiting for UAC approval and saving history.

## City guide

Press **F1** on the [welcome screen](media/welcome.jpg) or in any city view. You can also click the color legend in the explorer or the **?** button in other views. Use **←** and **→** to move between [Colors and lights](media/city-guide.jpg), **Tools** and **Controls**. The guide pauses playback while Live City keeps recording. Close it with **F1** or **Esc**.

Taller buildings represent larger items. Turquoise towers mark files and blue accents mark folders. Orange factories indicate possible cache or build folders. Purple, overgrown buildings mark items unchanged for at least 180 days. Unmarked buildings are scenery. Check the contents before deciding what to remove.

| View | What the lights mean |
|---|---|
| Explorer | Gold outlines the selection. Mint follows the pointer. |
| Search | Green outlines mark matching files. |
| Duplicate City | Purple outlines and arcs connect copies in the selected group. |
| Similar photos | A purple arc connects the two images under review. The higher-resolution label compares pixel counts. |
| Disk forecast | Turquoise towers show projected use. Orange marks the last fifth of today's free space. |
| Live City and Build Replay | Gold highlights the building in focus. |
| Growth analysis and date comparisons | Green marks new or growing items. Coral marks shrinking or removed items. Check **Before** for removals and **After** for additions. |
| Demolition preview | Orange marks demolition and green marks the new park. The preview leaves files untouched. |

## Explore your scan

Try these read-only tools in the sample city or press **O** to scan a folder. **Esc** returns to the explorer. With a real search result or duplicate selected, click **Find in city** or press **Enter** to jump to the file in its parent folder.

| **U · Duplicates** | **Y · Forecast** | **K · Search** |
|---|---|---|
| [![Lines connect copies of the same file](media/duplicate-city.jpg)](media/duplicate-city.jpg) | [![A grid shows how much free space the forecast would use](media/disk-forecast.jpg)](media/disk-forecast.jpg) | [![Filtered files and their buildings](media/smart-search.jpg)](media/smart-search.jpg) |

**U** shows a labeled example with synthetic files in the sample city. For a real scan, choose **Check contents** to read nonempty files of the same size across the whole scan root. DiskSpire compares files with matching SHA-256 hashes byte for byte. It skips changed or unreadable candidates and avoids counting hard links twice. The total counts the logical bytes of all but one copy per group. Actual savings can vary. No files are deleted.

Checking file contents can update the last-access time on some file systems. **Duplicates → Check again** rescans the original folder and verifies the new file list. This updates the active city without saving a history entry. Review the cleanup list again because changed or missing items are removed from it.

**Y** estimates free space in **7, 30 or 90 days** if the current trend continues. Each of the 49 plots represents 1/49 of today's free space. Buildings show projected disk usage without assigning future growth to individual files. The sample starts with 20 GB free and projects 8 GB left in 30 days.

For a real forecast, scan the same folder manually or [on a schedule](#scheduled-scans) on at least four days spanning 72 hours or more. DiskSpire measures free space on the entire volume. It uses at most one reading per UTC day, at least 12 hours apart, and needs a previous reading within eight days. A drive change starts a new series. DiskSpire withholds the estimate when readings are sparse or erratic, or when free space is stable or increasing.

Press **K** or **Ctrl+F** (**Cmd+F** on macOS) to search the full scan in memory. The list shows up to 1,000 of the largest matches. The quick age filters default to **Last access**. Click that button to switch to **Last modified**.

- `>1GB unused:6m` finds files over 1 GB whose recorded access and modification times are both at least 180 days old. Your OS may disable or delay access-time updates, so the results cannot prove a file went unused.
- `ext:zip,iso age:180d` finds ZIP and ISO files last modified at least 180 days ago, regardless of access time.

### Similar photos

Press **U → [Similar photos](media/similar-photos.jpg) → Compare local images** after a real scan. The sample city uses two generated illustrations. In a real scan, the comparison reads eligible local images under the scan root. Select a pair, then click either preview to focus its building. **Find in city** takes you to the selected file. Nothing is selected for cleanup.

DiskSpire compares edge patterns (dHash), colors and aspect ratios. Resized or re-encoded copies can match. The score is a visual hint. Compare both previews before choosing what to keep, since even the higher-resolution file can be a lower-quality edit. For byte-for-byte matches, use **Duplicates → Check contents**.

In **Similar photos**, **Check again** rescans the original folder, including new and changed images. It refreshes the active city without adding a history entry. Changed or unavailable items are removed from the cleanup list. Review the remaining selection before cleanup.

The scanner supports JPEG (`.jpg`, `.jpeg`, `.jpe`, `.jfif`), PNG, GIF, WebP, BMP and TIFF. For animations it compares the first frame. It considers up to 50,000 candidates and displays up to 500 pairs. It limits comparisons in large groups of nearly uniform images. Files over 64 MiB, images over 48 megapixels or 16,384 pixels on either side, and images that exceed decoder limits are skipped. The previews stay in memory.

### Archive City

Select an archive in a real scan and press **I** or double-click it to open [Archive City](media/archive-city.jpg). Compare the archive's file size with the declared unpacked sizes. Enter a folder with **Enter**, go up with **Backspace**, or press **Esc** to return to the original scan. The listing is read-only. DiskSpire never extracts files or sends archive entries to cleanup.

Supported listings include ZIP, JAR, APK, 7z, TAR, TAR.GZ, TGZ and ISO 9660 images, including Joliet. When a path appears more than once, only the last file at that path counts toward the unpacked size and file count. Earlier versions, unsafe paths and links are counted as skipped. Encrypted directories and unsupported formats may not open. Listings are limited to 100,000 entries. Compressed TAR listings stream up to 2 GiB of decompressed data in memory using a small buffer, so opening a large archive can take time.

## Missing GB

Press **M** or click [Missing GB](media/missing-gb.jpg) in the explorer to compare the operating system’s disk usage with the files in your scan. The report uses metadata collected during that scan. It separates logical size from the space the file system reports as allocated and flags unknown allocation. On Linux and macOS it also shows reserved space when the file system reports it.

Several paths can point to one file. Known hard links remain visible under each path but count only once toward the unique total. DiskSpire protects these shared files and their containing folders from cleanup.

Read the signed difference in context. For a folder scan, the rest of the disk lies outside the scan. Even for a whole volume, system data, snapshots and unreadable items can leave a gap. Shared storage blocks can make measured allocation exceed the reported usage. The difference does not tell you how much space you can reclaim.

Protected folders, links and offline files count as skipped items. Errors from the drive itself are counted separately as **drive read errors**, because a large part of a folder can be missing from the total. DiskSpire tries to open such a folder once more. If that fails too, the main screen asks you to back up important files and check the drive.

### System storage

Choose **M → [System storage](media/system-space.jpg)** for additional read-only measurements on the scanned volume. The panel shows a reason when a measurement fails, such as access denied, provider initialization failure or a timeout. These figures can overlap one another and the scan. DiskSpire displays them separately without subtracting them from the gap.

On Windows, the first check runs with your current permissions. If a protected counter cannot be read, **Measure again as administrator** requests permission for one read-only Windows PowerShell process. It queries shadow storage, volume snapshots and, on the system drive, restore points. The main app keeps its current permissions. Canceling keeps the previous results. If a provider still fails, its row shows the error. The sample city, scheduled scans and exports never request elevation.

| Platform | What DiskSpire checks when available |
|---|---|
| Windows | Recycle Bin, paging and hibernation files, shadow copy storage and count, system drive restore point count, offline file sizes |
| Linux | Home trash on this volume and deleted files still open in your accessible processes |
| macOS | Home trash on this volume, space used by other volumes in the same APFS container, snapshot count and offline file sizes |

## CSV and PDF reports

Press **X** to open [Reports](media/reports.jpg). Choose an existing output folder, then select **CSV** or **PDF**. Both summarize the full scan root, up to 100 largest files, cache candidates, available history and the forecast when enough data exists. The PDF includes a city view and up to 100 cache candidates and 100 duplicate pairs. Use CSV for all eligible cache candidates and verified duplicates.

**Include file names and paths** and **Read local files to verify exact duplicates** both start off. The second switch reads candidate files for a byte comparison. Similar photos are excluded from exact duplicate results. Review the report before sharing. Sizes, dates and layout can reveal details even when names are hidden.

To create a report without opening the city, supply an existing output directory. This example reads the selected folder and its available history. It leaves file names out of the report and saves no new history entry.

```sh
./DiskSpire --report=csv --path "$HOME/Downloads" --output "$HOME"
```

The command prints the saved path. CSV files are UTF-8. Size values are in bytes and timestamps are Unix seconds. You can also write `--path=DIRECTORY` and `--output=DIRECTORY`. Omitting the input folder requests a demo report. Empty or duplicate path arguments stop the command with an error before a report is written.

## Growth alerts

Press **J** or click [Growth alerts](media/growth-alerts.jpg) to see the last 50 alerts stored locally for your account. **View history** selects the two scans behind an alert if both are still in your 30-day history. You can mark alerts as read or clear the log without resetting the baseline.

1. Navigate into the folder you want to monitor and press **J → Track this folder**. This adds the folder currently open, even when you started the scan higher up. Or open **Settings → Scheduled scans**, add folders and turn on **Growth alerts**. Choose **100 MB** or **1, 5, 10, 25 or 50 GB** and save. The default is **10 GB**. Adding another folder preserves the existing folders' baselines.
2. Scan the tracked folder itself to set its baseline. DiskSpire compares consecutive scans of that folder on the same volume, counting each file's logical size once. Links, online-only files and other items that every scan skips do not affect the comparison. Changing the drive, losing reliable measurement data, or regaining access to an item that the last scan could not read restarts the baseline. Growth at or above the threshold creates an alert.
3. Keep scanning manually or enable [scheduled scans](#scheduled-scans). Manual scans work with the schedule off. Live City activity does not trigger alerts.

**Desktop notifications** have a separate switch and start off. Delivery depends on your desktop and notification settings. Windows uses the system tray, Linux requires `notify-send`, and macOS may request permission. The local log is available independently of desktop notifications.

## Scheduled scans

**Off by default.** Choosing **Automatic** as the scan method does not turn on scheduled scans. To collect history while the window is closed, put the executable or app where you plan to keep it, then open DiskSpire.

1. Press **P** → **Scheduled scans** → **Add folder**. Choose up to eight different local folders. Use absolute paths without symbolic links, junctions or network drives.
2. Switch to **Enabled** and choose **Hourly**, **Every 6 hours** (preselected), **Daily** or **Custom** (15–1,440 minutes in 15-minute steps).
3. Select **Save**. The settings persist across sessions. Check the last run time and result in **Scheduled scans**.

- **Windows** uses Task Scheduler. The first scan can start about a minute after saving. It waits until you're signed in, the computer is idle and the machine is on AC power. It won't wake the PC. Returning to work or switching to battery power stops the scan. Windows can restart it when the machine is idle again.
- **Linux** requires a running `systemd --user` manager. The first run of `diskspire-history.timer` is due about a minute after activation. Subsequent runs wait the selected interval after each run ends. Scans check AC power, system load and the desktop idle signal when available. Under WSL the distribution and user manager must be running.
- **macOS** uses a per-user `launchd` agent in your desktop session. At each interval, scanning requires external power and at least five minutes without input.

Actual scan times can vary. A busy computer or battery use can cause a scan to be skipped or interrupted. One low-priority worker scans the selected folders in sequence, saves local snapshots and exits. No 3D window, GPU rendering or resident DiskSpire service is needed. A large tree still takes disk time to walk. For lighter scans, choose specific folders.

To disable the schedule, choose **Off** → **Save**. This removes the Windows task, Linux timer and service files or macOS LaunchAgent for your account. Your folder list and existing history are kept. If you move DiskSpire, open **Scheduled scans** from the new location and save again.

## Compare two dates

1. In the explorer, press **T** or click **Compare dates**. From the sample city, pick a folder you've scanned before. From a real scan, the comparison uses the original scan root, even if you've opened a subfolder. You can also choose **View history** beside a folder in **Scheduled scans** without rescanning it.
2. Pick two different saved scans of the same root for **A** and **B**, then select **Compare**. Manual and scheduled scans share a 30-day history. For a second measurement now, return to the explorer and rescan the same root with **F5**.
3. Check the net change in size and file count. Choose **Growth** or **Decrease**, select an item and switch between **Before** and **After**. Press **Esc** to return to the date picker.

Each snapshot stores the measured root totals and up to 512 of its largest direct children. If either scan skipped entries or omitted children, **Partial data** limits the item comparison to shared entries. An item missing from a top-512 list may still exist. The totals cover everything the scanner could measure, so the listed changes may not add up to the net change.

Scheduled scans cannot recover changes from before you enabled them or show what happened between two scans. For a second-by-second recording of an install or download, use [Live City](#live-city-and-build-replay).

## Live City demo

On the welcome screen or in the sample city, click **Live City demo** or press **B**. Click a [scenario card](media/live-city-demos.jpg), press its number, or use the arrow keys and **Enter**. **Esc** closes the picker.

| Key | Scenario | What you'll see |
|---|---|---|
| **1** | Game download | A single tower rises as the fictional game *Orbit Valley* grows to 100 GB in a 24-second simulation. |
| **2** | ZIP extraction | A neighborhood takes shape as files appear from `Travel Photos.zip` in a 24-second simulation. |
| **3** | npm install | A real [recording](demo/README.md) shows 24,046 files appearing in `node_modules` over 24.964 seconds. |

All three run offline using built-in data. Playback never scans your folders, downloads a game, extracts files or installs packages. Press **S** if you want to save an MP4.

The camera moves slowly between points of interest so you can follow the growth. Each demo starts at **1×**. Click the speed button to cycle through 1×, 1.5×, 2×, 4× and 0.5×. Press **Space** to pause or resume, or drag the timeline to seek. With animations enabled, uninterrupted playback holds the completed city for **four seconds** at any speed before the buildings turn into parks.

During a demo, choose **Switch demo** or press **B** to pick another scenario. Press **Esc** during playback to leave. When [Live City](#live-city-and-build-replay) is watching your folder, **B** replays your own session.

## Compare two moments in a replay

1. Select **Analyze growth** or press **T** in any demo, Build Replay or a Live City session with at least two measurements. The comparison uses a frozen copy while live monitoring continues.
2. Drag **A** and **B** on the chart. Each marker snaps to a retained measurement. **Full session** selects both ends. **Largest jump** selects the biggest positive change in folder size between consecutive measurements.
3. Check the net change in bytes and file count. Switch between **Growth** and **Decrease**, select a row to focus its building, and toggle **Before** and **After**. Each growing item's percentage is its share of total increases, before subtracting decreases.
4. Press **Esc** to return to playback, then **S** to export the whole replay. Analysis is read-only.

In the **npm install** demo, try **14.412–15.213 s**. The folder grows by 69,747,430 bytes and 991 files. The `next` directory accounts for 50,095,082 of those bytes.

![Largest jump in the npm install demo. The @next folder accounts for 92.5% of the increase between 5.711 and 6.222 seconds](media/growth-analysis.jpg)

The comparison includes items outside the 169 visible plots. DiskSpire flags partial data when a scan skips entries. If more than 4,096 changes occur between two retained measurements, the folder totals remain available but intervals crossing that gap omit the item ranking.

## Live City and Build Replay

Watch `node_modules` grow during an install or follow a download as it lands on disk.

1. Press **V** or select **Live City**. In the sample city, choose a project or download folder. In a scanned folder’s **Items** view, this starts watching the current folder. If you have items on the cleanup list, remove them from the list first.
2. Wait for the first measurement. Run `npm install` in the project in another terminal, or start a download into the watched folder. DiskSpire only observes the changes.
3. Press **B** or select **Build Replay** after a change. To replay the full install, wait for it to finish first. Playback uses a copy of the recording while Live City keeps watching. Press **Space** to pause or play, drag the timeline to seek, or use the speed button. **Esc** or **Back to live** returns to the current view.
4. At the end, the camera pulls back to show everything that grew. **Preview demolition** turns those buildings into parks. **Rebuild city** reverses the effect. This simulation never changes the folder.
5. **Save before leaving.** Press **S** in either view to export an MP4 without file names or paths to your [clip folder](#local-data-and-privacy). To label the buildings, switch on **Names in video** below the save button first. It is off by default and resets for every folder you watch. If the demolition preview is active, it is included at the end. In Live City, use **V**, **Esc** or **Exit** to discard the in-memory recording and rescan the folder in the explorer.

Watch the project root to see one `node_modules` tower. For more detail, watch an existing `node_modules` directory and run `npm install` from its parent. Each direct child has one plot, so packages under a scope such as `@next` share a building.

Live City prioritizes changed items across up to 169 plots. Tracked items keep their positions and use a fixed logarithmic height scale. An empty item stays a marked plot until its first byte arrives. To follow renames, DiskSpire uses NTFS file IDs on Windows or device and inode information on Linux and macOS when available. Otherwise it uses names and recognizes common temporary download suffixes such as `.crdownload` and `.part`.

Every replay starts on empty land. If the folder already had content, the opening builds that city while the size and file count stay at their measured starting values, including in exported clips. The surrounding neighborhoods carry no data. The read-only session keeps up to 1,200 samples, thinning older ones as needed. Replay shortens idle gaps over two seconds and holds the scene still while nothing changes. Live updates create no individual history snapshots.

DiskSpire uses Windows file notifications, Linux `inotify` or macOS `kqueue` alongside periodic checks. It can fall back to polling when a folder tree exceeds watch limits. Under WSL, prefer a project inside your Linux home directory for faster updates. Windows writes under `/mnt` may only show up on a periodic check.

Watch a specific folder for faster updates. Sampling depends on folder size and power mode. Brief writes and renames can fall between samples. A download may reserve its full size upfront or report size changes only when the file closes. Heights reflect logical size.

## Localization

DiskSpire follows the Windows display language, the Linux locale (`LC_ALL`, `LC_MESSAGES`, then `LANG`) or the first preferred language on macOS. Use Settings → Language for a session override or start with `--lang=fr`. Unsupported languages fall back to English. `--language-info` prints the detected system language and selected application language.

Available locales are Turkish, English, German, French, Spanish, Italian, Portuguese, Dutch, Polish, Russian, Japanese, Simplified Chinese and Korean. UI strings and sample names are embedded at build time. DiskSpire uses system fonts. On Linux, install Fontconfig and a sans-serif font such as DejaVu Sans. Additional East Asian fonts may be needed on installations without those scripts.

Every UTF-8 catalog in `locales/` uses one `Key=value` pair per line. Keep numeric placeholders across translations. The build rejects missing keys, empty translations, duplicates and mismatched placeholder counts.

## Scans and cleanup

For interactive scans, the automatic worker count follows the available CPU and power mode. The settings note states how many threads the next scan will use. A manual selection overrides the automatic setting. Scheduled scans use a single worker.

The explorer skips inaccessible entries, symbolic links and some system folders. Windows also skips reparse points and offline entries. Linux and macOS skip special files and stop at filesystem boundaries. To scan a mounted volume, select it directly. The reported size is the sum of logical file sizes. Sparse files, compression and hard links can affect the actual space reclaimed.

Protected descendants also block their parent from cleanup. Candidate names such as `node_modules` or `target` are hints. Review every item before confirming. Windows cleanup uses the Recycle Bin on fixed local drives. If Windows offers permanent deletion, cancel. Linux and macOS limit cleanup to eligible items you own under your home or temporary directory on the same filesystem. They use `gio trash` and the native macOS Trash respectively.

After a successful cleanup, DiskSpire removes the confirmed items and their contents from the current view without rescanning the drive. If a move stops partway through, DiskSpire discards the displayed scan and returns to the sample city. Check the original folder, the trash and Undo Vault, then scan the folder or drive again.

DiskSpire never empties the bin or falls back to permanent deletion if moving an item fails. The bin and vault both consume disk space.

### Undo Vault

Open **Review** to check the estimated backup size, space available for backups and estimated net gain on the source drive after you empty the system trash. **On the same drive, the net gain can be zero or negative** because the backup still uses space. Use **←** and **→** to read the full path when it spans several pages.

Press **Z** to open [Undo Vault](media/undo-vault.jpg), even with items on the cleanup list. You can change the **5 GB** default limit to **1, 5, 10, 25 or 50 GB**. If you opened the vault from **Review**, go back to continue with the same selection.

When you confirm cleanup, DiskSpire makes a local copy of each selected item and verifies it with SHA-256. If verification fails or space runs out, cleanup stops before moving the originals.

**Review** shows how much vault space you can reclaim from verified backups older than 30 days and counts it toward the available quota. When you confirm cleanup, DiskSpire can remove only the expired backups included in that review. If another backup expires while you decide, it stays in the vault until you review and confirm a new cleanup.

- **Restore a backup.** Clear the cleanup list first. Press **Z → Review** beside the backup, check the entire original path with **←** and **→**, then choose **Restore**. The parent folder must exist. DiskSpire never overwrites an existing item. The backup remains in the vault.
- **Free up vault space.** Choose **Review → Delete backup** for one copy or **Empty vault** for all listed backups. Check the selection and confirm **Delete permanently**. This permanently deletes the verified backup copies only. Your original files stay untouched.
- **Resolve an interrupted write.** The vault shows the count and size of interrupted writes. Choose **Review interrupted writes → Recover and clean up**. After confirmation, DiskSpire recovers complete, verified backups and permanently removes incomplete temporary files. This does not change the originals.
- **Move the vault.** Resolve interrupted writes first. Select **Move vault**, choose a private local folder, then confirm. DiskSpire creates a new `DiskSpire-Vault` subfolder and verifies the new copies before removing the old ones. It will not overwrite an existing destination. Choose **Use default location** to move back. Keep the active drive connected. If it becomes unavailable, reconnect it before continuing.

If the vault drive moves or changes letters, open **Z → Reconnect vault** and select the original `DiskSpire-Vault` folder or its parent. DiskSpire checks the vault identity before reconnecting. If the original drive is lost, **New local vault** requires separate confirmation. This keeps the old backups and saves the previous location privately. The new vault starts with its own list. Keep the `vault-disconnected-*.txt` records private.

Vault files are **unencrypted** and include real paths and file contents. The vault does not preserve access control lists (ACLs), extended attributes or alternate data streams. Keep independent backups of important data. For items removed outside DiskSpire, check the system trash or your own backups.

## Local data and privacy

| Platform | Data directory | MP4 clips |
|---|---|---|
| Windows | `%LOCALAPPDATA%\DiskSpire` | `DiskSpire-Clips` beside `DiskSpire.exe` |
| Linux | `$XDG_DATA_HOME/diskspire` or `~/.local/share/diskspire` | `clips` inside the data directory |
| macOS | `~/Library/Application Support/DiskSpire` | `~/Movies/DiskSpire-Clips` |

On Windows, DiskSpire saves your [scan method](#scan-methods-on-windows) in `%LOCALAPPDATA%\DiskSpire\scan-method-v1.txt`.

DiskSpire stores the schedule and selected folder paths in `schedule-v1.txt`, the last run result in `last-scan.txt` and snapshots in `history`. Snapshots include real item names and metadata, including file IDs when available for a complete scan. They contain no file contents. Windows also reads compatible snapshots from older Disk Şehri versions in place. Scanning the same root again prunes its DiskSpire snapshots older than 30 days.

Starting with 0.8.0, snapshots also store a volume identifier hash, total capacity and free space when available. Older snapshots still work for date comparisons. Only records with volume measurements contribute to forecasts. Earlier builds may be unable to compare new snapshots.

Growth alerts use `growth-v1.txt` for baselines and alert records, including real folder paths, the paths of items that could not be read, times and sizes. Undo Vault stores unencrypted `.dsv` backups in `vault-v1` beside `history` by default. Interrupted writes can leave `.new` files. After a vault move, DiskSpire uses `vault-location-v1.txt` in the data directory and a matching `.diskspire-location` marker in the active vault. Keep these files private and use **Move vault** to change locations. Reports go to the output folder you choose.

MP4 clips render the city locally without capturing the desktop. They show sizes, counts and layout. Names and paths are hidden by default. **Names in video** or `--names` adds direct item names to a replay. Raw `--still` and `--movie` frames can show real names and paths. Review any recording before sharing. DiskSpire performs no upload.

## Development

Use Rust with the MSVC toolchain on Windows, a C linker on Linux or Xcode Command Line Tools on macOS. From the repository root, run

```sh
cargo test --locked
cargo test --release --locked
cargo build --release --locked
```

On Windows, start `.\target\release\DiskSpire.exe`. The standard tests skip the separate test that moves a disposable marker to the Recycle Bin. The Windows SDK resource compiler adds the icon and file version information when available.

On Linux or macOS, start `./target/release/DiskSpire`. For example, from `target/release` you can watch a download folder or count project files without opening the city.

```sh
./DiskSpire --live --path "$HOME/Downloads"
./DiskSpire --count --path "$HOME/Projects" --workers=6
```

After a release build, use Python 3.9+ to package Windows with `python scripts/package.py windows` or Linux with `bash scripts/package-linux.sh`. Output goes to `dist/`. Build on Ubuntu 22.04 to keep the glibc requirement at 2.35. The [desktop workflow](.github/workflows/desktop.yml) runs tests on Windows, Ubuntu and both Mac architectures and collects packages as workflow artifacts.

To package a universal app on a Mac, run the following from the repository root.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash scripts/package-macos.sh
```

The [packaging script](scripts/package-macos.sh) targets macOS 11+ and writes `dist/DiskSpire-1.3.2-macOS-universal.zip`. The app uses an ad hoc signature and has no Apple notarization.

<!-- source-only -->
### Preparing a release

When the lockfile or notice generator changes, run `cargo fetch --locked` and `python scripts/notices.py --write` with Python 3.11 or newer. Review the license choices and run `python scripts/notices.py --verify` to reproduce the bundle. Packaging checks the committed notices offline. Windows, Linux and source archives include them at the top level and the Mac app keeps them in `Contents/Resources`.

1. Run `python scripts/package.py links` to use your GitHub remote `origin`, or `python scripts/package.py links OWNER/REPO` to name the repository explicitly. Commit both updated guides. Public GitHub Actions builds set the download links to the repository’s releases page. Private test builds preserve the links from the source.
2. For a local source bundle run `python scripts/package.py source`. Use `python scripts/package.py checksums` when the versioned Windows, Linux and source archives are in `dist/`. It includes the Mac archive when present. CI requires all four. Before writing checksums, the script verifies source contents, bundled guides and license files against the checkout.
3. Push a new tag matching the version in `Cargo.toml` on a commit from the default branch. Use `v1.3.2` for a stable release or `v1.3.2-beta.1` for a beta. The suffixes `-alpha.N`, `-beta.N` and `-rc.N` take a numeric sequence number.
4. After the build and verification jobs pass, GitHub Actions creates a **draft** with the archives and checksums. Tags with a suffix mark the draft as a pre-release. Test the downloads, review the draft and publish it manually.
<!-- /source-only -->

### Useful options

On Windows, the shell does not wait for DiskSpire because it is a window application. The result appears below the prompt once it is ready. Pipe the output to make the shell wait. In PowerShell, end the command with `| Out-Host`, or with `| Out-File result.txt` to keep the result. In Command Prompt, use `| more`.

```powershell
.\DiskSpire.exe --count --path "$HOME\Downloads" | Out-Host
```

For timed capture, add `--preview` to `--live --clip` to include the simulated ending. Capture expects at least one size or layout change. `--seconds` accepts 0.25 to 3600 seconds. `--live --movie` renders the replay as raw BGRA frames with the interface and **real names**. Use `--clip` for anonymous sharing, or add `--names` to label the buildings.

`--count` uses your saved [scan method](#scan-methods-on-windows) on Windows and Standard elsewhere. Choose at most one override per count. These options require `--count` and leave the saved preference unchanged. `--ntfs-preview` remains a compatibility alias for `--automatic-scan`.

| Option | Effect |
|---|---|
| `--lang=auto` | Follow the system language |
| `--lang=tr`, `--lang=en`, `--lang=de`, `--lang=fr`, `--lang=es`, `--lang=it`, `--lang=pt`, `--lang=nl`, `--lang=pl`, `--lang=ru`, `--lang=ja`, `--lang=zh`, `--lang=ko` | Select a language. Regional tags like `de-AT` are accepted. |
| `--path "D:\Projects"` | Open with a real scan |
| `--compare-history --path "D:\Projects"` | Choose two existing measurements for this folder without scanning again |
| `--still --missing-gb` | Render the sample disk usage report. Add `--path` for a metadata scan without saving a snapshot. |
| `--still --system-space` | Render system storage measurements. Add `--path DIRECTORY` to query a real volume. |
| `--still --similar` | Render the example photo pair. Adding `--path DIRECTORY` starts visual comparison and can show real previews and paths. |
| `--still --archive=file.zip --path DIRECTORY` | Render the read-only listing of an archive relative to the scanned directory. |
| `--still --vault` | Render the vault list. The frame can include real file paths. |
| `--still --reports` | Render the report settings without exporting a report. |
| `--report=csv --output DIRECTORY` or `--report=pdf --output DIRECTORY` | Save a sample report in an existing directory. Add `--path DIRECTORY` for a real scan, `--names` for names and paths, or `--verify-copies` to read candidate files and verify duplicates. |
| `--still --alerts` | Render example alerts. With `--path`, show your current alert log without recording a measurement. |
| `--still --duplicates` | Render the sample duplicate groups. Adding `--path` explicitly starts content verification on that folder. |
| `--still --forecast --horizon=30` | Render a forecast for 7, 30 or 90 days. The default is 30. Add `--path` to use that root's saved history. |
| `--still --search="ext:zip,iso >1GB age:30d"` | Render search results from the sample city or the folder provided with `--path`. |
| `--demos` | Open the Live City demo picker |
| `--game-demo` | Play the simulated 100 GB game download |
| `--zip-demo` | Play the simulated ZIP extraction |
| `--npm-demo` | Play the built-in npm install recording |
| `--npm-demo --clip --names --preview` | Save an MP4 with item names and simulated demolition |
| `--npm-demo --still --analyze --start=14.412 --end=15.213` | Write one raw BGRA comparison frame to stdout. Times are seconds from the start and snap to measurements. |
| `--live` | Pick a folder for Live City |
| `--live --path "D:\Projects\my-app"` | Start Live City on this project |
| `--live --path "D:\Projects\my-app" --clip --seconds=30` | Watch for 30 seconds and export an anonymous replay MP4 |
| `--live --path "D:\Projects\my-app" --clip --names` | Show item names in the replay MP4 |
| `--count --path "D:\Projects" --workers=6` | Count only without creating a history snapshot |
| `--count --path C:\ --automatic-scan` | Choose the method automatically for this count |
| `--count --path C:\ --standard-scan` | Use the standard scan for this count |
| `--count --path C:\ --ntfs-mft` | Windows only. Requires an eligible fixed local NTFS drive root and same-account approval. Prints the separate MFT total as `mft_logical_bytes`. |
| `--bench --measure` | Write sample city timings to disk-check.txt |
| `--balanced`, `--eco` | Choose an internal rendering scale |
| `--still`, `--movie` | Write raw BGRA frames to stdout |
| `--clip` | Save an anonymous preview MP4 |
