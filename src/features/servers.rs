use gpui_kit::{
    component::{
        ActiveTheme as _,
        menu::{PopupMenu, PopupMenuItem},
    },
    *,
};

use crate::config::Account;

pub fn server_items(
    menu: PopupMenu,
    accounts: &[Account],
    current: Option<&Account>,
    choose: impl Fn(&Account, &mut Window, &mut App) + Clone + 'static,
) -> PopupMenu {
    accounts.iter().fold(menu, |menu, account| {
        let host = SharedString::from(account.host());
        let username = SharedString::from(account.username.clone());
        let label = format!("{host}, {username}");
        let (account, choose) = (account.clone(), choose.clone());
        menu.item(
            PopupMenuItem::element(move |_, cx| {
                div()
                    .py_1()
                    .min_w_0()
                    .child(div().truncate().child(host.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(username.clone()),
                    )
            })
            .accessibility_label(label)
            .checked(current == Some(&account))
            .on_click(move |_, window, cx| choose(&account, window, cx)),
        )
    })
}
