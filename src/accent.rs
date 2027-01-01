use gpui_kit::{
    component::{
        ActiveTheme as _, Theme,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
        slider::Slider,
    },
    *,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

const HIGHLIGHT: f32 = 0.2;
const TEXT_SELECTION: f32 = 0.3;
const BRIGHT: f32 = 0.45;

#[derive(Default)]
pub struct Artwork(Option<Hsla>);

impl Global for Artwork {}

#[derive(Clone, Copy)]
pub struct Accent {
    color: Hsla,
    hover: Hsla,
    active: Hsla,
    text: Hsla,
}

impl Accent {
    pub fn of(tint: Option<Hsla>, cx: &App) -> Self {
        let theme = cx.theme();
        match tint {
            Some(tint) => Self::new(readable(tint, theme.is_dark()), theme.is_dark()),
            None => Self {
                color: theme.primary,
                hover: theme.primary_hover,
                active: theme.primary_active,
                text: theme.primary_foreground,
            },
        }
    }

    fn new(color: Hsla, dark: bool) -> Self {
        let shade = if dark { white() } else { black() };
        Self {
            color,
            hover: color.blend(shade.opacity(0.1)),
            active: color.blend(black().opacity(0.2)),
            text: text_on(color),
        }
    }

    pub fn button(self, button: Button, cx: &App) -> Button {
        let variant = ButtonCustomVariant::new(cx)
            .foreground(self.text)
            .hover(self.hover)
            .active(self.active);
        button.custom(variant).bg(self.color)
    }

    pub fn slider(self, slider: Slider) -> Slider {
        slider.bg(self.color)
    }
}

pub fn follow(tint: Option<Hsla>, cx: &mut App) {
    if artwork(cx) != tint {
        cx.set_global(Artwork(tint));
    }
}

pub fn system_colors(cx: &App) -> Option<(Hsla, Hsla)> {
    let accent = system(Theme::global(cx).is_dark())?;
    Some((accent, text_on(accent)))
}

fn text_on(accent: Hsla) -> Hsla {
    if luminance(accent) > BRIGHT {
        black()
    } else {
        white()
    }
}

fn artwork(cx: &App) -> Option<Hsla> {
    cx.try_global::<Artwork>().and_then(|artwork| artwork.0)
}

fn readable(tint: Hsla, dark: bool) -> Hsla {
    let lightness = match dark {
        true => tint.l.clamp(0.6, 0.75),
        false => tint.l.clamp(0.3, 0.45),
    };
    Hsla {
        l: lightness,
        ..tint
    }
}

pub fn apply(cx: &mut App) {
    let dark = Theme::global(cx).is_dark();
    let chosen = artwork(cx).map(|tint| readable(tint, dark));
    let Some(accent) = chosen.or_else(|| system(dark)) else {
        return;
    };
    let Accent {
        hover,
        active,
        text,
        ..
    } = Accent::new(accent, dark);
    Theme::update(cx, |theme| {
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

#[cfg(target_os = "linux")]
fn system(_: bool) -> Option<Hsla> {
    portal::accent()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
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
    #[cfg(target_os = "linux")]
    std::thread::spawn(move || portal::watch(sender));
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    drop(sender);
    receiver
}

#[cfg(target_os = "linux")]
mod portal {
    use std::sync::Mutex;

    use gpui_kit::{Hsla, Rgba};
    use tokio::sync::mpsc::UnboundedSender;
    use zbus::{
        blocking::{Connection, Proxy},
        zvariant::{OwnedValue, Value},
    };

    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "accent-color";

    static ACCENT: Mutex<Option<Hsla>> = Mutex::new(None);

    pub fn accent() -> Option<Hsla> {
        *ACCENT.lock().ok()?
    }

    pub fn watch(sender: UnboundedSender<()>) -> zbus::Result<()> {
        let connection = Connection::session()?;
        let settings = Proxy::new(
            &connection,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )?;
        let changes =
            settings.receive_signal_with_args("SettingChanged", &[(0, NAMESPACE), (1, KEY)])?;
        let current: zbus::Result<OwnedValue> = settings
            .call("ReadOne", &(NAMESPACE, KEY))
            .or_else(|_| settings.call("Read", &(NAMESPACE, KEY)));
        if let Ok(value) = current {
            keep(&value, &sender);
        }
        for change in changes {
            let (_, _, value): (String, String, OwnedValue) = change.body().deserialize()?;
            keep(&value, &sender);
        }
        Ok(())
    }

    fn keep(value: &Value, sender: &UnboundedSender<()>) {
        if let Ok(mut accent) = ACCENT.lock() {
            *accent = color(value);
        }
        sender.send(()).ok();
    }

    fn color(value: &Value) -> Option<Hsla> {
        if let Value::Value(inner) = value {
            return color(inner);
        }
        let owned = value.try_clone().ok()?;
        let parts: [f64; 3] = match value {
            Value::Array(_) => Vec::<f64>::try_from(owned).ok()?.try_into().ok()?,
            _ => <(f64, f64, f64)>::try_from(owned).ok()?.into(),
        };
        let valid = parts.iter().all(|part| (0. ..=1.).contains(part));
        valid.then(|| {
            let [r, g, b] = parts.map(|part| part as f32);
            Hsla::from(Rgba { r, g, b, a: 1. })
        })
    }
}
