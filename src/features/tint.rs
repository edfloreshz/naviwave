use gpui_kit::{component::ActiveTheme as _, *};

const HEIGHT: Pixels = px(420.);
const HUES: usize = 24;
const SAMPLES: usize = 10_000;
const COLOURFUL: f32 = 0.05;

pub fn tint_of(image: &RenderImage) -> Option<Hsla> {
    let pixels = image.as_bytes(0)?.as_chunks::<4>().0;
    let step = (pixels.len() / SAMPLES).max(1);
    let mut hues = [[0f32; 4]; HUES];
    let mut all = [0f32; 4];
    let mut colour = 0.;
    for &[blue, green, red, alpha] in pixels.iter().step_by(step) {
        if alpha < 128 {
            continue;
        }
        let [red, green, blue] = [red, green, blue].map(|part| f32::from(part) / 255.);
        let chroma = red.max(green).max(blue) - red.min(green).min(blue);
        let hue = Hsla::from(solid(red, green, blue)).h;
        let bucket = &mut hues[(hue * HUES as f32) as usize % HUES];
        for (sums, weight) in [(bucket, chroma), (&mut all, 1.)] {
            for (sum, part) in sums.iter_mut().zip([red, green, blue, 1.]) {
                *sum += part * weight;
            }
        }
        colour += chroma;
    }
    let main = match colour > all[3] * COLOURFUL {
        true => hues.into_iter().max_by(|a, b| a[3].total_cmp(&b[3]))?,
        false => all,
    };
    let [red, green, blue, weight] = main;
    (weight > 0.).then(|| solid(red / weight, green / weight, blue / weight).into())
}

fn solid(r: f32, g: f32, b: f32) -> Rgba {
    Rgba { r, g, b, a: 1. }
}

pub fn glow(tint: Hsla, cx: &App) -> Div {
    let (saturation, lightness, strength) = match cx.theme().is_dark() {
        true => (tint.s, tint.l.clamp(0.3, 0.45), 0.55),
        false => (tint.s.min(0.65), tint.l.clamp(0.6, 0.7), 0.28),
    };
    let top = Hsla {
        s: saturation,
        l: lightness,
        a: strength,
        ..tint
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(HEIGHT)
        .bg(linear_gradient(
            180.,
            linear_color_stop(top, 0.),
            linear_color_stop(top.opacity(0.), 1.),
        ))
}
