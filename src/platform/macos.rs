use objc2::rc::autoreleasepool;
use objc2_foundation::NSLocale;
use std::path::PathBuf;

pub const NAME: &str = "macOS";

pub fn data_dir() -> Option<PathBuf> {
    super::home().map(|p| p.join("Library/Application Support/DiskSpire"))
}

pub fn clip_dir() -> Option<PathBuf> {
    super::home().map(|p| p.join("Movies/DiskSpire-Clips"))
}

pub fn locale() -> String {
    // SAFETY: this is a read-only Foundation query, also used without AppKit.
    autoreleasepool(|_| unsafe {
        NSLocale::preferredLanguages().firstObject()
            .map(|language| language.to_string()).unwrap_or_else(|| "en".into())
    })
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPSGetTimeRemainingEstimate() -> f64;
}

pub fn saving_power() -> bool {
    // kIOPSTimeRemainingUnlimited means external power. Be conservative
    // when the battery or UPS has no reliable estimate yet.
    const UNLIMITED: f64 = -2.0;
    unsafe { IOPSGetTimeRemainingEstimate() != UNLIMITED }
}

pub fn font_paths(script: &str) -> Vec<(PathBuf, u32)> {
    let system = PathBuf::from("/System/Library/Fonts");
    let mut files = match script {
        "ja" => vec!["ヒラギノ角ゴシック W3.ttc", "Hiragino Sans GB.ttc", "PingFang.ttc"],
        "zh" => vec!["PingFang.ttc", "Hiragino Sans GB.ttc"],
        "ko" => vec!["AppleSDGothicNeo.ttc"],
        "symbol" => vec!["Apple Symbols.ttf"],
        _ => Vec::new(),
    };
    files.extend(["Supplemental/Arial.ttf", "Helvetica.ttc", "SFNS.ttf",
                  "Supplemental/Arial Unicode.ttf"]);
    files.into_iter().map(|file| (system.join(file), 0)).collect()
}
