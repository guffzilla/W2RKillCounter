//! Draws Unit Veterancy inside the stock single-unit HUD group.

use std::ffi::{c_char, c_void};

use w2r_abi::{W2R_ALIGN_CENTRE, W2rHandle, W2rHost, W2rStatus};

use crate::model::Rank;
use crate::plugin::{status, symbol};

type FontWidth = unsafe extern "C" fn(*mut c_void, f32, *const c_char, i32) -> f32;

type FillRect = unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, u32);
type WidgetText = unsafe extern "C" fn(
    *mut c_void,
    f32,
    f32,
    f32,
    f32,
    *const c_char,
    i32,
    *const TextStyle,
    u32,
    *const c_void,
);

#[repr(C)]
struct TextStyle {
    padding: [f32; 2],
    background: u32,
    foreground: u32,
    extras: [u32; 3],
}

// Nuklear layout fields for W2R builds 1.0.2.2818, 1.0.2.3110 and 1.0.2.3117. The active window and its canvas
// are valid only inside the stock HUD draw call. See wc2r-plus's struct_offsets.h.
const CURRENT_WINDOW: usize = 0x3d28;
const WINDOW_BUFFER: usize = 0x64;
const WINDOW_PANEL: usize = 0x8c;
const PANEL_BOUNDS: usize = 0x08;
const PANEL_CLIP: usize = 0x3c;
const CTX_FONT: usize = 0x1e0;
const FONT_HEIGHT: usize = 0x04;
const FONT_WIDTH: usize = 0x08;
const CTX_TEXT_COLOUR: usize = 0x20c;
const CTX_TEXT_EXTRA_0: usize = 0x210;
const CTX_TEXT_PADDING: usize = 0x214;
const CTX_TEXT_EXTRA_1: usize = 0x21c;

const SIDE: usize = 12;
const ICON_BYTES: usize = SIDE * SIDE * 4;
const ICONS: &[u8; 4 * ICON_BYTES] = include_bytes!(concat!(env!("OUT_DIR"), "/rank-icons.rgba"));

pub(crate) struct Hud {
    context: W2rHandle,
    fill_rect: FillRect,
    text: WidgetText,
}

impl Hud {
    pub fn resolve(host: &W2rHost) -> Result<Self, W2rStatus> {
        Ok(Self {
            context: symbol(host, "HudCtx")?,
            fill_rect: unsafe {
                std::mem::transmute::<usize, FillRect>(address(host, "NkFillRect")?)
            },
            text: unsafe {
                std::mem::transmute::<usize, WidgetText>(address(host, "NkWidgetText")?)
            },
        })
    }

    /// The caller must be in the stock HUD's single-unit widget callback.
    pub unsafe fn draw(&self, host: &W2rHost, unit_y: i32, kills: u32) {
        let Some(ctx) = context(host, self.context) else {
            return;
        };
        let window = unsafe { ctx.add(CURRENT_WINDOW).cast::<*mut u8>().read_unaligned() };
        if window.is_null() {
            return;
        }
        let panel = unsafe {
            window
                .add(WINDOW_PANEL)
                .cast::<*const u8>()
                .read_unaligned()
        };
        if panel.is_null() {
            return;
        }
        let bounds = unsafe { panel.add(PANEL_BOUNDS).cast::<[f32; 4]>().read_unaligned() };
        let clip = unsafe { panel.add(PANEL_CLIP).cast::<[f32; 4]>().read_unaligned() };
        let rank = Rank::from_kills(kills);
        let noun = if kills == 1 { "kill" } else { "kills" };
        let caption = format!("{}  {kills} {noun}", rank.label());
        let font = unsafe { ctx.add(CTX_FONT).cast::<*const u8>().read_unaligned() };
        if font.is_null() {
            return;
        }
        let width = unsafe {
            font.add(FONT_WIDTH)
                .cast::<Option<FontWidth>>()
                .read_unaligned()
        };
        let Some(width) = width else { return };
        let measured = unsafe {
            let userdata = font.cast::<*mut c_void>().read_unaligned();
            let height = font.add(FONT_HEIGHT).cast::<f32>().read_unaligned();
            width(
                userdata,
                height,
                caption.as_ptr().cast(),
                caption.len() as i32,
            )
        };
        let Some(placement) = placement(bounds, clip, unit_y, measured) else {
            return;
        };
        let canvas = unsafe { window.add(WINDOW_BUFFER).cast() };
        if let Some(icon_x) = placement.icon_x {
            let icon = rank_pixels(rank);
            for (row, pixels) in icon.chunks_exact(SIDE * 4).enumerate() {
                let mut start = 0;
                while start < SIDE {
                    let color = pixel(pixels, start);
                    let mut end = start + 1;
                    while end < SIDE && pixel(pixels, end) == color {
                        end += 1;
                    }
                    if color >> 24 != 0 {
                        unsafe {
                            (self.fill_rect)(
                                canvas,
                                icon_x + start as f32,
                                placement.row_y + row as f32,
                                (end - start) as f32,
                                1.0,
                                0.0,
                                color,
                            )
                        };
                    }
                    start = end;
                }
            }
        }

        // Draw the glyphs directly with a zero-alpha background, without a label widget.
        let style = unsafe {
            let [extra_1, extra_2] = ctx
                .add(CTX_TEXT_EXTRA_1)
                .cast::<[u32; 2]>()
                .read_unaligned();
            TextStyle {
                padding: ctx
                    .add(CTX_TEXT_PADDING)
                    .cast::<[f32; 2]>()
                    .read_unaligned(),
                background: 0,
                foreground: ctx.add(CTX_TEXT_COLOUR).cast::<u32>().read_unaligned(),
                extras: [
                    ctx.add(CTX_TEXT_EXTRA_0).cast::<u32>().read_unaligned(),
                    extra_1,
                    extra_2,
                ],
            }
        };
        unsafe {
            (self.text)(
                canvas,
                placement.label_x,
                placement.row_y,
                placement.label_width,
                12.0,
                caption.as_ptr().cast(),
                caption.len() as i32,
                &style,
                W2R_ALIGN_CENTRE,
                font.cast(),
            );
        }
    }
}

fn address(host: &W2rHost, name: &str) -> Result<usize, W2rStatus> {
    let mut address = 0;
    status(unsafe { (host.symbol_address)(host.token, symbol(host, name)?, &mut address) })?;
    if address == 0 {
        return Err(w2r_abi::W2R_E_NOT_FOUND);
    }
    Ok(address)
}

fn context(host: &W2rHost, handle: W2rHandle) -> Option<*mut u8> {
    let mut ctx = std::ptr::null_mut::<u8>();
    status(unsafe {
        (host.symbol_read)(
            host.token,
            handle,
            0,
            std::ptr::from_mut(&mut ctx).cast(),
            4,
        )
    })
    .ok()?;
    (!ctx.is_null()).then_some(ctx)
}

struct Placement {
    icon_x: Option<f32>,
    row_y: f32,
    label_x: f32,
    label_width: f32,
}

fn placement(bounds: [f32; 4], clip: [f32; 4], unit_y: i32, text_width: f32) -> Option<Placement> {
    if !bounds.into_iter().chain(clip).all(f32::is_finite)
        || !text_width.is_finite()
        || text_width <= 0.0
    {
        return None;
    }

    let center = bounds[0] + bounds[2] * 0.5;
    let left = bounds[0].max(clip[0]) + 2.0;
    let right = (bounds[0] + bounds[2]).min(clip[0] + clip[2]) - 2.0;
    let half_width = (center - left).min(right - center);
    // Use the gap between Level and Armor, above any optional stats.
    let row_y = bounds[1] + unit_y as f32 + 48.0;
    if half_width * 2.0 < text_width + 4.0
        || row_y < clip[1]
        || row_y + SIDE as f32 > clip[1] + clip[3]
    {
        return None;
    }

    let icon_x = (center - text_width * 0.5 - SIDE as f32 - 3.0).round();
    Some(Placement {
        icon_x: (icon_x >= left).then_some(icon_x),
        row_y,
        label_x: center - half_width,
        label_width: half_width * 2.0,
    })
}

fn pixel(row: &[u8], x: usize) -> u32 {
    u32::from_le_bytes(row[x * 4..x * 4 + 4].try_into().unwrap())
}

fn rank_pixels(rank: Rank) -> &'static [u8] {
    let start = rank as usize * ICON_BYTES;
    &ICONS[start..start + ICON_BYTES]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_have_transparent_edges_and_visible_pixels() {
        for rank in [Rank::Recruit, Rank::Soldier, Rank::Veteran, Rank::Elite] {
            let pixels = rank_pixels(rank);
            assert!(pixels.chunks_exact(4).any(|p| p[3] == 0));
            assert!(pixels.chunks_exact(4).any(|p| (192..255).contains(&p[3])));
            assert!(pixels.chunks_exact(4).all(|p| p[3] == 0
                || 54 * u16::from(p[0]) + 183 * u16::from(p[1]) + 19 * u16::from(p[2])
                    >= 44 * 256));
        }
        assert_ne!(rank_pixels(Rank::Recruit), rank_pixels(Rank::Soldier));
        assert_ne!(rank_pixels(Rank::Soldier), rank_pixels(Rank::Veteran));
        assert_ne!(rank_pixels(Rank::Veteran), rank_pixels(Rank::Elite));
    }

    #[test]
    fn layout_centers_the_label_independently_of_the_badge() {
        let panel = [8.0, 160.0, 188.0, 176.0];
        let pos = placement(panel, panel, 5, 70.0).unwrap();
        assert_eq!(pos.row_y, 213.0);
        assert_eq!(pos.label_x + pos.label_width * 0.5, 102.0);
        assert_eq!(pos.icon_x, Some(52.0));

        let crowded = placement(panel, panel, 5, 166.0).unwrap();
        assert_eq!(crowded.label_x, pos.label_x);
        assert_eq!(crowded.label_width, pos.label_width);
        assert_eq!(crowded.icon_x, None);
        assert!(placement(panel, panel, 5, 190.0).is_none());
    }
}
