use gpui_kit::{
    component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo},
    *,
};

use crate::{
    closing,
    features::{
        library::{SECTIONS, Section},
        playback::{Panel, Repeat, Sleep, Status},
    },
    server::AlbumOrder,
};

pub const LIBRARY: &str = "Library";
pub const SETTINGS: &str = "Settings";
const LIBRARY_NOT_TYPING: &str = "Library && !Input";

actions!(
    naviwave,
    [
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        CloseWindow,
        ShowMainWindow,
        OpenSettings,
        Minimise,
        Zoom,
        FullScreen,
        NewPlaylist,
        NewSmartPlaylist,
        Search,
        FilterPage,
        Back,
        ToggleQueue,
        ToggleLyrics,
        ToggleMiniPlayer,
        ExpandLyrics,
        CollapseLyrics,
        TogglePlayback,
        NextSong,
        PreviousSong,
        SkipForward,
        SkipBackward,
        VolumeUp,
        VolumeDown,
        ToggleMute,
        ToggleShuffle,
        ToggleFavorite,
        PlaySelected,
    ]
);

#[derive(Clone, PartialEq, Action)]
#[action(namespace = naviwave, no_json)]
pub struct Show(pub Section);

#[derive(Clone, PartialEq, Action)]
#[action(namespace = naviwave, no_json)]
pub struct SelectSong {
    pub down: bool,
    pub extend: bool,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = naviwave, no_json)]
pub struct SetRepeat(pub Repeat);

#[derive(Clone, PartialEq, Action)]
#[action(namespace = naviwave, no_json)]
pub struct SetSleep(pub Option<Sleep>);

pub fn init(cx: &mut App) {
    let library = Some(LIBRARY);
    bind("secondary-q", Quit, None, cx);
    bind("secondary-w", CloseWindow, None, cx);
    bind("secondary-n", NewPlaylist, library, cx);
    bind("alt-secondary-n", NewSmartPlaylist, library, cx);
    bind("secondary-f", Search, library, cx);
    bind("secondary-f", Search, Some(SETTINGS), cx);
    bind("alt-secondary-f", FilterPage, library, cx);
    bind("secondary-[", Back, library, cx);
    bind("alt-secondary-u", ToggleQueue, library, cx);
    bind("alt-secondary-l", ToggleLyrics, library, cx);
    bind("shift-secondary-m", ToggleMiniPlayer, library, cx);
    bind("alt-shift-secondary-l", ExpandLyrics, library, cx);
    bind("escape", CollapseLyrics, library, cx);
    bind("space", TogglePlayback, Some(LIBRARY_NOT_TYPING), cx);
    for (key, down) in [("up", false), ("down", true)] {
        for (keys, extend) in [(key.to_owned(), false), (format!("shift-{key}"), true)] {
            let select = SelectSong { down, extend };
            bind(&keys, select, Some(LIBRARY_NOT_TYPING), cx);
        }
    }
    bind("enter", PlaySelected, Some(LIBRARY_NOT_TYPING), cx);
    bind("secondary-a", SelectAll, Some(LIBRARY_NOT_TYPING), cx);
    bind("secondary-right", NextSong, library, cx);
    bind("secondary-left", PreviousSong, library, cx);
    bind("alt-secondary-right", SkipForward, library, cx);
    bind("alt-secondary-left", SkipBackward, library, cx);
    bind("secondary-up", VolumeUp, library, cx);
    bind("secondary-down", VolumeDown, library, cx);
    bind("alt-secondary-down", ToggleMute, library, cx);
    bind("secondary-s", ToggleShuffle, library, cx);
    bind("secondary-d", ToggleFavorite, library, cx);
    let numbered = SECTIONS.into_iter().filter(|section| {
        !matches!(
            section,
            Section::Years | Section::Albums(AlbumOrder::Random)
        )
    });
    for (section, number) in numbered.zip(1..) {
        bind(&format!("secondary-{number}"), Show(section), library, cx);
    }
    bind("secondary-,", OpenSettings, library, cx);
    if cfg!(target_os = "macos") {
        bind("cmd-h", Hide, None, cx);
        bind("alt-cmd-h", HideOthers, None, cx);
        bind("cmd-m", Minimise, None, cx);
        bind("ctrl-cmd-f", FullScreen, None, cx);
    }

    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &CloseWindow, cx| on_window(cx, closing::close));
    cx.on_action(|_: &ShowMainWindow, cx| cx.defer(closing::show));
    cx.on_action(|_: &Minimise, cx| on_window(cx, |window, _| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| on_window(cx, |window, _| window.zoom_window()));
    cx.on_action(|_: &FullScreen, cx| on_window(cx, |window, _| window.toggle_fullscreen()));
}

fn bind(keys: &str, action: impl Action, context: Option<&str>, cx: &mut App) {
    let context = context.map(|context| {
        KeyBindingContextPredicate::parse(context)
            .expect("shortcut contexts are valid")
            .into()
    });
    let binding = KeyBinding::load(keys, Box::new(action), context, false, None, cx)
        .expect("shortcut keys are valid");
    cx.bind_keys([binding]);
}

fn on_window(cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            window.update(cx, |_, window, cx| act(window, cx)).ok();
        }
    });
}

pub fn show(status: Status, cx: &App) {
    let repeat = |name: &'static str, repeat| {
        MenuItem::action(name, SetRepeat(repeat)).checked(status.repeat == repeat)
    };
    let sleep = |name: &'static str, sleep| {
        MenuItem::action(name, SetSleep(sleep)).checked(status.sleep == sleep)
    };
    let sleeps = Sleep::ALL.map(|choice| sleep(choice.title(), Some(choice)));
    let sections = SECTIONS.map(|section| MenuItem::action(section.title(), Show(section)));
    cx.set_menus([
        Menu::new("Naviwave").items([
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Naviwave", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Naviwave", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Playlist…", NewPlaylist),
            MenuItem::action("New Smart Playlist…", NewSmartPlaylist),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action("Search", Search),
            MenuItem::action("Filter Page", FilterPage),
        ]),
        Menu::new("View").items(sections.into_iter().chain([
            MenuItem::separator(),
            MenuItem::action("Back", Back),
            MenuItem::action("Queue", ToggleQueue).checked(status.panel == Some(Panel::Queue)),
            MenuItem::action("Lyrics", ToggleLyrics).checked(status.panel == Some(Panel::Lyrics)),
            MenuItem::action("Expand Lyrics", ExpandLyrics).checked(status.expanded),
            MenuItem::separator(),
            MenuItem::action("Full Screen", FullScreen),
        ])),
        Menu::new("Playback").items([
            MenuItem::action(
                if status.playing { "Pause" } else { "Play" },
                TogglePlayback,
            ),
            MenuItem::action("Next Song", NextSong),
            MenuItem::action("Previous Song", PreviousSong),
            MenuItem::separator(),
            MenuItem::action("Skip Forward 10 Seconds", SkipForward),
            MenuItem::action("Skip Back 10 Seconds", SkipBackward),
            MenuItem::separator(),
            MenuItem::action("Increase Volume", VolumeUp),
            MenuItem::action("Decrease Volume", VolumeDown),
            MenuItem::action("Mute", ToggleMute).checked(status.muted),
            MenuItem::separator(),
            MenuItem::action("Shuffle", ToggleShuffle).checked(status.shuffled),
            MenuItem::submenu(Menu::new("Repeat").items([
                repeat("Off", Repeat::Off),
                repeat("All", Repeat::All),
                repeat("One Song", Repeat::One),
            ])),
            MenuItem::submenu(
                Menu::new("Sleep Timer").items([sleep("Off", None)].into_iter().chain(sleeps)),
            ),
            MenuItem::separator(),
            MenuItem::action("Favorite Song", ToggleFavorite).checked(status.starred),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimise", Minimise),
            MenuItem::action("Zoom", Zoom),
            MenuItem::action("Close", CloseWindow),
            MenuItem::separator(),
            MenuItem::action("Naviwave", ShowMainWindow),
            MenuItem::action("Mini Player", ToggleMiniPlayer),
        ]),
    ]);
}
