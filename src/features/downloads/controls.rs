use gpui_kit::{
    assets::IconName,
    component::{
        Disableable as _, Sizable as _, WindowExt as _,
        button::{Button, ButtonVariant, ButtonVariants as _},
        dialog::DialogButtonProps,
        menu::{PopupMenu, PopupMenuItem},
        progress::Progress as ProgressBar,
    },
    *,
};

use super::{Downloads, Progress, Target};

pub fn download_button(
    name: &str,
    target: Target,
    downloads: &Entity<Downloads>,
    cx: &App,
) -> Button {
    let state = downloads.read(cx);
    let removable = state.is_removable(&target);
    let empty = matches!(&target, Target::Songs(songs) if songs.is_empty());
    let progress = state.progress(&target);
    let percent = state.percent(&target, cx);
    let title = SharedString::from(format!("Remove the download of “{name}”?"));
    let downloads = downloads.clone();
    let button = Button::new("download").ghost();
    let button = match progress {
        Progress::Missing => button
            .icon(IconName::Download)
            .tooltip("Download")
            .disabled(empty),
        Progress::Running { done, total } => button
            .icon(IconName::Download)
            .child(
                ProgressBar::new("download-progress")
                    .value(percent)
                    .xsmall()
                    .w(px(40.)),
            )
            .tooltip(if removable {
                format!("Cancel download ({done} of {total} done)")
            } else {
                format!("Downloading with a playlist ({done} of {total} done)")
            }),
        Progress::Saved => button.icon(IconName::CircleCheck).tooltip(if removable {
            "Remove download"
        } else {
            "Downloaded with a playlist"
        }),
    };
    button.on_click(move |_, window, cx| match progress {
        Progress::Missing => downloads.update(cx, |it, cx| it.add(&target, cx)),
        _ if !removable => {}
        Progress::Running { .. } => downloads.update(cx, |it, cx| it.remove(&target, cx)),
        Progress::Saved => {
            let target = target.clone();
            confirm(title.clone(), &downloads, window, cx, move |it, cx| {
                it.remove(&target, cx);
            });
        }
    })
}

pub fn download_item(
    menu: PopupMenu,
    target: Target,
    downloads: &Entity<Downloads>,
    cx: &App,
) -> PopupMenu {
    let state = downloads.read(cx);
    let progress = state.progress(&target);
    let empty = matches!(&target, Target::Songs(songs) if songs.is_empty());
    let (label, icon, disabled) = match progress {
        Progress::Missing => ("Download", IconName::Download, empty),
        Progress::Running { .. } => ("Cancel download", IconName::X, !state.is_removable(&target)),
        Progress::Saved => (
            "Remove download",
            IconName::Trash,
            !state.is_removable(&target),
        ),
    };
    let downloads = downloads.clone();
    menu.item(
        PopupMenuItem::new(label)
            .icon(icon)
            .disabled(disabled)
            .on_click(move |_, _, cx| {
                downloads.update(cx, |it, cx| match progress {
                    Progress::Missing => it.add(&target, cx),
                    _ => it.remove(&target, cx),
                });
            }),
    )
}

pub fn confirm_remove_all(downloads: &Entity<Downloads>, window: &mut Window, cx: &mut App) {
    let title = "Remove all downloads?".into();
    confirm(title, downloads, window, cx, |it, cx| it.remove_all(cx));
}

fn confirm(
    title: SharedString,
    downloads: &Entity<Downloads>,
    window: &mut Window,
    cx: &mut App,
    remove: impl Fn(&mut Downloads, &mut Context<Downloads>) + Clone + 'static,
) {
    let downloads = downloads.clone();
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let (downloads, remove) = (downloads.clone(), remove.clone());
        dialog
            .title(title.clone())
            .description("The music stays on your server, and you can download it again.")
            .button_props(
                DialogButtonProps::default()
                    .ok_text("Remove")
                    .ok_variant(ButtonVariant::Danger)
                    .show_cancel(true),
            )
            .on_ok(move |_, _, cx| {
                downloads.update(cx, |it, cx| remove(it, cx));
                true
            })
    });
}
