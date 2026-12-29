use gpui_kit::{component::Theme, *};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

const HIGHLIGHT: f32 = 0.2;
const TEXT_SELECTION: f32 = 0.3;
const BRIGHT: f32 = 0.45;

pub fn apply(cx: &mut App) {
    let Some(accent) = system(Theme::global(cx).is_dark()) else {
        return;
    };
    let text = if luminance(accent) > BRIGHT {
        black()
    } else {
        white()
    };
    Theme::update(cx, |theme| {
        let shade = if theme.is_dark() { white() } else { black() };
        let hover = accent.blend(shade.opacity(0.1));
        let active = accent.blend(black().opacity(0.2));
        let colors = &mut theme.colors;
        colors.primary = accent;
        colors.primary_hover = hover;
        colors.primary_active = active;
        colors.primary_foreground = text;
        colors.button_primary = accent;
        colors.button_primary_hover = hover;
        colors.button_primary_active = active;
        colors.button_primary_foreground = text;
        colors.sidebar_primary = accent;
        colors.sidebar_primary_foreground = text;
        colors.slider_bar = accent;
        colors.slider_thumb = white();
        colors.progress_bar = accent;
        colors.ring = accent;
        colors.caret = accent;
        colors.link = accent;
        colors.link_hover = accent;
        colors.link_active = accent;
        colors.selection = accent.opacity(TEXT_SELECTION);
        colors.list_active = accent.opacity(HIGHLIGHT);
        colors.list_active_border = accent;
        colors.drag_border = accent;
        colors.drop_target = accent.opacity(HIGHLIGHT);
    });
}

fn luminance(color: Hsla) -> f32 {
    let color = color.to_rgb();
    let linear = |part: f32| {
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

#[cfg(target_os = "macos")]
fn system(dark: bool) -> Option<Hsla> {
    use std::cell::Cell;

    use block2::StackBlock;
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSColorSpace,
    };

    let name = unsafe {
        if dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    let found = Cell::new(None);
    let read = || {
        let accent = NSColor::controlAccentColor();
        let accent = accent.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace());
        found.set(accent.map(|accent| Rgba {
            r: accent.redComponent() as f32,
            g: accent.greenComponent() as f32,
            b: accent.blueComponent() as f32,
            a: 1.,
        }));
    };
    let appearance = NSAppearance::appearanceNamed(name)?;
    appearance.performAsCurrentDrawingAppearance(&StackBlock::new(read));
    found.get().map(Hsla::from)
}

#[cfg(not(target_os = "macos"))]
fn system(_: bool) -> Option<Hsla> {
    None
}

pub fn changes() -> UnboundedReceiver<()> {
    let (sender, receiver) = unbounded_channel();
    #[cfg(target_os = "macos")]
    {
        use block2::RcBlock;
        use objc2_app_kit::NSSystemColorsDidChangeNotification;
        use objc2_foundation::NSNotificationCenter;

        let changed = RcBlock::new(move |_| {
            sender.send(()).ok();
        });
        unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSSystemColorsDidChangeNotification),
                None,
                None,
                &changed,
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    drop(sender);
    receiver
}
