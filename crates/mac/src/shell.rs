use std::path::Path;

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSWorkspace};
use objc2_foundation::{NSArray, NSProcessInfo, NSString, NSURL};

pub fn open_url(url: &str) -> Result<(), String> {
    let target = NSURL::URLWithString(&NSString::from_str(url))
        .ok_or_else(|| format!("not a URL: {url}"))?;
    if NSWorkspace::sharedWorkspace().openURL(&target) {
        Ok(())
    } else {
        Err(format!("the system did not open {url}"))
    }
}

pub fn reveal_file(path: &Path) -> Result<(), String> {
    let text = path
        .to_str()
        .ok_or_else(|| format!("path is not UTF-8: {}", path.display()))?;
    let file = NSURL::fileURLWithPath(&NSString::from_str(text));
    let files = NSArray::from_retained_slice(&[file]);
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&files);
    Ok(())
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let value = NSString::from_str(text);
    let kind = unsafe { NSPasteboardTypeString };
    if pasteboard.setString_forType(&value, kind) {
        Ok(())
    } else {
        Err("the pasteboard refused the text".to_string())
    }
}

pub fn os_version() -> Option<String> {
    let version = NSProcessInfo::processInfo().operatingSystemVersion();
    Some(format!(
        "macOS {}.{}",
        version.majorVersion, version.minorVersion
    ))
}
