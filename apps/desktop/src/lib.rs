//! Zooslick for macOS, Windows and Linux. Draws what `zooslick-core` prepares.

mod account_view;
pub mod accounts;
pub mod add_emoji;
mod channel_tabs;
mod channels;
pub mod composer;
pub mod content;
mod dialog;
mod emoji_picker;
mod feed;
mod files;
pub mod gallery;
mod gif_picker;
mod icons;
pub mod image_loader;
mod keymap;
mod keys;
mod later;
pub mod lightbox;
mod list_page;
pub mod login;
mod message_card;
mod message_details;
mod message_dialogs;
mod message_row;
mod messages_view;
mod notify;
mod outgoing;
pub mod people;
mod platform;
mod rail;
mod search;
pub mod settings;
mod shortcuts_window;
pub mod sidebar;
mod single_instance;
mod status;
mod switcher;
pub mod theme;
mod thread_footer;
mod thread_pane;
mod threads_view;
pub mod timeline;
mod unreads;
#[cfg(target_os = "macos")]
mod video;
mod when;
mod window_bounds;
pub mod workspace;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use async_channel::Receiver;
use gpui_kit::{
    component::{
        TitleBar,
        input::{Copy, Cut, Paste, Redo, SelectAll, Undo},
    },
    *,
};
use zooslick_core::Core;

use accounts::{Accounts, GlobalAccounts};
use keys::Keys;
use workspace::Workspace;

actions!(
    zooslick,
    [Quit, Hide, HideOthers, ShowAll, CloseWindow, Minimize, Zoom]
);

pub(crate) struct GlobalCore(Arc<Core>);

impl Global for GlobalCore {}

fn core(cx: &App) -> Arc<Core> {
    cx.global::<GlobalCore>().0.clone()
}

/// For what the person did not ask for and cannot help with.
fn log_error<T>(result: zooslick_core::Result<T>) {
    if let Err(e) = result {
        tracing::error!("{e}");
    }
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .init();
    if let Err(e) = start() {
        eprintln!("Zooslick cannot start: {e}");
        std::process::exit(1);
    }
}

fn start() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|arg| arg == "--gallery") {
        gallery::run();
        return Ok(());
    }
    let dir = data_dir()?;
    let links: Vec<_> = std::env::args()
        .filter(|arg| arg.starts_with("zulip:"))
        .collect();
    let (opened, openings) = async_channel::unbounded();
    if !single_instance::claim(&dir, &links, opened.clone())? {
        return Ok(());
    }
    if !links.is_empty() {
        opened.try_send(links)?;
    }
    let (keys, changes) = Keys::new();
    let keys = Arc::new(keys);
    let core = Core::new(&dir.join("zooslick.db"), keys.clone())?;
    let core = Arc::new(core.with_image_cache(image_dir(&dir)));

    let app = gpui_kit::application().with_assets(icons::Icons);
    // the app may run without a window; a click on its Dock icon brings one back
    app.on_reopen(show_window);
    app.on_open_urls(move |links| {
        let _ = opened.try_send(links);
    });
    app.run(move |cx| {
        init(core.clone(), cx);
        show_window(cx);
        cx.spawn(async move |cx| {
            // before links, or a new sign-in could be connected twice
            connect_all(&keys, &core, cx).await;
            follow_openings(openings, cx).await;
        })
        .detach();
        cx.spawn(async move |cx| save_keys(changes, cx).await)
            .detach();
    });
    Ok(())
}

async fn connect_all(keys: &Keys, core: &Core, cx: &mut AsyncApp) {
    if let Err(e) = keys::load(keys, core, cx).await {
        tracing::error!("cannot read the keys: {e}");
    }
    cx.update(|cx| {
        Accounts::global(cx).update(cx, |accounts, cx| match core.accounts() {
            Ok(saved) => saved.iter().for_each(|a| accounts.connect(a.id, cx)),
            Err(e) => tracing::error!("cannot read the accounts: {e}"),
        });
    });
}

async fn save_keys(changes: Receiver<keys::Change>, cx: &mut AsyncApp) {
    while let Ok(change) = changes.recv().await {
        let Err(e) = keys::save(change, cx).await else {
            continue;
        };
        tracing::error!("cannot change the key storage: {e}");
        cx.update(|cx| {
            Accounts::global(cx).update(cx, |accounts, cx| {
                let text = "The system's key storage refused a change. \
                    You may have to sign in again after a restart.";
                accounts.notice = Some(text.into());
                cx.notify();
            });
        });
    }
}

/// Links for us, or just another start of the app.
async fn follow_openings(openings: Receiver<Vec<String>>, cx: &mut AsyncApp) {
    while let Ok(links) = openings.recv().await {
        cx.update(|cx| {
            show_window(cx);
            cx.activate(true);
            let accounts = Accounts::global(cx);
            for link in links {
                accounts.update(cx, |accounts, cx| accounts.open_link(&link, cx));
            }
        });
    }
}

/// Everything the views need before the first window opens.
pub fn init(core: Arc<Core>, cx: &mut App) {
    gpui_kit::init(cx);
    theme::init(cx);
    cx.set_global(GlobalCore(core));
    settings::init(cx);
    let accounts = cx.new(Accounts::new);
    cx.set_global(GlobalAccounts(accounts));
    notify::init(cx);
    keymap::init(cx);
    sidebar::init(cx);
    timeline::init(cx);
    emoji_picker::init(cx);
    gif_picker::init(cx);
    lightbox::init(cx);
    #[cfg(target_os = "macos")]
    video::init(cx);
    message_row::init(cx);
    threads_view::init(cx);
    feed::init(cx);
    messages_view::init(cx);
    composer::init(cx);
    switcher::init(cx);
    search::init(cx);
    init_menus(cx);
    platform::init(cx);
}

/// `ZOOSLICK_DATA_DIR` keeps test runs away from the real data.
fn data_dir() -> std::io::Result<PathBuf> {
    let dir = std::env::var_os("ZOOSLICK_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(dirs::data_local_dir()?.join("Zooslick")))
        .ok_or_else(|| std::io::Error::other("no folder for app data"))?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Where the system may delete, and no backup looks.
fn image_dir(data: &Path) -> PathBuf {
    match dirs::cache_dir() {
        Some(dir) if std::env::var_os("ZOOSLICK_DATA_DIR").is_none() => dir.join("Zooslick/images"),
        _ => data.join("images"),
    }
}

/// Not that of a video.
fn main_window(cx: &App) -> Option<AnyWindowHandle> {
    #[cfg(target_os = "macos")]
    let video = video::window(cx);
    #[cfg(not(target_os = "macos"))]
    let video = None;
    let mut windows = cx.windows().into_iter();
    windows.find(|window| Some(*window) != video)
}

/// Opens the window, or brings it to the front.
fn show_window(cx: &mut App) {
    if let Some(window) = main_window(cx) {
        let _ = window.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let (window_bounds, display_id) = window_bounds::restore(&core(cx), cx);
    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        display_id,
        window_min_size: Some(size(px(600.), px(400.))),
        app_id: Some("com.zooslick.app".into()),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        window.set_window_title("Zooslick");
        cx.new(|cx| Workspace::new(window, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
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
        Menu::new("Zooslick").items([
            MenuItem::action("Settings…", keymap::OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Zooslick", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Zooslick", Quit),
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
        Menu::new("Go").items([
            MenuItem::action("Quick Switcher", keymap::QuickSwitcher),
            MenuItem::action("Search This Conversation", keymap::SearchHere),
            MenuItem::action("Search Everywhere", keymap::SearchEverywhere),
            MenuItem::separator(),
            MenuItem::action("Back", keymap::Back),
            MenuItem::action("Forward", keymap::Forward),
            MenuItem::separator(),
            MenuItem::action("Threads", keymap::OpenThreads),
            MenuItem::action("Activity", keymap::OpenActivity),
            MenuItem::action("Browse Channels", keymap::BrowseChannels),
            MenuItem::action("People", keymap::ShowPeople),
            MenuItem::separator(),
            MenuItem::action("New Message", keymap::NewMessage),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        Menu::new("Help").items([MenuItem::action(
            "Keyboard Shortcuts",
            keymap::ShowShortcuts,
        )]),
    ]);
}

/// `secondary` is Cmd on macOS and Ctrl elsewhere.
pub(crate) fn key(keys: &str, action: impl Action, context: Option<&str>, cx: &App) -> KeyBinding {
    binding(keys, Box::new(action), context, cx)
}

fn binding(keys: &str, action: Box<dyn Action>, context: Option<&str>, cx: &App) -> KeyBinding {
    let context = context.map(|c| KeyBindingContextPredicate::parse(c).expect("valid").into());
    KeyBinding::load(keys, action, context, false, None, cx).expect("valid keys")
}
