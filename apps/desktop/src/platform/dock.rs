use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::NSString;

pub(super) fn set_badge(unread: u32) {
    // tests run on other threads and have no Dock
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let label = (unread > 0).then(|| NSString::from_str(&unread.to_string()));
    let tile = NSApplication::sharedApplication(main).dockTile();
    tile.setBadgeLabel(label.as_deref());
}
