//! Panels of text the layer draws over the frame it presents: the settings
//! menu (`larp_hle::settings`) in the middle, the performance panel
//! ([`perf`]) in the top left corner, and the pipelines' progress
//! (`crate::pipeline`) in the middle of the top, each shown and hidden on
//! its own.
//! Drawn on the host side, at the output size, after the title's frame is
//! copied into the swap chain's buffer.
//!
//! A panel is opaque. It is drawn into pixels on the processor once per
//! change of its content, into an upload buffer of its own, and each
//! present while it shows copies that buffer into the back buffer
//! (`CopyTextureRegion`), on either path a picture reaches the swap chain
//! by (`Host::present`, and frame generation's own presents). With none
//! shown, the present reads one flag and nothing else is done; nothing runs
//! on the recording threads.

mod font;
pub mod perf;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The colour of a span of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Heading,
    Text,
    Dim,
    /// A value as it stands.
    Value,
    /// A value fixed elsewhere (by the environment).
    Fixed,
    /// "Takes effect at once".
    Now,
    /// "Takes effect at the next start".
    Later,
    /// A colour of its own (the performance panel's memory pools).
    Rgb([u8; 3]),
}

/// What a row is, which sets its height and its background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Band {
    Plain,
    /// The panel's title row.
    Title,
    /// The row the cursor is on.
    Selected,
    /// A thin row with a line across.
    Rule,
    /// A bar graph across the row, oldest bar first, the newest against
    /// the right margin: each bar's height (255 the row's) and colour.
    /// Its spans are not drawn.
    Bars(Vec<(u8, Tone)>),
    /// A row of two lines' height whose first span is drawn at twice the
    /// size (each of its characters takes two columns); the other spans
    /// stand on its baseline.
    Head,
    /// A thin bar across the row, `thick` pixels high before scaling, a
    /// pixel below the row's top: a dim track, the parts laid on it from
    /// the left (each's length in 65,535ths of the track, and its colour),
    /// and a light mark across the row's height at `mark` (the same
    /// scale). The row is three pixels higher than the bar. Its spans are
    /// not drawn.
    Meter { parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8 },
}

/// Text at a column of the panel's grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub column: u16,
    pub text: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub band: Band,
    pub spans: Vec<Span>,
}

/// A panel: rows of spans on a grid `columns` characters wide (what is
/// past the edge is cut).
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub columns: u16,
    pub rows: Vec<Row>,
}

/// A place a panel is drawn at, each with a panel of its own: the middle
/// of the output (the menu's, [`show`]), its top left corner
/// ([`show_in_corner`]) and the middle of its top ([`show_at_top`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Middle = 0,
    Corner = 1,
    Top = 2,
}

const PLACES: [Place; 3] = [Place::Middle, Place::Corner, Place::Top];

/// One row in the Infinite Launcher-styled F10 settings menu.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub value: String,
    pub value_tone: Tone,
    pub status: String,
    pub status_tone: Tone,
    pub selected: bool,
    pub editing: bool,
}

/// Full Infinite Launcher-styled F10 settings menu (left sidebar + hero header
/// + rounded settings card with value pills + info card + key hints).
#[derive(Debug, Clone, PartialEq)]
pub struct LauncherMenu {
    pub categories: Vec<String>,
    pub active_category: usize,
    pub subtitle: String,
    pub counter: String,
    pub items: Vec<MenuItem>,
    pub scroll_ratio: (usize, usize, usize), // (top, visible, total)
    pub about: Vec<String>,
    pub effect: Vec<String>,
    pub effect_tone: Tone,
    pub note: String,
    pub note_tone: Tone,
    pub hints: Vec<(String, String)>, // (keycap, action)
}

#[derive(Debug, Clone, PartialEq)]
enum Content {
    Grid(Panel),
    Menu(LauncherMenu),
}

/// A place's panel: whether it shows, and the panel with its number (one
/// more at each show, over all places).
struct Slot {
    shown: AtomicBool,
    panel: Mutex<Option<(u64, Content)>>,
}

static SLOTS: [Slot; 3] = [const { Slot { shown: AtomicBool::new(false), panel: Mutex::new(None) } }; 3];
/// Whether any panel shows: the one thing the present reads while none does.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Held while a place's flag and [`SHOWN`] change together, so that one
/// place hiding does not clear [`SHOWN`] while the other is being shown.
static CHANGING: Mutex<()> = Mutex::new(());
static NUMBER: AtomicU64 = AtomicU64::new(0);

fn put(place: Place, content: Content) {
    let slot = &SLOTS[place as usize];
    let number = NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
    *slot.panel.lock().unwrap_or_else(|e| e.into_inner()) = Some((number, content));
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    slot.shown.store(true, Ordering::Release);
    SHOWN.store(true, Ordering::Release);
}

fn take_away(place: Place) {
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    SLOTS[place as usize].shown.store(false, Ordering::Release);
    SHOWN.store(SLOTS.iter().any(|s| s.shown.load(Ordering::Acquire)), Ordering::Release);
}

/// Shows `panel` in the middle from the next present on, in place of the
/// one shown there.
pub fn show(panel: Panel) {
    put(Place::Middle, Content::Grid(panel));
}

/// Shows the Infinite Launcher-styled `menu` in the middle from the next present on.
pub fn show_menu(menu: LauncherMenu) {
    put(Place::Middle, Content::Menu(menu));
}

/// Last drawn screen geometry of the centered F10 menu:
/// `(x, y, width, height, scale, back_width, back_height)` for mouse hit-testing.
static MENU_RECT: Mutex<Option<(u32, u32, u32, u32, f32, u32, u32)>> = Mutex::new(None);

/// Returns the F10 menu's screen rect `(x, y, w, h, scale, back_w, back_h)` while shown.
pub fn menu_rect() -> Option<(u32, u32, u32, u32, f32, u32, u32)> {
    *MENU_RECT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Shows no panel in the middle from the next present on.
pub fn hide() {
    *MENU_RECT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    take_away(Place::Middle);
}

/// Shows `panel` in the top left corner from the next present on, in place
/// of the one shown there.
pub(crate) fn show_in_corner(panel: Panel) {
    put(Place::Corner, Content::Grid(panel));
}

/// Shows no panel in the corner from the next present on.
pub(crate) fn hide_corner() {
    take_away(Place::Corner);
}

/// Shows `panel` in the middle of the top from the next present on, in
/// place of the one shown there.
pub(crate) fn show_at_top(panel: Panel) {
    put(Place::Top, Content::Grid(panel));
}

/// Shows no panel at the top from the next present on.
pub(crate) fn hide_top() {
    take_away(Place::Top);
}

/// Whether a panel is to be drawn.
pub(crate) fn shown() -> bool {
    SHOWN.load(Ordering::Acquire)
}

/// A cell of the grid before scaling: the smoothed glyph (10 x 18) and a
/// pixel of space on either side and below it.
const CELL_W: u32 = 12;
const GLYPH_H: u32 = 18;
/// Rows' heights before scaling, and the panel's margin.
const ROW_H: u32 = 28;
const TITLE_H: u32 = 44;
const RULE_H: u32 = 10;
const MARGIN: u32 = 22;

/// How a panel is drawn: the scale of its pixels, and its spacing before
/// scaling.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    /// Pixels of the picture for one before scaling; need not be whole.
    scale: f32,
    /// Around the rows, and between the panel's sides and its text.
    margin: u32,
    /// A plain row's height.
    row: u32,
    /// A line around the panel.
    border: bool,
    /// Whether this is the compact corner HUD (top gradient bar instead of full modal header).
    corner: bool,
}

impl Look {
    /// The settings menu's, at a whole scale.
    fn menu(scale: u32) -> Look {
        Look { scale: scale as f32, margin: MARGIN, row: ROW_H, border: true, corner: false }
    }

    /// The corner panel's: closer set, sleek rounded obsidian card with top brand accent.
    fn corner(scale: f32) -> Look {
        Look { scale, margin: 14, row: 23, border: true, corner: true }
    }

    /// A length before scaling, in the picture's pixels.
    fn px(&self, v: u32) -> u32 {
        (v as f32 * self.scale).round() as u32
    }
}

// Infinite Launcher dark obsidian & sunset-to-violet brand palette.
const BACKGROUND: [u8; 3] = [18, 18, 22];
const BORDER: [u8; 3] = [48, 48, 58];
const TITLE_BAND: [u8; 3] = [25, 25, 32];
const SELECTED_BAND: [u8; 3] = [38, 38, 50];
const SELECTED_BORDER: [u8; 3] = [78, 72, 112];
const GRAPH_WELL: [u8; 3] = [13, 13, 17];
const GRAPH_GRID: [u8; 3] = [34, 34, 44];
const RULE: [u8; 3] = [42, 42, 52];
const TRACK_BG: [u8; 3] = [34, 34, 44];
const PILL_ACTIVE_BG: [u8; 3] = [242, 242, 246];
const PILL_ACTIVE_TEXT: [u8; 3] = [18, 18, 22];
const PILL_INACTIVE_BG: [u8; 3] = [38, 38, 46];
const MARK: [u8; 3] = [244, 244, 248];

/// Infinite Launcher signature sunset-orange -> coral-rose -> electric-violet gradient.
fn brand_gradient(t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let lerp = |a: [u8; 3], b: [u8; 3], u: f32| -> [u8; 3] {
        [
            (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * u).round() as u8,
            (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * u).round() as u8,
            (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * u).round() as u8,
        ]
    };
    const ORANGE: [u8; 3] = [255, 107, 43];
    const CORAL: [u8; 3] = [232, 74, 127];
    const VIOLET: [u8; 3] = [139, 92, 246];
    if t < 0.5 {
        lerp(ORANGE, CORAL, t * 2.0)
    } else {
        lerp(CORAL, VIOLET, (t - 0.5) * 2.0)
    }
}

/// Multi-color frametime bar spectrum (emerald -> cyan -> violet -> coral -> sunset orange -> red).
fn bar_spectrum(level: f32, hitch: bool) -> [u8; 3] {
    let lerp = |a: [u8; 3], b: [u8; 3], u: f32| -> [u8; 3] {
        let u = u.clamp(0.0, 1.0);
        [
            (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * u).round() as u8,
            (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * u).round() as u8,
            (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * u).round() as u8,
        ]
    };
    if hitch {
        const AMBER: [u8; 3] = [251, 191, 36];
        const ORANGE: [u8; 3] = [255, 107, 43];
        const RED: [u8; 3] = [244, 63, 94];
        return if level < 0.5 {
            lerp(AMBER, ORANGE, level * 2.0)
        } else {
            lerp(ORANGE, RED, (level - 0.5) * 2.0)
        };
    }
    const EMERALD: [u8; 3] = [52, 211, 153];
    const CYAN: [u8; 3] = [56, 189, 248];
    const VIOLET: [u8; 3] = [139, 92, 246];
    const CORAL: [u8; 3] = [232, 74, 127];
    const ORANGE: [u8; 3] = [255, 107, 43];
    let t = level.clamp(0.0, 1.0);
    if t < 0.25 {
        lerp(EMERALD, CYAN, t * 4.0)
    } else if t < 0.55 {
        lerp(CYAN, VIOLET, (t - 0.25) / 0.30)
    } else if t < 0.80 {
        lerp(VIOLET, CORAL, (t - 0.55) / 0.25)
    } else {
        lerp(CORAL, ORANGE, (t - 0.80) / 0.20)
    }
}

fn blend_rgb(under: [u8; 3], over: [u8; 3], alpha: f32) -> [u8; 3] {
    let a = alpha.clamp(0.0, 1.0);
    [
        (f32::from(under[0]) + (f32::from(over[0]) - f32::from(under[0])) * a).round() as u8,
        (f32::from(under[1]) + (f32::from(over[1]) - f32::from(under[1])) * a).round() as u8,
        (f32::from(under[2]) + (f32::from(over[2]) - f32::from(under[2])) * a).round() as u8,
    ]
}

fn tone(tone: Tone) -> [u8; 3] {
    match tone {
        Tone::Heading => [244, 244, 248],
        Tone::Text => [216, 216, 226],
        Tone::Dim => [140, 140, 158],
        Tone::Value => [196, 181, 253],
        Tone::Fixed => [251, 191, 36],
        Tone::Now => [52, 211, 153],
        Tone::Later => [245, 158, 11],
        Tone::Rgb(colour) => colour,
    }
}

fn row_height(band: &Band, look: &Look) -> u32 {
    match band {
        Band::Title => TITLE_H,
        Band::Rule => RULE_H,
        Band::Bars(_) | Band::Head => 2 * look.row,
        Band::Meter { thick, .. } => u32::from(*thick) + 3,
        Band::Plain | Band::Selected => look.row,
    }
}

/// Where the first row starts before scaling: a title row against the
/// border, any other a margin below it.
fn top(panel: &Panel, look: &Look) -> u32 {
    if panel.rows.first().is_some_and(|r| r.band == Band::Title) { 1 } else { look.margin }
}

/// The panel's size in pixels before scaling.
fn size(panel: &Panel, look: &Look) -> (u32, u32) {
    let width = 2 * look.margin + u32::from(panel.columns) * CELL_W;
    let height = top(panel, look) + look.margin + panel.rows.iter().map(|r| row_height(&r.band, look)).sum::<u32>();
    (width, height)
}

/// The largest whole scale at which the menu's panel fits the output, from
/// one for each 1080 rows of it; 0 if it does not fit at 1.
fn scale(panel: &Panel, width: u32, height: u32) -> u32 {
    let (w, h) = size(panel, &Look::menu(1));
    let mut s = (height / 1080).max(1);
    while s > 0 && (w * s > width || h * s > height) {
        s -= 1;
    }
    s
}

/// A panel drawn: `width` x `height` pixels, RGB, rows top to bottom.
pub(crate) struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<[u8; 3]>,
}

/// Draws `panel` as `look` has it. An edge is its place before scaling
/// times the look's scale, rounded to a pixel. A glyph's pixels are laid
/// over the picture by how much of each of the picture's they cover, so
/// text keeps its shape at a scale that is not whole; at a whole scale
/// every pixel is covered wholly or not at all.
fn raster(panel: &Panel, look: Look) -> Picture {
    let (w, h) = size(panel, &look);
    let px = |v: u32| look.px(v);
    let (width, height) = (px(w).max(1), px(h).max(1));
    let one = px(1).max(1);
    let two = px(2).max(1);
    let mut pixels = vec![BACKGROUND; (width * height) as usize];

    let fill_rect = |pixels: &mut [[u8; 3]], x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 3]| {
        let (x0, x1) = (x0.min(width), x1.min(width));
        for y in y0..y1.min(height) {
            let row = (y * width) as usize;
            if x0 < x1 {
                pixels[row + x0 as usize..row + x1 as usize].fill(colour);
            }
        }
    };

    // Fast rounded-rect fill + optional 1px border (anti-aliased only in corner tiles).
    let fill_rounded = |pixels: &mut [[u8; 3]],
                        x0: u32,
                        y0: u32,
                        x1: u32,
                        y1: u32,
                        radius: u32,
                        fill_col: [u8; 3],
                        border_col: Option<[u8; 3]>| {
        let (x0, x1) = (x0.min(width), x1.min(width));
        let (y0, y1) = (y0.min(height), y1.min(height));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let r = radius.min((x1 - x0) / 2).min((y1 - y0) / 2);
        let rf = r as f32;
        let bw = one as f32;
        for y in y0..y1 {
            let dy_top = y - y0;
            let dy_bot = (y1 - 1) - y;
            let in_corner_y = dy_top < r || dy_bot < r;
            let row = (y * width) as usize;
            if !in_corner_y {
                if let Some(bc) = border_col {
                    let b = one.min((x1 - x0) / 2);
                    pixels[row + x0 as usize..row + (x0 + b) as usize].fill(bc);
                    pixels[row + (x0 + b) as usize..row + (x1 - b) as usize].fill(fill_col);
                    pixels[row + (x1 - b) as usize..row + x1 as usize].fill(bc);
                } else {
                    pixels[row + x0 as usize..row + x1 as usize].fill(fill_col);
                }
                continue;
            }
            for x in x0..x1 {
                let dx_left = x - x0;
                let dx_right = (x1 - 1) - x;
                let in_corner_x = dx_left < r || dx_right < r;
                if !in_corner_x {
                    let is_edge = dy_top < one || dy_bot < one;
                    pixels[row + x as usize] = if is_edge { border_col.unwrap_or(fill_col) } else { fill_col };
                    continue;
                }
                let cx = if dx_left < r { x0 as f32 + rf - 0.5 } else { x1 as f32 - rf - 0.5 };
                let cy = if dy_top < r { y0 as f32 + rf - 0.5 } else { y1 as f32 - rf - 0.5 };
                let dist = ((x as f32 - cx).hypot(y as f32 - cy)) - rf;
                if dist <= 0.5 {
                    let cov = (0.5 - dist).clamp(0.0, 1.0);
                    let col = if let Some(bc) = border_col {
                        let inner_cov = (0.5 - (dist + bw)).clamp(0.0, 1.0);
                        blend_rgb(bc, fill_col, inner_cov)
                    } else {
                        fill_col
                    };
                    pixels[row + x as usize] = blend_rgb(pixels[row + x as usize], col, cov);
                }
            }
        }
    };

    // Draw the procedural Infinite Launcher ∞ gradient badge centered at (cx, cy) with radius `rad`.
    let draw_infinite_badge = |pixels: &mut [[u8; 3]], cx: f32, cy: f32, rad: f32| {
        let min_x = (cx - rad - 1.0).max(0.0) as u32;
        let max_x = (cx + rad + 2.0).min(width as f32) as u32;
        let min_y = (cy - rad - 1.0).max(0.0) as u32;
        let max_y = (cy + rad + 2.0).min(height as f32) as u32;
        let ring_r = rad * 0.34;
        let ring_dx = rad * 0.31;
        let stroke = (rad * 0.13).max(1.1);
        for y in min_y..max_y {
            let row = (y * width) as usize;
            let py = y as f32 + 0.5;
            for x in min_x..max_x {
                let px_f = x as f32 + 0.5;
                let dx = px_f - cx;
                let dy = py - cy;
                let d_circle = dx.hypot(dy) - rad;
                if d_circle > 0.75 {
                    continue;
                }
                let circle_cov = (0.5 - d_circle).clamp(0.0, 1.0);
                // Diagonal sunset-orange -> coral -> electric-violet gradient inside the badge.
                let t = ((dx + dy) / (2.0 * rad) + 0.5).clamp(0.0, 1.0);
                let bg = brand_gradient(t);
                // Two interlocking rings forming the ∞ symbol.
                let d_left = ((dx + ring_dx).hypot(dy) - ring_r).abs() - stroke * 0.5;
                let d_right = ((dx - ring_dx).hypot(dy) - ring_r).abs() - stroke * 0.5;
                let d_inf = d_left.min(d_right);
                let inf_cov = (0.5 - d_inf).clamp(0.0, 1.0);
                let col = blend_rgb(bg, [255, 255, 255], inf_cov);
                pixels[row + x as usize] = blend_rgb(pixels[row + x as usize], col, circle_cov);
            }
        }
    };

    // Draw a crisp anti-aliased status dot (like Infinite Launcher's checklist dots).
    let draw_dot = |pixels: &mut [[u8; 3]], cx: f32, cy: f32, rad: f32, col: [u8; 3]| {
        let min_x = (cx - rad - 1.0).max(0.0) as u32;
        let max_x = (cx + rad + 2.0).min(width as f32) as u32;
        let min_y = (cy - rad - 1.0).max(0.0) as u32;
        let max_y = (cy + rad + 2.0).min(height as f32) as u32;
        for y in min_y..max_y {
            let row = (y * width) as usize;
            let py = y as f32 + 0.5;
            for x in min_x..max_x {
                let d = (x as f32 + 0.5 - cx).hypot(py - cy) - rad;
                if d <= 0.6 {
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    pixels[row + x as usize] = blend_rgb(pixels[row + x as usize], col, cov);
                }
            }
        }
    };

    // Horizontal sunset-to-violet gradient bar.
    let fill_gradient_bar = |pixels: &mut [[u8; 3]], x0: u32, y0: u32, x1: u32, y1: u32| {
        let (x0, x1) = (x0.min(width), x1.min(width));
        let span = x1.saturating_sub(x0).max(1) as f32;
        for y in y0..y1.min(height) {
            let row = (y * width) as usize;
            for x in x0..x1 {
                let t = (x - x0) as f32 / span;
                pixels[row + x as usize] = brand_gradient(t);
            }
        }
    };

    if look.border {
        fill_rect(&mut pixels, 0, 0, width, one, BORDER);
        fill_rect(&mut pixels, 0, height - one, width, height, BORDER);
        fill_rect(&mut pixels, 0, 0, one, height, BORDER);
        fill_rect(&mut pixels, width - one, 0, width, height, BORDER);
    }
    // Compact corner HUD (F9 FPS Counter / top progress bar): signature top gradient stripe!
    if look.corner && !panel.rows.first().is_some_and(|r| r.band == Band::Title) {
        fill_gradient_bar(&mut pixels, one, one, width - one, (one + two).min(height - one));
    }

    let mut y = top(panel, &look);
    // Text, drawn once the bands are down: column, top before scaling, the
    // glyphs' size (1, or 2 for a head row's first span), text, colour.
    let mut texts: Vec<(u32, u32, u32, &str, [u8; 3])> = Vec::new();
    for row in &panel.rows {
        let rh = row_height(&row.band, &look);
        let (y0, y1) = (px(y), px(y + rh));
        match &row.band {
            Band::Title => {
                fill_rect(&mut pixels, one, y0, width - one, y1, TITLE_BAND);
                // Signature Infinite Launcher 2px sunset->coral->violet gradient divider at bottom of header.
                let bar_y0 = y1.saturating_sub(two);
                fill_gradient_bar(&mut pixels, one, bar_y0, width - one, y1);
                // Procedural Infinite ∞ emblem on the left of the header.
                let badge_r = (rh as f32 * 0.30) * look.scale;
                let badge_cx = px(look.margin) as f32 + badge_r;
                let badge_cy = (y0 + bar_y0) as f32 * 0.5;
                draw_infinite_badge(&mut pixels, badge_cx, badge_cy, badge_r);
            }
            Band::Selected => {
                let pad_x = px(look.margin / 2);
                let pad_y = one;
                let rx0 = pad_x;
                let rx1 = width.saturating_sub(pad_x);
                let ry0 = y0 + pad_y;
                let ry1 = y1.saturating_sub(pad_y).max(ry0 + 1);
                fill_rounded(
                    &mut pixels,
                    rx0,
                    ry0,
                    rx1,
                    ry1,
                    px(6).max(2),
                    SELECTED_BAND,
                    Some(SELECTED_BORDER),
                );
                // Vertical sunset-to-violet accent indicator on the left edge of the selected row.
                let accent_w = px(3).max(2);
                let ay0 = ry0 + px(4).max(1);
                let ay1 = ry1.saturating_sub(px(4).max(1)).max(ay0 + 1);
                let span = (ay1 - ay0).max(1) as f32;
                for ay in ay0..ay1 {
                    let c = brand_gradient((ay - ay0) as f32 / span);
                    fill_rect(&mut pixels, rx0 + one, ay, rx0 + one + accent_w, ay + 1, c);
                }
            }
            Band::Rule => {
                let line = px(y + rh / 2);
                fill_rect(&mut pixels, px(look.margin), line, width - px(look.margin), line + one, RULE);
            }
            Band::Bars(bars) => {
                // Recessed dark chart well with subtle guide lines and multi-color vertical spectrum bars.
                let (left, right) = (look.margin, w - look.margin);
                let well_x0 = px(left.saturating_sub(4));
                let well_x1 = px(right + 4).min(width - one);
                let well_y0 = y0 + one;
                let well_y1 = y1.saturating_sub(one).max(well_y0 + 1);
                fill_rounded(&mut pixels, well_x0, well_y0, well_x1, well_y1, px(5).max(2), GRAPH_WELL, Some(RULE));
                // Subtle mid-line guide inside the graph well.
                let mid_y = (well_y0 + well_y1) / 2;
                fill_rect(&mut pixels, well_x0 + two, mid_y, well_x1 - two, mid_y + one, GRAPH_GRID);
                let base = y + rh - 2;
                let max_h = rh.saturating_sub(6).max(1);
                let base_px = px(base);
                let max_h_px = px(max_h).max(1) as f32;
                let shown = bars.len().min(((right - left) / 3) as usize);
                let mut x = right - shown as u32 * 3;
                for &(tall, tone_of) in &bars[bars.len() - shown..] {
                    let bar = (u32::from(tall) * max_h / 255).max(u32::from(tall > 0));
                    let bx0 = px(x);
                    let bx1 = px(x + 2).max(bx0 + 1);
                    let by0 = px(base - bar);
                    let hitch = tone_of == Tone::Fixed;
                    for py in by0..base_px.min(height) {
                        let level = (base_px.saturating_sub(py) as f32 / max_h_px).clamp(0.0, 1.0);
                        let col = bar_spectrum(level, hitch);
                        fill_rect(&mut pixels, bx0, py, bx1, py + 1, col);
                    }
                    x += 3;
                }
                y += rh;
                continue;
            }
            Band::Meter { parts, mark, thick } => {
                let (left, right) = (px(look.margin), px(w - look.margin));
                let (top_m, bottom) = (px(y + 1), px(y + 1 + u32::from(*thick)));
                let bottom = bottom.max(top_m + 1);
                fill_rounded(&mut pixels, left, top_m, right, bottom, px(2).max(1), TRACK_BG, None);
                let along = |at: u64| left + (at * u64::from(right - left) / u64::from(u16::MAX)) as u32;
                let mut at = 0u64;
                for &(len, colour) in parts {
                    let next = (at + u64::from(len)).min(u64::from(u16::MAX));
                    fill_rect(&mut pixels, along(at), top_m, along(next), bottom, colour);
                    at = next;
                }
                if let Some(mark) = mark {
                    let x = along(u64::from(*mark)).min(right - one);
                    fill_rect(&mut pixels, x, y0, x + one, y1, MARK);
                }
                y += rh;
                continue;
            }
            Band::Plain | Band::Head => {}
        }
        // Glyphs sit in the middle of their row. In a head row the first
        // span's are twice the size and the others stand on its baseline (a
        // glyph's is 14 of its 18 rows down).
        let head = row.band == Band::Head;
        let title_row = row.band == Band::Title;
        let first = y + rh.saturating_sub(GLYPH_H * if head { 2 } else { 1 }) / 2;
        for (n, span) in row.spans.iter().enumerate() {
            let (big, at) = match (head, n) {
                (true, 0) => (2, first),
                (true, _) => (1, first + 14),
                (false, _) => (1, first),
            };
            let mut text = span.text.as_str();
            let mut col = tone(span.tone);
            // In Title rows, render `[Tab]` as a bright white active Infinite Launcher pill
            // and other tab spans as subtle dark pills.
            if title_row && n > 0 {
                let is_active = text.starts_with('[') && text.ends_with(']') && text.len() > 2;
                let label = if is_active { &text[1..text.len() - 1] } else { text.trim() };
                let cols_len = text.chars().count() as u32;
                let px0 = px(look.margin + u32::from(span.column) * CELL_W).saturating_sub(px(4));
                let px1 = px(look.margin + (u32::from(span.column) + cols_len) * CELL_W) + px(4);
                let py0 = y0 + px(7);
                let py1 = y1.saturating_sub(px(9)).max(py0 + 1);
                if is_active {
                    fill_rounded(&mut pixels, px0, py0, px1, py1, (py1 - py0) / 2, PILL_ACTIVE_BG, None);
                    col = PILL_ACTIVE_TEXT;
                } else {
                    fill_rounded(&mut pixels, px0, py0, px1, py1, (py1 - py0) / 2, PILL_INACTIVE_BG, Some(BORDER));
                }
                // Center the trimmed label inside the pill's column range.
                let pad_cols = (cols_len.saturating_sub(label.chars().count() as u32)) / 2;
                texts.push((u32::from(span.column) + pad_cols, at, big, label, col));
                continue;
            }
            // Render a crisp Infinite Launcher status dot (or mini ∞ badge for corner HUD header)
            // when a span starts with `* `.
            if let Some(rest) = text.strip_prefix("* ") {
                let dot_cx = px(look.margin + u32::from(span.column) * CELL_W + CELL_W / 2) as f32;
                let dot_cy = px(at + GLYPH_H / 2 - 1) as f32;
                if look.corner && rest == "INFINITE" {
                    let rad = (8.0 * look.scale).max(5.0);
                    draw_infinite_badge(&mut pixels, dot_cx + 2.0 * look.scale, dot_cy, rad);
                } else {
                    let dot_r = (3.2 * look.scale).max(2.0);
                    draw_dot(&mut pixels, dot_cx, dot_cy, dot_r, col);
                }
                text = rest;
                texts.push((u32::from(span.column) + 2, at, big, text, if look.corner && rest == "INFINITE" { tone(Tone::Heading) } else { col }));
                continue;
            }
            texts.push((u32::from(span.column), at, big, text, col));
        }
        y += rh;
    }
    for (column, top, big, text, colour) in texts {
        for (i, c) in text.chars().enumerate() {
            let column = column + i as u32 * big;
            if column + big > u32::from(panel.columns) {
                break;
            }
            if c == ' ' {
                continue;
            }
            let glyph = font::glyph(c);
            let left = look.margin + column * CELL_W + big;
            // The picture's pixels for one of the glyph's.
            let k = look.scale * big as f32;
            let (x0, y0) = (px(left), px(top));
            let x1 = px(left + glyph[0].len() as u32 * big).min(width);
            let y1 = px(top + GLYPH_H * big).min(height);
            for y in y0..y1 {
                let (v0, v1) = ((y - y0) as f32 / k, (y + 1 - y0) as f32 / k);
                for x in x0..x1 {
                    let (u0, u1) = ((x - x0) as f32 / k, (x + 1 - x0) as f32 / k);
                    let mut cover = 0.0f32;
                    for gy in (v0 as usize)..glyph.len().min(v1.ceil() as usize) {
                        let tall = v1.min(gy as f32 + 1.0) - v0.max(gy as f32);
                        for gx in (u0 as usize)..glyph[gy].len().min(u1.ceil() as usize) {
                            if glyph[gy][gx] {
                                cover += tall * (u1.min(gx as f32 + 1.0) - u0.max(gx as f32));
                            }
                        }
                    }
                    let cover = (cover / ((u1 - u0) * (v1 - v0))).clamp(0.0, 1.0);
                    if cover > 0.0 {
                        let at = (y * width + x) as usize;
                        let under = pixels[at];
                        pixels[at] = std::array::from_fn(|n| {
                            (f32::from(under[n]) + (f32::from(colour[n]) - f32::from(under[n])) * cover).round() as u8
                        });
                    }
                }
            }
        }
    }
    Picture {
        width,
        height,
        pixels,
    }
}

/// Logical dimensions of the Infinite Launcher-styled F10 menu before scaling.
const MENU_W: u32 = 1100;
const MENU_H: u32 = 684;

/// Picks a clean scale for the Infinite Launcher F10 menu (1.0x at 1080p, 1.25x at 1440p, 2.0x at 4K).
fn menu_scale(width: u32, height: u32) -> Option<f32> {
    for s in [2.0f32, 1.5, 1.25, 1.0, 0.75] {
        let w = (MENU_W as f32 * s).round() as u32;
        let h = (MENU_H as f32 * s).round() as u32;
        if w + 32 <= width && h + 32 <= height {
            return Some(s);
        }
    }
    None
}

/// Draws the full Infinite Launcher-styled F10 settings menu (left sidebar rail
/// with glowing ∞ logo & category pills, hero header card with gradient bar,
/// rounded settings card with white active value pills, info footer card, and keycaps).
fn raster_menu(menu: &LauncherMenu, scale: f32) -> Picture {
    let px = |v: u32| (v as f32 * scale).round() as u32;
    let width = px(MENU_W).max(1);
    let height = px(MENU_H).max(1);
    let one = px(1).max(1);
    let two = px(2).max(1);
    let mut pixels = vec![BACKGROUND; (width * height) as usize];

    const SIDEBAR_BG: [u8; 3] = [20, 20, 26];
    const CARD_BG: [u8; 3] = [25, 25, 32];
    const CARD_INNER: [u8; 3] = [22, 22, 29];
    const CARD_BORDER: [u8; 3] = [44, 44, 56];
    const PILL_IDLE_BG: [u8; 3] = [36, 36, 46];
    const PILL_IDLE_BORDER: [u8; 3] = [56, 56, 72];
    const KEYCAP_BG: [u8; 3] = [34, 34, 44];

    let fill_rect = |pixels: &mut [[u8; 3]], x0: u32, y0: u32, x1: u32, y1: u32, col: [u8; 3]| {
        let (x0, x1) = (x0.min(width), x1.min(width));
        for y in y0..y1.min(height) {
            let row = (y * width) as usize;
            if x0 < x1 {
                pixels[row + x0 as usize..row + x1 as usize].fill(col);
            }
        }
    };

    let fill_rounded = |pixels: &mut [[u8; 3]],
                        x0: u32,
                        y0: u32,
                        x1: u32,
                        y1: u32,
                        radius: u32,
                        fill_col: [u8; 3],
                        border_col: Option<[u8; 3]>| {
        let (x0, x1) = (x0.min(width), x1.min(width));
        let (y0, y1) = (y0.min(height), y1.min(height));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let r = radius.min((x1 - x0) / 2).min((y1 - y0) / 2);
        let rf = r as f32;
        let bw = one as f32;
        for y in y0..y1 {
            let dy_top = y - y0;
            let dy_bot = (y1 - 1) - y;
            let in_corner_y = dy_top < r || dy_bot < r;
            let row = (y * width) as usize;
            if !in_corner_y {
                if let Some(bc) = border_col {
                    let b = one.min((x1 - x0) / 2);
                    pixels[row + x0 as usize..row + (x0 + b) as usize].fill(bc);
                    pixels[row + (x0 + b) as usize..row + (x1 - b) as usize].fill(fill_col);
                    pixels[row + (x1 - b) as usize..row + x1 as usize].fill(bc);
                } else {
                    pixels[row + x0 as usize..row + x1 as usize].fill(fill_col);
                }
                continue;
            }
            for x in x0..x1 {
                let dx_left = x - x0;
                let dx_right = (x1 - 1) - x;
                let in_corner_x = dx_left < r || dx_right < r;
                if !in_corner_x {
                    let is_edge = dy_top < one || dy_bot < one;
                    pixels[row + x as usize] = if is_edge { border_col.unwrap_or(fill_col) } else { fill_col };
                    continue;
                }
                let cx = if dx_left < r { x0 as f32 + rf - 0.5 } else { x1 as f32 - rf - 0.5 };
                let cy = if dy_top < r { y0 as f32 + rf - 0.5 } else { y1 as f32 - rf - 0.5 };
                let dist = (x as f32 - cx).hypot(y as f32 - cy) - rf;
                if dist <= 0.5 {
                    let cov = (0.5 - dist).clamp(0.0, 1.0);
                    let col = if let Some(bc) = border_col {
                        let inner_cov = (0.5 - (dist + bw)).clamp(0.0, 1.0);
                        blend_rgb(bc, fill_col, inner_cov)
                    } else {
                        fill_col
                    };
                    pixels[row + x as usize] = blend_rgb(pixels[row + x as usize], col, cov);
                }
            }
        }
    };

    let draw_badge = |pixels: &mut [[u8; 3]], cx: f32, cy: f32, rad: f32| {
        let min_x = (cx - rad - 2.0).max(0.0) as u32;
        let max_x = (cx + rad + 3.0).min(width as f32) as u32;
        let min_y = (cy - rad - 2.0).max(0.0) as u32;
        let max_y = (cy + rad + 3.0).min(height as f32) as u32;
        let ring_r = rad * 0.34;
        let ring_dx = rad * 0.31;
        let stroke = (rad * 0.13).max(1.2);
        for y in min_y..max_y {
            let row = (y * width) as usize;
            let py = y as f32 + 0.5;
            for x in min_x..max_x {
                let dx = (x as f32 + 0.5) - cx;
                let dy = py - cy;
                let d_circle = dx.hypot(dy) - rad;
                if d_circle > 0.75 {
                    continue;
                }
                let circle_cov = (0.5 - d_circle).clamp(0.0, 1.0);
                let t = ((dx + dy) / (2.0 * rad) + 0.5).clamp(0.0, 1.0);
                let bg = brand_gradient(t);
                let d_left = ((dx + ring_dx).hypot(dy) - ring_r).abs() - stroke * 0.5;
                let d_right = ((dx - ring_dx).hypot(dy) - ring_r).abs() - stroke * 0.5;
                let inf_cov = (0.5 - d_left.min(d_right)).clamp(0.0, 1.0);
                let col = blend_rgb(bg, [255, 255, 255], inf_cov);
                pixels[row + x as usize] = blend_rgb(pixels[row + x as usize], col, circle_cov);
            }
        }
    };

    let draw_dot = |pixels: &mut [[u8; 3]], cx: f32, cy: f32, rad: f32, col: [u8; 3]| {
        let min_x = (cx - rad - 1.0).max(0.0) as u32;
        let max_x = (cx + rad + 2.0).min(width as f32) as u32;
        let min_y = (cy - rad - 1.0).max(0.0) as u32;
        let max_y = (cy + rad + 2.0).min(height as f32) as u32;
        for y in min_y..max_y {
            let row = (y * width) as usize;
            let py = y as f32 + 0.5;
            for x in min_x..max_x {
                let d = (x as f32 + 0.5 - cx).hypot(py - cy) - rad;
                if d <= 0.6 {
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    pixels[row + x as usize] = blend_rgb(pixels[row + x as usize], col, cov);
                }
            }
        }
    };

    let draw_text = |pixels: &mut [[u8; 3]], x_log: u32, y_log: u32, big: f32, max_x_log: u32, text: &str, col: [u8; 3]| {
        let step = (CELL_W as f32 * big) as u32;
        let k = scale * big;
        let mut cx = x_log;
        for ch in text.chars() {
            if cx + step > max_x_log {
                break;
            }
            if ch != ' ' {
                let glyph = font::glyph(ch);
                let x0 = px(cx);
                let y0 = px(y_log);
                let x1 = ((cx as f32 + glyph[0].len() as f32 * big) * scale).round() as u32;
                let y1 = ((y_log as f32 + GLYPH_H as f32 * big) * scale).round() as u32;
                for y in y0..y1.min(height) {
                    let (v0, v1) = ((y - y0) as f32 / k, (y + 1 - y0) as f32 / k);
                    for x in x0..x1.min(width) {
                        let (u0, u1) = ((x - x0) as f32 / k, (x + 1 - x0) as f32 / k);
                        let mut cover = 0.0f32;
                        for gy in (v0 as usize)..glyph.len().min(v1.ceil() as usize) {
                            let tall = v1.min(gy as f32 + 1.0) - v0.max(gy as f32);
                            for gx in (u0 as usize)..glyph[gy].len().min(u1.ceil() as usize) {
                                if glyph[gy][gx] {
                                    cover += tall * (u1.min(gx as f32 + 1.0) - u0.max(gx as f32));
                                }
                            }
                        }
                        let cover = (cover / ((u1 - u0) * (v1 - v0))).clamp(0.0, 1.0);
                        if cover > 0.0 {
                            let at = (y * width + x) as usize;
                            pixels[at] = blend_rgb(pixels[at], col, cover);
                        }
                    }
                }
            }
            cx += step;
        }
    };

    // Outer frame border.
    fill_rect(&mut pixels, 0, 0, width, one, BORDER);
    fill_rect(&mut pixels, 0, height - one, width, height, BORDER);
    fill_rect(&mut pixels, 0, 0, one, height, BORDER);
    fill_rect(&mut pixels, width - one, 0, width, height, BORDER);

    // 1. Left Sidebar Rail (like Infinite Launcher).
    let side_w = 212u32;
    fill_rect(&mut pixels, one, one, px(side_w), height - one, SIDEBAR_BG);
    fill_rect(&mut pixels, px(side_w), one, px(side_w) + one, height - one, CARD_BORDER);

    // Top Infinite ∞ glowing logo badge + brand name.
    draw_badge(&mut pixels, px(side_w / 2) as f32, px(48) as f32, 24.0 * scale);
    let brand = "INFINITE";
    let brand_w = brand.len() as u32 * CELL_W;
    draw_text(&mut pixels, (side_w.saturating_sub(brand_w)) / 2, 82, 1.0, side_w - 8, brand, tone(Tone::Heading));

    // Subtle divider under logo.
    fill_rect(&mut pixels, px(24), px(110), px(side_w - 24), px(110) + one, RULE);

    // Category navigation pills in sidebar.
    let cat_colors: [[u8; 3]; 6] = [
        [255, 107, 43], // Display (sunset orange)
        [139, 92, 246], // Ray Tracing (electric violet)
        [232, 74, 127], // Shadows (coral rose)
        [52, 211, 153], // World (emerald)
        [56, 189, 248], // Water (sky cyan)
        [251, 191, 36], // System (amber)
    ];
    for (i, name) in menu.categories.iter().enumerate() {
        let cy = 128 + i as u32 * 48;
        let active = i == menu.active_category;
        let cdot = cat_colors[i % cat_colors.len()];
        if active {
            fill_rounded(
                &mut pixels,
                px(14),
                px(cy),
                px(side_w - 14),
                px(cy + 38),
                px(10).max(3),
                SELECTED_BAND,
                Some(SELECTED_BORDER),
            );
            // Vertical gradient accent bar on left of active sidebar pill.
            let ax0 = px(15);
            let ax1 = ax0 + px(3).max(2);
            let ay0 = px(cy + 6);
            let ay1 = px(cy + 32);
            let span = (ay1 - ay0).max(1) as f32;
            for ay in ay0..ay1 {
                fill_rect(&mut pixels, ax0, ay, ax1, ay + 1, brand_gradient((ay - ay0) as f32 / span));
            }
        }
        draw_dot(&mut pixels, px(34) as f32, px(cy + 19) as f32, (4.0 * scale).max(2.5), if active { cdot } else { [90, 90, 108] });
        draw_text(
            &mut pixels,
            48,
            cy + 10,
            1.0,
            side_w - 18,
            name,
            if active { tone(Tone::Heading) } else { tone(Tone::Dim) },
        );
    }

    // Bottom sidebar badge.
    fill_rounded(&mut pixels, px(20), px(MENU_H - 46), px(side_w - 20), px(MENU_H - 18), px(8).max(2), CARD_INNER, Some(RULE));
    draw_text(&mut pixels, 40, MENU_H - 41, 1.0, side_w - 22, "F10  IN-GAME", tone(Tone::Dim));

    // 2. Main Content Pane (x = 234..1078).
    let mx0 = 234u32;
    let mx1 = MENU_W - 22;

    // Hero Header Card (like Infinite Launcher Play/Graphics hero).
    fill_rounded(&mut pixels, px(mx0), px(18), px(mx1), px(94), px(12).max(4), CARD_BG, Some(CARD_BORDER));
    let active_title = menu.categories.get(menu.active_category).map_or("Settings", String::as_str);
    draw_text(&mut pixels, mx0 + 20, 27, 1.5, mx1 - 140, active_title, tone(Tone::Heading));
    draw_text(&mut pixels, mx0 + 20, 62, 1.0, mx1 - 120, &menu.subtitle, tone(Tone::Dim));

    // Counter pill on top-right of hero card.
    let cnt_w = (menu.counter.len() as u32 * CELL_W + 20).max(56);
    fill_rounded(&mut pixels, px(mx1 - 16 - cnt_w), px(28), px(mx1 - 16), px(54), px(13).max(4), PILL_IDLE_BG, Some(PILL_IDLE_BORDER));
    draw_text(&mut pixels, mx1 - 16 - cnt_w + 10, 32, 1.0, mx1 - 18, &menu.counter, tone(Tone::Value));

    // Signature 2px Sunset -> Coral -> Electric Violet gradient bar across bottom of hero card.
    let g_x0 = px(mx0 + 10);
    let g_x1 = px(mx1 - 10);
    let g_y0 = px(91);
    let g_span = g_x1.saturating_sub(g_x0).max(1) as f32;
    for x in g_x0..g_x1 {
        let c = brand_gradient((x - g_x0) as f32 / g_span);
        fill_rect(&mut pixels, x, g_y0, x + 1, g_y0 + two, c);
    }

    // 3. Settings List Container Card (like Infinite Launcher Graphics card).
    let list_y0 = 106u32;
    let list_y1 = 508u32;
    fill_rounded(&mut pixels, px(mx0), px(list_y0), px(mx1), px(list_y1), px(12).max(4), CARD_INNER, Some(CARD_BORDER));

    let row_h = 32u32;
    let val_x0 = mx0 + 382;
    let val_x1 = mx0 + 642;
    let status_x = mx0 + 660;
    for (idx, item) in menu.items.iter().take(12).enumerate() {
        let ry = list_y0 + 10 + idx as u32 * row_h;
        if item.selected {
            fill_rounded(
                &mut pixels,
                px(mx0 + 10),
                px(ry),
                px(mx1 - 16),
                px(ry + row_h - 2),
                px(8).max(2),
                SELECTED_BAND,
                Some(SELECTED_BORDER),
            );
            let ax0 = px(mx0 + 11);
            let ax1 = ax0 + px(3).max(2);
            let ay0 = px(ry + 4);
            let ay1 = px(ry + row_h - 6);
            let span = (ay1 - ay0).max(1) as f32;
            for ay in ay0..ay1 {
                fill_rect(&mut pixels, ax0, ay, ax1, ay + 1, brand_gradient((ay - ay0) as f32 / span));
            }
        }
        // Option label.
        draw_text(
            &mut pixels,
            mx0 + 26,
            ry + 6,
            1.0,
            val_x0 - 10,
            &item.label,
            if item.selected { tone(Tone::Heading) } else { tone(Tone::Text) },
        );
        // Value pill (bright white pill when selected/editing, sleek dark pill otherwise — exact Infinite Launcher look!).
        let val_text = if item.editing {
            format!("< {} >", item.value)
        } else {
            item.value.clone()
        };
        let pill_w = (val_text.chars().count() as u32 * CELL_W + 22).clamp(84, val_x1 - val_x0);
        let px0 = px(val_x0);
        let px1 = px(val_x0 + pill_w);
        let py0 = px(ry + 3);
        let py1 = px(ry + row_h - 5);
        if item.selected {
            fill_rounded(&mut pixels, px0, py0, px1, py1, (py1 - py0) / 2, PILL_ACTIVE_BG, None);
            draw_text(&mut pixels, val_x0 + 11, ry + 6, 1.0, val_x0 + pill_w - 6, &val_text, PILL_ACTIVE_TEXT);
        } else {
            fill_rounded(&mut pixels, px0, py0, px1, py1, (py1 - py0) / 2, PILL_IDLE_BG, Some(PILL_IDLE_BORDER));
            draw_text(&mut pixels, val_x0 + 11, ry + 6, 1.0, val_x0 + pill_w - 6, &val_text, tone(item.value_tone));
        }
        // Status dot + compact label.
        let scol = tone(item.status_tone);
        draw_dot(&mut pixels, px(status_x + 5) as f32, px(ry + row_h / 2 - 1) as f32, (3.2 * scale).max(2.0), scol);
        draw_text(&mut pixels, status_x + 16, ry + 6, 1.0, mx1 - 22, &item.status, scol);
    }

    // Scrollbar track & thumb on right edge of settings card when list overflows.
    let (s_top, s_vis, s_tot) = menu.scroll_ratio;
    if s_tot > s_vis && s_tot > 0 {
        let sb_x0 = px(mx1 - 9);
        let sb_x1 = px(mx1 - 5);
        let sb_y0 = px(list_y0 + 14);
        let sb_y1 = px(list_y1 - 14);
        let track_h = sb_y1.saturating_sub(sb_y0).max(1);
        fill_rounded(&mut pixels, sb_x0, sb_y0, sb_x1, sb_y1, two, TRACK_BG, None);
        let thumb_h = ((track_h as usize * s_vis) / s_tot).max(px(20) as usize) as u32;
        let max_off = track_h.saturating_sub(thumb_h);
        let thumb_y = sb_y0 + ((max_off as usize * s_top) / (s_tot - s_vis).max(1)) as u32;
        fill_rounded(&mut pixels, sb_x0, thumb_y, sb_x1, (thumb_y + thumb_h).min(sb_y1), two, [139, 92, 246], None);
    }

    // 4. Info & Live Status Footer Card.
    let info_y0 = 518u32;
    let info_y1 = 626u32;
    fill_rounded(&mut pixels, px(mx0), px(info_y0), px(mx1), px(info_y1), px(12).max(4), CARD_BG, Some(CARD_BORDER));
    for (i, line) in menu.about.iter().take(2).enumerate() {
        draw_text(&mut pixels, mx0 + 18, info_y0 + 10 + i as u32 * 22, 1.0, mx1 - 18, line, tone(Tone::Text));
    }
    if let Some(eff) = menu.effect.first() {
        draw_text(&mut pixels, mx0 + 18, info_y0 + 56, 1.0, mx1 - 18, eff, tone(menu.effect_tone));
    }
    if !menu.note.is_empty() {
        draw_text(&mut pixels, mx0 + 18, info_y0 + 80, 1.0, mx1 - 18, &menu.note, tone(menu.note_tone));
    }

    // 5. Keycap Hints Row at bottom.
    let mut hx = mx0;
    let hy = 640u32;
    for (key, action) in &menu.hints {
        let kw = key.chars().count() as u32 * CELL_W + 16;
        let aw = action.chars().count() as u32 * CELL_W + 16;
        if hx + kw + aw > mx1 {
            break;
        }
        fill_rounded(&mut pixels, px(hx), px(hy), px(hx + kw), px(hy + 26), px(6).max(2), KEYCAP_BG, Some(PILL_IDLE_BORDER));
        draw_text(&mut pixels, hx + 8, hy + 4, 1.0, hx + kw - 4, key, tone(Tone::Heading));
        draw_text(&mut pixels, hx + kw + 8, hy + 4, 1.0, mx1, action, tone(Tone::Dim));
        hx += kw + aw + 10;
    }

    Picture { width, height, pixels }
}

/// How a back buffer's texel is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Texel {
    Rgba8,
    Bgra8,
    Rgb10a2,
    /// Four half floats; the colours are made linear.
    Rgba16f,
}

impl Texel {
    pub(crate) fn bytes(self) -> usize {
        if self == Texel::Rgba16f { 8 } else { 4 }
    }
}

/// An f32 in [0, 1] as an IEEE half (normal values and zero only).
fn half(v: f32) -> u16 {
    if v <= 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    if exp <= 0 {
        return 0;
    }
    ((exp as u16) << 10) | ((bits >> 13) & 0x3FF) as u16
}

/// Writes `picture` into `to`, rows `pitch` bytes apart, as `texel`s.
/// The colours are display values: stored as they are in the eight- and
/// ten-bit formats (which the title's frame fills with display values),
/// made linear for the float one.
///
/// # Safety
/// `to` must be writable for `pitch * picture.height` bytes, and `pitch`
/// at least `picture.width * texel.bytes()`.
pub(crate) unsafe fn encode(picture: &Picture, texel: Texel, to: *mut u8, pitch: usize) {
    let linear = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    for y in 0..picture.height as usize {
        let row = &picture.pixels[y * picture.width as usize..(y + 1) * picture.width as usize];
        // SAFETY: inside the caller's rows.
        let out = unsafe { to.add(y * pitch) };
        for (x, &[r, g, b]) in row.iter().enumerate() {
            // SAFETY: as above; `x` is below the width.
            unsafe {
                match texel {
                    Texel::Rgba8 => out
                        .add(4 * x)
                        .cast::<[u8; 4]>()
                        .write_unaligned([r, g, b, 255]),
                    Texel::Bgra8 => out
                        .add(4 * x)
                        .cast::<[u8; 4]>()
                        .write_unaligned([b, g, r, 255]),
                    Texel::Rgb10a2 => {
                        let ten = |v: u8| u32::from(v) * 1023 / 255;
                        let v = ten(r) | ten(g) << 10 | ten(b) << 20 | 3 << 30;
                        out.add(4 * x).cast::<u32>().write_unaligned(v);
                    }
                    Texel::Rgba16f => {
                        let v = [half(linear(r)), half(linear(g)), half(linear(b)), half(1.0)];
                        out.add(8 * x).cast::<[u16; 4]>().write_unaligned(v);
                    }
                }
            }
        }
    }
}

/// The panel to draw at `place`: its number, its picture and its inset scale,
/// unless it is the one numbered `drawn`. Drawn outside the place's lock.
fn picture(place: Place, drawn: u64, width: u32, height: u32, corner_scale: f32) -> Option<(u64, Picture, f32)> {
    let (number, content) = {
        let panel = SLOTS[place as usize].panel.lock().unwrap_or_else(|e| e.into_inner());
        let (number, panel) = panel.as_ref()?;
        if *number == drawn {
            return None;
        }
        (*number, panel.clone())
    };
    match content {
        Content::Grid(panel) => {
            let look = match place {
                Place::Middle => {
                    let s = scale(&panel, width, height);
                    (s > 0).then(|| Look::menu(s))
                }
                Place::Corner | Place::Top => {
                    let look = Look::corner(corner_scale);
                    let (w, h) = size(&panel, &look);
                    (look.px(w + 32) <= width && look.px(h + 32) <= height).then_some(look)
                }
            }?;
            Some((number, raster(&panel, look), look.scale))
        }
        Content::Menu(menu) => {
            let s = menu_scale(width, height)?;
            Some((number, raster_menu(&menu, s), s))
        }
    }
}

pub(crate) use copy::record;

/// The copy of the drawn panel into the back buffer (D3D12).
mod copy {
    use std::sync::Mutex;

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    use super::{PLACES, Place, SLOTS, Texel, encode, picture};

    /// A place's drawn panel: an upload buffer laid out as a texture of the
    /// back buffer's format, for one output, and the number of the panel in
    /// it. A changed panel is drawn into a new buffer; the one before lives
    /// on with the lists that copy from it.
    struct Drawn {
        output: (u32, u32, i32),
        buffer: Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>,
        number: u64,
        /// How far the picture stands in from the output's edges (the
        /// corner's panel).
        inset: u32,
        /// Scale at which the picture was rasterized.
        scale: f32,
    }

    /// Between the corner's panel and the output's edges, before scaling.
    const CORNER_INSET: u32 = 16;

    /// The scale the corner's panel is drawn at: the monitor's scale for
    /// text (its DPI over 96) times how much the picture is stretched into
    /// the window, so that the panel is as large on the screen as the
    /// system's setting asks of text. At 96 DPI it is 3/4: the font's lines
    /// are 18 pixels, a little above the system's own text. In eighths, so
    /// that the panel's edges fall the same from one drawing to the next.
    fn corner_scale(back_height: u32) -> f32 {
        const AT_96_DPI: f32 = 0.75;
        let (dpi, client_height) = crate::host::shown_dpi().unwrap_or((96, back_height));
        let stretch = if client_height > 0 { back_height as f32 / client_height as f32 } else { 1.0 };
        ((dpi as f32 / 96.0 * AT_96_DPI * stretch * 8.0).round() / 8.0).clamp(0.5, 4.0)
    }

    static DRAWN: [Mutex<Option<Drawn>>; 3] = [const { Mutex::new(None) }; 3];

    fn texel(format: DXGI_FORMAT) -> Option<Texel> {
        Some(match format {
            DXGI_FORMAT_R8G8B8A8_UNORM => Texel::Rgba8,
            DXGI_FORMAT_B8G8R8A8_UNORM => Texel::Bgra8,
            DXGI_FORMAT_R10G10B10A2_UNORM => Texel::Rgb10a2,
            DXGI_FORMAT_R16G16B16A16_FLOAT => Texel::Rgba16f,
            _ => return None,
        })
    }

    /// Records into `list` the copies of the panels shown into `back` (in
    /// the copy-destination state, `width` x `height` of `format`), drawing
    /// a panel first if it changed. Returns the buffers copied from, which
    /// the caller keeps until the list has run; `None` if nothing was
    /// recorded.
    pub(crate) fn record(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
    ) -> Option<Vec<ID3D12Resource>> {
        let texel = texel(format)?;
        let buffers: Vec<ID3D12Resource> = PLACES
            .iter()
            .filter(|&&place| SLOTS[place as usize].shown.load(std::sync::atomic::Ordering::Acquire))
            .filter_map(|&place| record_one(host, list, back, format, texel, width, height, place))
            .collect();
        (!buffers.is_empty()).then_some(buffers)
    }

    /// [`record`] for the panel at `place`.
    #[allow(clippy::too_many_arguments)]
    fn record_one(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        texel: Texel,
        width: u32,
        height: u32,
        place: Place,
    ) -> Option<ID3D12Resource> {
        let mut drawn = DRAWN[place as usize].lock().unwrap_or_else(|e| e.into_inner());
        let output = (width, height, format.0);
        if drawn.as_ref().is_some_and(|d| d.output != output) {
            *drawn = None;
        }
        let d = drawn.get_or_insert_with(|| Drawn { output, buffer: None, number: 0, inset: 0, scale: 1.0 });
        if let Some((number, picture, s)) = picture(place, d.number, width, height, corner_scale(height)) {
            let pitch = (picture.width as u64 * texel.bytes() as u64)
                .next_multiple_of(u64::from(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT));
            let (resource, data) = host.upload_buffer(crate::hostmem::Pool::Upload, pitch * u64::from(picture.height))?;
            let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: format,
                    Width: picture.width,
                    Height: picture.height,
                    Depth: 1,
                    RowPitch: pitch as u32,
                },
            };
            // SAFETY: the new buffer, mapped, is `pitch` bytes a row for the
            // picture's rows, and nothing reads it yet.
            unsafe { encode(&picture, texel, data, pitch as usize) };
            d.buffer = Some((resource, footprint));
            d.number = number;
            d.inset = if place == Place::Middle { 0 } else { (CORNER_INSET as f32 * s).round() as u32 };
            d.scale = s;
        }
        let (buffer, footprint) = d.buffer.as_ref()?;
        let f = footprint.Footprint;
        let inset = d.inset;
        if f.Width + inset > width || f.Height + inset > height {
            return None;
        }
        let (x, y) = match place {
            Place::Middle => {
                let pos = ((width - f.Width) / 2, (height - f.Height) / 2);
                *super::MENU_RECT.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((pos.0, pos.1, f.Width, f.Height, d.scale, width, height));
                pos
            }
            Place::Corner => (inset, inset),
            Place::Top => ((width - f.Width) / 2, inset),
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *footprint },
        };
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(back) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        // SAFETY: an open list; the back buffer is a copy destination and
        // holds the footprint at (x, y); the caller keeps the buffer until
        // the list has run.
        unsafe { list.CopyTextureRegion(&to, x, y, 0, &from, None) };
        Some(buffer.clone())
    }
}
