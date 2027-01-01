use gpui_kit::*;

use super::Library;

pub struct Content {
    library: WeakEntity<Library>,
    _subscriptions: Vec<Subscription>,
}

impl Content {
    pub fn new(
        library: &Entity<Library>,
        mut subscriptions: Vec<Subscription>,
        cx: &mut Context<Self>,
    ) -> Self {
        subscriptions.push(follow(library, cx));
        Self {
            library: library.downgrade(),
            _subscriptions: subscriptions,
        }
    }
}

impl Render for Content {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self
            .library
            .update(cx, |library, cx| library.content(window, cx));
        div().size_full().children(content.ok())
    }
}

pub fn follow<T: 'static>(read: &Entity<T>, cx: &mut Context<Content>) -> Subscription {
    cx.observe(read, |_, _, cx| cx.notify())
}
