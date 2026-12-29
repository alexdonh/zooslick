//! Zoolip for macOS, Windows and Linux. Draws what `zoolip-core` prepares.

pub mod theme;
mod window_bounds;
pub mod workspace;

use std::{path::PathBuf, sync::Arc};

use gpui_kit::{
    component::TitleBar,
    component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo},
    *,
};
use zoolip_core::{Core, Result, SecretStore};

use workspace::Workspace;

actions!(
    zoolip,
    [Quit, Hide, HideOthers, ShowAll, CloseWindow, Minimize, Zoom]
);

/// The core, for every view.
pub struct AppCore(pub Arc<Core>);

impl Global for AppCore {}

pub fn run() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .init();
    let core = match open_core() {
        Ok(core) => Arc::new(core),
        Err(e) => {
            eprintln!("Zoolip cannot open its data: {e}");
            std::process::exit(1);
        }
    };
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    // macOS keeps an app running without windows; a click on its Dock icon brings one back
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_window(cx);
        }
    });
    app.run(move |cx| {
        init(core, cx);
        open_window(cx);
        cx.activate(true);
    });
}

/// Everything the views need before the first window opens.
pub fn init(core: Arc<Core>, cx: &mut App) {
    gpui_kit::init(cx);
    theme::init(cx);
    cx.set_global(AppCore(core));
    init_menus(cx);
}

/// `ZOOLIP_DATA_DIR` keeps test runs away from the real data.
fn data_dir() -> std::io::Result<PathBuf> {
    let dir = std::env::var_os("ZOOLIP_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(dirs::data_local_dir()?.join("Zoolip")))
        .ok_or_else(|| std::io::Error::other("no folder for app data"))?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn open_core() -> std::result::Result<Core, Box<dyn std::error::Error>> {
    let database = data_dir()?.join("zoolip.db");
    Ok(Core::new(&database, Arc::new(NoSecrets))?)
}

// replaced by the system's key storage in P4.3
struct NoSecrets;

impl SecretStore for NoSecrets {
    fn get(&self, _: String) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn set(&self, _: String, _: Vec<u8>) -> Result<()> {
        Err(zoolip_core::Error::Secret("not supported yet".into()))
    }
    fn delete(&self, _: String) -> Result<()> {
        Ok(())
    }
}

fn open_window(cx: &mut App) {
    let core = cx.global::<AppCore>().0.clone();
    let (window_bounds, display_id) = window_bounds::restore(&core, cx);
    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        display_id,
        window_min_size: Some(size(px(600.), px(400.))),
        app_id: Some("com.zoolip.app".into()),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        window.set_window_title("Zoolip");
        cx.new(|cx| Workspace::new(window, cx))
    })
    .detach_and_log_err(cx);
}

fn init_menus(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    let mut keys = vec![
        key("secondary-q", Quit, None, cx),
        key("secondary-w", CloseWindow, None, cx),
    ];
    if cfg!(target_os = "macos") {
        keys.extend([
            key("cmd-h", Hide, None, cx),
            key("alt-cmd-h", HideOthers, None, cx),
            key("cmd-m", Minimize, None, cx),
        ]);
    }
    cx.bind_keys(keys);
    cx.set_menus([
        Menu::new("Zoolip").items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Zoolip", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Zoolip", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
    ]);
}

/// `secondary` is Cmd on macOS and Ctrl elsewhere.
pub(crate) fn key(keys: &str, action: impl Action, context: Option<&str>, cx: &App) -> KeyBinding {
    let context = context.map(|c| KeyBindingContextPredicate::parse(c).expect("valid").into());
    KeyBinding::load(keys, Box::new(action), context, false, None, cx).expect("valid keys")
}
