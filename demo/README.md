# Bundled npm install recording

[`npm-install.tsv`](npm-install.tsv) contains 42 measurements of a real, offline `npm install` on Windows x64 with Node.js 26.13.1 and npm 11.20.0. The sample starts with an empty `node_modules` directory. After 24.964 seconds it contained 24,046 files totaling 422,458,740 logical bytes.

DiskSpire embeds only the measurements. Playing the demo needs no npm installation, downloads, filesystem scan or package code.

## Data format

Each UTF-8 row contains the elapsed milliseconds, the recursive file count and one logical byte count per direct child of `node_modules`. The header identifies each child. A dash means the item was absent, and a zero means it existed but had no bytes. The `@next` directory includes `@next/env` and `@next/swc-win32-x64-msvc`. The npm-generated `.bin` directory and `.package-lock.json` file contribute to the total.

The recorder waits 200 ms between directory walks and keeps changed measurements plus the initial baseline. Each timestamp marks the end of a walk. Concurrent writes can span consecutive walks. A final walk after npm exits captures the completed install.

## Find the largest jump in the recording

Open DiskSpire and press **B**, **3**, then **T**. Choose **Largest jump**. The two rows below are consecutive measurements from the recording.

| Elapsed | Files | `node_modules` bytes | `@next` bytes |
|---|---:|---:|---:|
| 5.711 s | 5,274 | 93,153,585 | 12,412 |
| 6.222 s | 6,227 | 207,750,239 | 106,065,020 |
| **Change** | **+953** | **+114,596,654** | **+106,052,608** |

Dividing the growth of `@next` by the total growth gives **92.5%**. The recording measures the size of files on disk. It does not measure network traffic.

## Check another interval

Between 14,412 ms and 15,213 ms the folder grew by 69,747,430 bytes across 991 additional files. The increase comes from `next` (+50,095,082 bytes), `lucide-react` (+19,573,910) and `date-fns` (+78,438). Those three changes sum to the full increase.

## Record a comparable sample

The optional [recorder](record.py) uses Python 3.9+ and npm on Windows x64. Its `DIRECT` and `INDIRECT` dictionaries list the 12 direct dependencies and 21 transitive packages with exact versions, including native packages for this platform.

1. Put the 33 matching npm registry tarballs in a local directory. Use the registry filenames, such as `next-16.3.0.tgz` and `swc-win32-x64-msvc-16.3.0.tgz` for `@next/swc-win32-x64-msvc`.
2. From the repository root, run the following command with that directory and a new output filename.

   ```powershell
   python demo/record.py .\tarballs .\sample.tsv
   ```

The recorder builds a temporary project and lockfile using local tarballs and SHA-512 digests. It invokes npm with an isolated cache, offline mode, lifecycle scripts disabled and audit, funding and update checks off. It removes its temporary project afterward. Timing, intermediate counts and npm-generated files may vary across machines.
