#[cfg(target_os = "macos")]
pub fn show_icon() {
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{MainThreadMarker, NSBundle, NSData};

    if NSBundle::mainBundle().bundleIdentifier().is_some() {
        return;
    }
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../assets/Naviwave.icns"));
    if let Some(icon) = NSImage::initWithData(main.alloc(), &data) {
        unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(Some(&icon)) };
    }
}

#[cfg(not(target_os = "macos"))]
pub fn show_icon() {}
