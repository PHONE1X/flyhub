//! The dock's eight lighting generators, plus the green-sparks fix.
//!
//! Ported from Space Station's `useLedEffectRenderer` — including the parts
//! that look wrong, because a "corrected" port would not match the reference:
//! `_hsl` takes `q = l + s - l*s` unconditionally, and `_fade` takes the period
//! and ignores it.
//!
//! The dock plays frames rather than generating them, so every effect is
//! materialised here as 50 frames of 162 colours and uploaded.

use super::dock::*;
use super::pad::{LED_COUNT, ROW_LENGTHS};
use super::round_js;

pub const GAMMA: f64 = 1.4;
pub const LED_FLOOR: u8 = 8;

/// Scale RGB to what the dock's LEDs actually do.
///
/// The LEDs are far from linear: values up to about 8 are dark and above that
/// output is close to `(v/255)^1.4`. Sent raw, the tail of every fade sits in
/// 1..24, where green (lowest forward voltage) lights alone and a moving dark
/// band sparkles instead of fading. Measured on this unit, 17.11.2026.
///
/// So: gamma-1.4 encode (the numbers FlyGlow ships for the same dock), then cut
/// whatever still lands under `floor` to zero.
pub fn encode_frames(frames: &[Vec<(u8, u8, u8)>]) -> Vec<Vec<(u8, u8, u8)>> {
    let mut table = [0u8; 256];
    for v in 0..256usize {
        let encoded = if v == 0 {
            0
        } else {
            round_js(255.0 * (v as f64 / 255.0).powf(1.0 / GAMMA)) as i32
        };
        table[v] = if encoded >= LED_FLOOR as i32 {
            encoded as u8
        } else {
            0
        };
    }
    frames
        .iter()
        .map(|f| {
            f.iter()
                .map(|(r, g, b)| (table[*r as usize], table[*g as usize], table[*b as usize]))
                .collect()
        })
        .collect()
}

/// The "green sparks fix": no channel may land in 1..31.
///
/// When the dock changes frame it walks through dim values, and the green
/// crystal lights first — so a dark band shows moving green specks. Keeping
/// every non-zero channel at 32 or above removes the band the sparks live in.
/// Applied after the gamma encode, it is what turns a fading animation into a
/// clean one.
pub fn apply_spark_floor(frames: &mut [Vec<(u8, u8, u8)>], floor: u8) {
    let floor = floor.max(1);
    for frame in frames.iter_mut() {
        for c in frame.iter_mut() {
            for ch in [&mut c.0, &mut c.1, &mut c.2] {
                if *ch > 0 && *ch < floor {
                    *ch = floor;
                }
            }
        }
    }
}

fn hsv_hue_to_rgb(p: f64, q: f64, t: f64) -> f64 {
    let mut t = t;
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 0.5 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

/// Transcribed HSL, quirks included: `q = l + s - l*s` unconditionally, where
/// the usual conversion picks `l*(1+s)` below mid-lightness. Every call site
/// passes lightness 0.5 and saturation 1, where the two agree.
fn hsl(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let high = l + s - l * s;
    let low = 2.0 * l - high;
    (
        round_js(hsv_hue_to_rgb(low, high, h + 1.0 / 3.0) * 255.0) as u8,
        round_js(hsv_hue_to_rgb(low, high, h) * 255.0) as u8,
        round_js(hsv_hue_to_rgb(low, high, h - 1.0 / 3.0) * 255.0) as u8,
    )
}

fn fade(current: u8, target: u8, step: i32) -> u8 {
    let value = (target as f64 - current as f64) * step as f64 / 50.0 + current as f64;
    if value < 0.0 {
        return 0;
    }
    if value > 255.0 {
        return 255;
    }
    value.floor() as u8
}

fn flat(colour: (u8, u8, u8)) -> Vec<(u8, u8, u8)> {
    vec![colour; LED_COUNT]
}

fn colour_or(colours: &[(u8, u8, u8)], index: usize, fallback: (u8, u8, u8)) -> (u8, u8, u8) {
    colours.get(index).copied().unwrap_or(fallback)
}

const VIEW_W: f64 = 450.0;
const VIEW_H: f64 = 420.0;
const CENTRE_X: f64 = 47.56 * VIEW_W / 100.0;
const CENTRE_Y: f64 = 50.48 * VIEW_H / 100.0;
const PITCH_X: f64 = VIEW_W / 20.0;
const PITCH_Y: f64 = PITCH_X * 0.866_025_403_784_438_6; // sqrt(3)/2

/// (index, x, y) for each LED on the synthetic grid the geometric effects use.
fn lattice() -> Vec<(usize, f64, f64)> {
    let mut out = Vec::with_capacity(LED_COUNT);
    let rows = ROW_LENGTHS.len() as f64;
    let mut index = 0usize;
    for (row, length) in ROW_LENGTHS.iter().enumerate() {
        let left = CENTRE_X - ((*length as f64 - 1.0) * PITCH_X) / 2.0;
        let y = CENTRE_Y + (row as f64 - rows / 2.0) * PITCH_Y;
        for column in 0..*length {
            out.push((index, left + column as f64 * PITCH_X, y));
            index += 1;
        }
    }
    out
}

pub fn close_frames(_colours: &[(u8, u8, u8)]) -> Vec<Vec<(u8, u8, u8)>> {
    vec![flat((0, 0, 0))]
}

pub fn solid_frames(colours: &[(u8, u8, u8)]) -> Vec<Vec<(u8, u8, u8)>> {
    vec![flat(colour_or(colours, 0, FALLBACK_COLOUR))]
}

/// Fade to black one step at a time, then play it backwards. The step count is
/// not fixed: each step scales what is left by `1 - step/50`, so a darker colour
/// reaches black sooner and yields fewer frames.
pub fn breath_frames(colours: &[(u8, u8, u8)]) -> Vec<Vec<(u8, u8, u8)>> {
    if colours.is_empty() {
        return vec![];
    }
    let mut current = colour_or(colours, 0, BLUE);
    let mut frames = vec![flat(current)];
    let mut step = 1;
    while current.0 != 0 || current.1 != 0 || current.2 != 0 {
        current.2 = fade(current.2, 0, step);
        current.0 = fade(current.0, 0, step);
        current.1 = fade(current.1, 0, step);
        frames.push(flat(current));
        step += 1;
    }
    // The mirror, minus both endpoints so neither plays twice.
    let tail: Vec<_> = frames[..frames.len().saturating_sub(1)]
        .iter()
        .skip(1)
        .rev()
        .cloned()
        .collect();
    frames.extend(tail);
    frames
}

pub fn gradient_frames(_colours: &[(u8, u8, u8)]) -> Vec<Vec<(u8, u8, u8)>> {
    (0..50).map(|step| flat(hsl(step as f64 / 50.0, 1.0, 0.5))).collect()
}

pub fn rainbow_frames(direction: u8) -> Vec<Vec<(u8, u8, u8)>> {
    let rows = ROW_LENGTHS.len();
    let mut frames = Vec::with_capacity(50);
    for step in 0..50 {
        let offset = (step as f64 / 50.0) % 1.0;
        let mut frame = vec![(0u8, 0u8, 0u8); LED_COUNT];
        let mut index = 0;
        for (row, length) in ROW_LENGTHS.iter().enumerate() {
            for column in 0..*length {
                let along = if direction == DIR_DOWN {
                    1.0 - row as f64 / rows as f64
                } else if direction == DIR_UP {
                    row as f64 / rows as f64
                } else if direction == DIR_RIGHT {
                    1.0 - column as f64 / *length as f64
                } else {
                    column as f64 / *length as f64
                };
                frame[index] = hsl((offset + along) % 1.0, 1.0, 0.5);
                index += 1;
            }
        }
        frames.push(frame);
    }
    frames
}

pub fn wave_gradient_frames(colours: &[(u8, u8, u8)], direction: u8) -> Vec<Vec<(u8, u8, u8)>> {
    let first = colour_or(colours, 0, (255, 0, 0));
    let second = colour_or(colours, 1, (0, 0, 255));
    let rows = ROW_LENGTHS.len();
    let mut frames = Vec::with_capacity(50);
    for step in 0..50 {
        let phase = step as f64 / 50.0 * std::f64::consts::PI * 2.0;
        let mut frame = vec![(0u8, 0u8, 0u8); LED_COUNT];
        let mut index = 0;
        for (row, length) in ROW_LENGTHS.iter().enumerate() {
            for column in 0..*length {
                let (ripple, mut across) = if direction == DIR_DOWN || direction == DIR_UP {
                    let ripple = if direction == DIR_UP { row } else { rows - 1 - row };
                    (ripple, row as f64 / (rows - 1) as f64)
                } else {
                    let ripple = if direction == DIR_LEFT { column } else { *length - 1 - column };
                    (ripple, column as f64 / (*length - 1) as f64)
                };
                if direction == DIR_UP || direction == DIR_LEFT {
                    across = 1.0 - across;
                }
                let level = (f64::sin(phase + ripple as f64 * 0.3) + 1.0) / 2.0;
                let blend = |a: u8, b: u8| {
                    round_js((a as f64 + (b as f64 - a as f64) * across) * level) as u8
                };
                frame[index] = (blend(first.0, second.0), blend(first.1, second.1), blend(first.2, second.2));
                index += 1;
            }
        }
        frames.push(frame);
    }
    frames
}

pub fn diagonal_flow_frames(colours: &[(u8, u8, u8)]) -> Vec<Vec<(u8, u8, u8)>> {
    let first = colour_or(colours, 0, (255, 0, 0));
    let second = colour_or(colours, 1, (0, 0, 255));
    let lattice = lattice();
    let mut frames = Vec::with_capacity(50);
    for step in 0..50 {
        let phase = step as f64 / 50.0 * std::f64::consts::PI * 2.0;
        let mut frame = vec![(0u8, 0u8, 0u8); LED_COUNT];
        for (index, x, y) in &lattice {
            let angle = f64::atan2(y - CENTRE_Y, x - CENTRE_X) + phase;
            let turn = ((angle + std::f64::consts::PI) / (std::f64::consts::PI * 2.0)) % 1.0;
            let across = if turn < 0.5 { turn * 2.0 } else { 2.0 - turn * 2.0 };
            let blend = |a: u8, b: u8| round_js(a as f64 + (b as f64 - a as f64) * across) as u8;
            frame[*index] = (blend(first.0, second.0), blend(first.1, second.1), blend(first.2, second.2));
        }
        frames.push(frame);
    }
    frames
}

pub fn pulse_frames(colours: &[(u8, u8, u8)]) -> Vec<Vec<(u8, u8, u8)>> {
    let first = colour_or(colours, 0, (255, 0, 0));
    let lattice = lattice();
    let furthest = lattice
        .iter()
        .map(|(_, x, y)| ((x - CENTRE_X).powi(2) + (y - CENTRE_Y).powi(2)).sqrt())
        .fold(0.0f64, f64::max)
        .max(1.0);
    let mut frames = Vec::with_capacity(50);
    for step in 0..50 {
        let phase = step as f64 / 50.0 * std::f64::consts::PI * 2.0;
        let mut frame = vec![(0u8, 0u8, 0u8); LED_COUNT];
        for (index, x, y) in &lattice {
            let reach = ((x - CENTRE_X).powi(2) + (y - CENTRE_Y).powi(2)).sqrt() / furthest * 10.0;
            let level = (f64::sin(phase - reach) + 1.0) / 2.0;
            frame[*index] = (
                round_js(first.0 as f64 * level) as u8,
                round_js(first.1 as f64 * level) as u8,
                round_js(first.2 as f64 * level) as u8,
            );
        }
        frames.push(frame);
    }
    frames
}

pub fn generate(mode: u8, colours: &[(u8, u8, u8)], direction: u8) -> Result<Vec<Vec<(u8, u8, u8)>>, String> {
    Ok(match mode {
        MODE_CLOSE => close_frames(colours),
        MODE_SOLID => solid_frames(colours),
        MODE_DIAGONAL_FLOW => diagonal_flow_frames(colours),
        MODE_BREATH => breath_frames(colours),
        MODE_GRADIENT => gradient_frames(colours),
        MODE_WAVE_GRADIENT => wave_gradient_frames(colours, direction),
        MODE_RAINBOW => rainbow_frames(direction),
        MODE_PULSE => pulse_frames(colours),
        MODE_DEFAULT => {
            return Err(
                "the 'default' mode's frames come from a file Flydigi install \
                 and this app does not ship it"
                    .into(),
            )
        }
        MODE_CUSTOM => return Err("custom frames must be supplied, not generated".into()),
        _ => solid_frames(colours),
    })
}

/// Sleepy cat face with whiskers and floating "z" — the animation the user
/// settled on. Drawn by normalised coordinates because each row of the dock is
/// a different width, so x runs -1..1 and the face fits the wedge.
pub const CAT_LOOP: usize = 50;

const GREY: (u8, u8, u8) = (6, 6, 6);
const FUR: (u8, u8, u8) = (150, 78, 28);
const FUR_DARK: (u8, u8, u8) = (96, 48, 16);
const FUR_LIGHT: (u8, u8, u8) = (196, 122, 58);
const INNER_EAR: (u8, u8, u8) = (196, 74, 96);
const EYE: (u8, u8, u8) = (120, 232, 150);
const NOSE: (u8, u8, u8) = (222, 116, 130);
const MUZZLE: (u8, u8, u8) = (222, 196, 170);
const ZZZ: (u8, u8, u8) = (150, 200, 255);
const BALANCE: (f64, f64, f64) = (1.22, 0.95, 1.0);

fn cat_pixel(row: usize, column: usize, width: usize, frame: usize) -> (u8, u8, u8) {
    let x = if width == 1 {
        0.0
    } else {
        (column as f64 / (width - 1) as f64) * 2.0 - 1.0
    };
    let y = row as f64 / (ROW_LENGTHS.len() - 1) as f64;
    let phase = frame as f64 / CAT_LOOP as f64 * 2.0 * std::f64::consts::PI;
    let _breath = 0.88 + 0.12 * f64::sin(phase);

    // ears: two triangles in the upper part
    if (0.02..=0.30).contains(&y) && x.abs() >= 0.42 {
        let edge = 1.0 - (y - 0.02) / 0.28;
        if x.abs() <= 0.42 + 0.52 * edge {
            let inner = x.abs() > 0.42 + 0.30 * edge && y > 0.10;
            return if inner { INNER_EAR } else { FUR };
        }
    }

    // head
    if (0.14..=0.60).contains(&y) && x.abs() <= 0.78 {
        if (0.34..=0.42).contains(&y) && (0.18..=0.46).contains(&x.abs()) {
            let blink = matches!(frame % CAT_LOOP, 0 | 1 | 2 | 25 | 26 | 27);
            return if blink { EYE } else { FUR_DARK };
        }
        if (0.46..=0.53).contains(&y) && x.abs() <= 0.10 {
            return NOSE;
        }
        if (0.44..=0.58).contains(&y) && x.abs() <= 0.30 {
            return MUZZLE;
        }
        if x.abs() > 0.55 {
            return FUR_LIGHT;
        }
        return FUR;
    }

    // body and paws
    if y > 0.60 {
        if y > 0.90 && x.abs() <= 0.45 {
            return MUZZLE;
        }
        return if x.abs() > 0.55 { FUR_DARK } else { FUR };
    }

    // whiskers: thin light strokes beside the muzzle
    if (0.42..=0.56).contains(&y) && (0.32..=0.92).contains(&x.abs()) && (row + column) % 3 == 0 {
        return MUZZLE;
    }

    // floating "z" above the head
    for index in 0..2 {
        let progress = ((frame as f64 / CAT_LOOP as f64) + index as f64 * 0.5) % 1.0;
        let zy = 0.30 - progress * 0.26;
        let zx = 0.55 + progress * 0.30;
        if (y - zy).abs() < 0.04 && (x - zx).abs() < 0.10 {
            return ZZZ;
        }
    }

    GREY
}

/// `frames` frames of the cat. `encode=false` when the frames are already in
/// wire colour space; the app always passes false and pre-encodes in `upload`.
pub fn cat_frames(count: usize) -> Vec<Vec<(u8, u8, u8)>> {
    let loop_frames: Vec<Vec<(u8, u8, u8)>> = (0..CAT_LOOP)
        .map(|frame| {
            let mut pixels = Vec::with_capacity(LED_COUNT);
            for (row, width) in ROW_LENGTHS.iter().enumerate() {
                for column in 0..*width {
                    let colour = cat_pixel(row, column, *width, frame);
                    pixels.push((
                        (colour.0 as f64 * BALANCE.0).min(255.0) as u8,
                        (colour.1 as f64 * BALANCE.1).min(255.0) as u8,
                        (colour.2 as f64 * BALANCE.2).min(255.0) as u8,
                    ));
                }
            }
            pixels
        })
        .collect();
    let mut out = Vec::with_capacity(count.max(CAT_LOOP));
    while out.len() < count.max(1) {
        out.extend(loop_frames.iter().cloned());
    }
    out.truncate(count.max(1));
    out
}

/// A 3x5 digit font, one string per digit, rows separated by `/`.
const DIGITS: [&str; 10] = [
    "111/101/101/101/111",
    "010/110/010/010/111",
    "111/001/111/100/111",
    "111/001/111/001/111",
    "101/101/111/001/001",
    "111/100/111/001/111",
    "111/100/111/101/111",
    "111/001/001/001/001",
    "111/101/111/101/111",
    "111/101/111/001/111",
];

/// A two-digit clock (HH:MM) drawn across the 16 rows, top to bottom.
///
/// The dock is 16 rows of 14..3 LEDs, so a 3x5 glyph scaled by two fits with a
/// blank row between the halves, and the colon sits between the digit groups.
pub fn clock_frames(hours: u8, minutes: u8) -> Vec<Vec<(u8, u8, u8)>> {
    let hours = hours % 24;
    let minutes = minutes % 60;
    let h1 = (hours / 10) as usize;
    let h2 = (hours % 10) as usize;
    let m1 = (minutes / 10) as usize;
    let m2 = (minutes % 10) as usize;

    let on = (0u8, 220u8, 255u8);
    let off = (0u8, 0u8, 0u8);

    // Build a 22x7 bitmap: four digits with one-column gaps, plus a colon.
    // 3px per digit + 1 gap = 16, plus a colon column = 17.
    let mut bitmap = vec![vec![false; 17]; 5];
    let mut put = |digit: usize, x0: usize, bitmap: &mut Vec<Vec<bool>>| {
        for (row, line) in DIGITS[digit].split('/').enumerate() {
            for (col, ch) in line.chars().enumerate() {
                if ch == '1' {
                    bitmap[row][x0 + col] = true;
                }
            }
        }
    };
    put(h1, 0, &mut bitmap);
    put(h2, 4, &mut bitmap);
    bitmap[1][8] = true;
    bitmap[3][8] = true;
    put(m1, 9, &mut bitmap);
    put(m2, 13, &mut bitmap);

    // Map the bitmap onto the wedge: it is 16 rows tall and up to 16 wide, so
    // each LED takes one bitmap cell, centred.
    let mut frame = Vec::with_capacity(LED_COUNT);
    for (row, width) in ROW_LENGTHS.iter().enumerate() {
        let bitmap_row = (row as f32 / 15.0 * 4.0).round() as usize;
        for column in 0..*width {
            let x = if *width <= 17 {
                let pad = (17 - *width) / 2;
                column + pad
            } else {
                (column as f32 / (*width - 1) as f32 * 16.0).round() as usize
            };
            let lit = bitmap
                .get(bitmap_row.min(4))
                .and_then(|r| r.get(x.min(16)))
                .copied()
                .unwrap_or(false);
            frame.push(if lit { on } else { off });
        }
    }
    vec![frame]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generators_produce_full_frames() {
        for mode in [
            MODE_CLOSE,
            MODE_SOLID,
            MODE_DIAGONAL_FLOW,
            MODE_BREATH,
            MODE_GRADIENT,
            MODE_WAVE_GRADIENT,
            MODE_RAINBOW,
            MODE_PULSE,
        ] {
            let f = generate(mode, &[BLUE, CYAN], DIR_RIGHT).unwrap();
            assert!(!f.is_empty(), "mode {mode} produced nothing");
            for frame in &f {
                assert_eq!(frame.len(), LED_COUNT);
            }
        }
    }

    #[test]
    fn sparks_fix_keeps_channels_out_of_the_dark_band() {
        let frames = vec![vec![(3u8, 0u8, 12u8); LED_COUNT]];
        let mut encoded = encode_frames(&frames);
        apply_spark_floor(&mut encoded, 32);
        for (r, g, b) in &encoded[0] {
            for v in [r, g, b] {
                assert!(*v == 0 || *v >= 32, "channel {v} sits in the spark band");
            }
        }
    }

    #[test]
    fn cat_is_162_leds_per_frame() {
        let frames = cat_frames(CAT_LOOP);
        assert_eq!(frames.len(), CAT_LOOP);
        assert!(frames.iter().all(|f| f.len() == LED_COUNT));
    }
}

/// The second half of the sparks fix: in *moving* content never sit at zero.
///
/// Frame changes are what sparkle, and a channel that goes 0 -> something -> 0
/// walks through the dim band every time. A very dim grey floor instead of
/// black cut sparks from 0.33% to 0.02% of frames (measured 25.11.2026). Static
/// pictures do not need it — only animations. Apply before `encode_frames`.
pub fn lift_black(frames: &mut [Vec<(u8, u8, u8)>], level: u8) {
    if level == 0 {
        return;
    }
    for frame in frames.iter_mut() {
        for c in frame.iter_mut() {
            c.0 = c.0.max(level);
            c.1 = c.1.max(level);
            c.2 = c.2.max(level);
        }
    }
}
