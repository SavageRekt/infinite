//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls). While it is open, and
//! until everything is let go after it closes, the title is given no pad
//! or keyboard input. Drawn by `larp_gpu::overlay`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use larp_game::settings::When;
use larp_gpu::overlay::{self, LauncherMenu, MenuItem, Tone};

use super::{Pick, QUEUED, State, file, save, state};

/// Lock-free flag for the window procedure to know when the F10 menu is open.
static OPEN: AtomicBool = AtomicBool::new(false);

pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

/// Options shown at once in the settings card; the list scrolls past them.
const VISIBLE: usize = 12;
const CATEGORY_COUNT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Display = 0,
    RayTracing = 1,
    Shadows = 2,
    World = 3,
    Water = 4,
    System = 5,
}

const CATEGORIES: [Category; CATEGORY_COUNT] = [
    Category::Display,
    Category::RayTracing,
    Category::Shadows,
    Category::World,
    Category::Water,
    Category::System,
];

impl Category {
    const fn name(self) -> &'static str {
        match self {
            Category::Display => "Display",
            Category::RayTracing => "Ray Tracing",
            Category::Shadows => "Shadows",
            Category::World => "World",
            Category::Water => "Water",
            Category::System => "System",
        }
    }

    const fn subtitle(self) -> &'static str {
        match self {
            Category::Display => "Frame pacing, DLSS / FSR upscaling, frame gen, and display.",
            Category::RayTracing => "Hardware ray tracing, global illumination, and reflections.",
            Category::Shadows => "Sun, local, soft, foliage, and terrain shadow quality.",
            Category::World => "Textures, lighting, volumetrics, hair, foliage, and LODs.",
            Category::Water => "Water simulation, tessellation, and reflection resolution.",
            Category::System => "Async compute, VRS, fine texture LODs, and engine flags.",
        }
    }
}

/// Maps each setting key to its AAA in-game menu category and display sort order.
fn classify(key: &str) -> (Category, u16) {
    match key {
        // --- Display & Upscaling ---
        "frame_rate" => (Category::Display, 1),
        "upscaler" => (Category::Display, 2),
        "upscaler_mode" => (Category::Display, 3),
        "dlss_preset" => (Category::Display, 4),
        "upscaler_sharpening" => (Category::Display, 5),
        "mip_lod_bias" => (Category::Display, 6),
        "frame_generation" => (Category::Display, 7),
        "frame_generator" => (Category::Display, 8),
        "reflex" => (Category::Display, 9),
        "scaling_mode" => (Category::Display, 10),
        "taa" => (Category::Display, 11),
        "sync_interval" => (Category::Display, 12),
        "gamma" => (Category::Display, 13),
        "motion_blur" => (Category::Display, 14),
        "motion_blur_limit" => (Category::Display, 15),
        "motion_blur_scale" => (Category::Display, 16),
        "vehicle_camera" => (Category::Display, 17),

        // --- Ray Tracing ---
        "rt_directional_shadows" => (Category::RayTracing, 1),
        "rt_local_shadows" => (Category::RayTracing, 2),
        "rt_dynamic_shadows" => (Category::RayTracing, 3),
        "rt_lod_light_shadows" => (Category::RayTracing, 4),
        "bvh_quality" => (Category::RayTracing, 5),
        "global_illumination_quality" => (Category::RayTracing, 6),
        "reflection_quality" => (Category::RayTracing, 7),
        "mirror_quality" => (Category::RayTracing, 8),
        "ssro_sample_count" => (Category::RayTracing, 9),

        // --- Shadows ---
        "directional_shadow_quality" => (Category::Shadows, 1),
        "local_shadow_quality" => (Category::Shadows, 2),
        "shadow_soft_shadows" => (Category::Shadows, 3),
        "directional_screen_space_shadow_quality" => (Category::Shadows, 4),
        "shadow_alpha_shadow_quality" => (Category::Shadows, 5),
        "shadow_alpha_tinted_shadows" => (Category::Shadows, 6),
        "shadow_grass_shadows" => (Category::Shadows, 7),
        "shadow_long_shadows" => (Category::Shadows, 8),
        "shadow_particle_shadows" => (Category::Shadows, 9),
        "world_height_shadow_quality" => (Category::Shadows, 10),

        // --- World & Detail ---
        "texture_detail" => (Category::World, 1),
        "texture_quality" => (Category::World, 2),
        "texture_streaming_quality" => (Category::World, 3),
        "max_tex_upgrades_per_frame" => (Category::World, 4),
        "manual_mip_bias" => (Category::World, 5),
        "lighting_quality" => (Category::World, 6),
        "volumetrics_quality" => (Category::World, 7),
        "volumetrics_lighting_quality" => (Category::World, 8),
        "volumetrics_raymarch_resolution_unclamped" => (Category::World, 9),
        "tessellation" => (Category::World, 10),
        "pom_quality" => (Category::World, 11),
        "subsurface_scatter_quality" => (Category::World, 12),
        "alpha_transmission" => (Category::World, 13),
        "particle_quality" => (Category::World, 14),
        "decal_quality" => (Category::World, 15),
        "deepsurface_quality" => (Category::World, 16),
        "timecycle_quality" => (Category::World, 17),
        "lens_flares_screen_res_div_exponent" => (Category::World, 18),
        "damage_models_enabled" => (Category::World, 19),
        "fur_display_quality" => (Category::World, 20),
        "hair_simulation_quality" => (Category::World, 21),
        "hair_gpu_memory_budget" => (Category::World, 22),
        "tree_quality" => (Category::World, 23),
        "tree_tessellation_enabled" => (Category::World, 24),
        "grass_lod" => (Category::World, 25),
        "lod_scale" => (Category::World, 26),
        "imposter_quality" => (Category::World, 27),
        "small_cull_threshold" => (Category::World, 28),
        "vehicle_hd_count" => (Category::World, 29),
        "vehicle_lod_bias" => (Category::World, 30),
        "vehicle_max_texture_quality" => (Category::World, 31),
        "ped_max_texture_quality" => (Category::World, 32),
        "ped_prop_max_texture_quality" => (Category::World, 33),
        "weapon_max_texture_quality" => (Category::World, 34),
        "decoration_resolution_shift" => (Category::World, 35),

        // --- Water ---
        "water_quality" => (Category::Water, 1),
        "water_lighting_quality" => (Category::Water, 2),
        "water_simulation_quality" => (Category::Water, 3),
        "water_surface_wave_sim_quality" => (Category::Water, 4),
        "water_tessellation_quality" => (Category::Water, 5),
        "water_reflection_ssr" => (Category::Water, 6),
        "water_reflection_res_x" => (Category::Water, 7),
        "water_reflection_res_y" => (Category::Water, 8),

        // --- System & Advanced ---
        "async_compute_enabled" => (Category::System, 1),
        "transfer_queues_enabled" => (Category::System, 2),
        "vrs_enabled" => (Category::System, 3),
        "map_msaa" => (Category::System, 4),
        "graphics_quality_preset" => (Category::System, 5),
        "desired_fps" => (Category::System, 6),
        "sharpen_intensity" => (Category::System, 7),
        "tex_lod_scale_global" => (Category::System, 20),
        "tex_lod_scale_mat_high" => (Category::System, 21),
        "tex_lod_scale_mat_med" => (Category::System, 22),
        "tex_lod_scale_mat_low" => (Category::System, 23),
        "tex_lod_scale_buildings" => (Category::System, 24),
        "tex_lod_scale_objects" => (Category::System, 25),
        "tex_lod_scale_hd" => (Category::System, 26),
        "tex_lod_scale_orphan_hd" => (Category::System, 27),
        "tex_lod_scale_lod" => (Category::System, 28),
        "tex_lod_scale_slod1" => (Category::System, 29),
        "tex_lod_scale_slod2" => (Category::System, 30),
        "tex_lod_scale_slod3" => (Category::System, 31),
        "tex_lod_scale_slod4" => (Category::System, 32),
        _ => (Category::System, 100),
    }
}

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Per category: the option the cursor is on and the first one shown.
    cursor: [usize; CATEGORY_COUNT],
    top: [usize; CATEGORY_COUNT],
    /// While a value is being chosen: its index in the option's picks
    /// (0 the default).
    edit: Option<usize>,
    /// What was held at the last poll.
    held: u32,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: bool,
    /// A line for the next panel (a refused change).
    note: Option<String>,
}

/// The options of category `page`, sorted in AAA in-game menu order.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    let want = CATEGORIES[page % CATEGORIES.len()];
    let mut items: Vec<(u16, usize)> = (0..s.opts.len())
        .filter(|&i| !s.opts[i].def.at_launch())
        .filter_map(|i| {
            let (cat, rank) = classify(s.opts[i].def.key);
            (cat == want).then_some((rank, i))
        })
        .collect();
    items.sort_by_key(|&(rank, idx)| (rank, idx));
    items.into_iter().map(|(_, idx)| idx).collect()
}

/// Where `pick` stands in an option's picks: the default first.
fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// The menu's share of a poll of the input: `held`, the actions held now,
/// and whether anything at all is pressed. True if the title is to get no
/// input from this poll.
pub fn input(held: u32, anything: bool) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            OPEN.store(true, Ordering::Relaxed);
            s.menu.swallow = false;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        if s.menu.swallow && anything {
            return true;
        }
        s.menu.swallow = false;
        return false;
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        act_on(s, act);
        if s.menu.open {
            show(s);
        }
    }
    true
}

fn close(s: &mut State) {
    s.menu.open = false;
    OPEN.store(false, Ordering::Relaxed);
    s.menu.edit = None;
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.swallow = true;
    overlay::hide();
}

/// Mouse hover in logical F10 menu coordinates `(0..1100, 0..684)`.
pub fn mouse_move(lx: f32, ly: f32) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    if !s.menu.open || s.menu.edit.is_some() {
        return;
    }
    // Setting rows live inside x = 244..1064, y = 116..500 (12 rows * 32px).
    if (244.0..=1064.0).contains(&lx) && (116.0..500.0).contains(&ly) {
        let slot = ((ly - 116.0) / 32.0) as usize;
        let page = s.menu.page % CATEGORIES.len();
        let list = on_page(s, page);
        let target = s.menu.top[page] + slot;
        if target < list.len() && s.menu.cursor[page] != target {
            s.menu.cursor[page] = target;
            s.menu.note = None;
            show(s);
        }
    }
}

/// Mouse click in logical F10 menu coordinates (`right`: right-click cycles previous / closes).
pub fn mouse_click(lx: f32, ly: f32, right: bool) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    if !s.menu.open {
        return;
    }
    // Click outside the menu window closes it.
    if !(0.0..=1100.0).contains(&lx) || !(0.0..=684.0).contains(&ly) {
        close(s);
        return;
    }
    // 1. Left sidebar category pills: x = 14..198, y = 128 + i * 48 (height 38).
    if !right && (14.0..=198.0).contains(&lx) && ly >= 128.0 {
        let rel = ly - 128.0;
        let idx = (rel / 48.0) as usize;
        if idx < CATEGORIES.len() && (rel % 48.0) <= 38.0 {
            s.menu.edit = None;
            s.menu.note = None;
            if s.menu.page != idx {
                s.menu.page = idx;
                show(s);
            }
            return;
        }
    }
    // 2. Setting rows: x = 244..1064, y = 116..500 (12 rows * 32px).
    if (244.0..=1064.0).contains(&lx) && (116.0..500.0).contains(&ly) {
        let slot = ((ly - 116.0) / 32.0) as usize;
        let page = s.menu.page % CATEGORIES.len();
        let list = on_page(s, page);
        let target = s.menu.top[page] + slot;
        if let Some(&o) = list.get(target) {
            s.menu.cursor[page] = target;
            s.menu.edit = None;
            s.menu.note = None;
            if let Some(var) = s.opts[o].def.env.filter(|_| s.opts[o].env.is_some()) {
                s.menu.note = Some(format!("Fixed by {var} in the environment: not changed here."));
            } else {
                let n = s.opts[o].def.choices.len() + 1;
                let cur = index(s.opts[o].wanted);
                let next = if right { (cur + n - 1) % n } else { (cur + 1) % n };
                change(s, o, pick(next));
            }
            show(s);
            return;
        }
    }
    // Right-click elsewhere cancels edit or closes menu.
    if right {
        if s.menu.edit.is_some() {
            s.menu.edit = None;
            show(s);
        } else {
            close(s);
        }
    }
}

/// Mouse wheel scroll in the F10 menu: scrolls the page viewport (`top`) directly
/// (`delta > 0` scrolls up, `< 0` scrolls down), keeping cursor in view.
pub fn mouse_wheel(delta: i32) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    if !s.menu.open || delta == 0 {
        return;
    }
    let page = s.menu.page % CATEGORIES.len();
    let list = on_page(s, page);
    let max_top = list.len().saturating_sub(VISIBLE);
    if max_top == 0 {
        return;
    }
    s.menu.edit = None;
    s.menu.note = None;
    let step = 3usize;
    let cur_top = s.menu.top[page].min(max_top);
    let new_top = if delta > 0 {
        cur_top.saturating_sub(step)
    } else {
        (cur_top + step).min(max_top)
    };
    if new_top != cur_top {
        s.menu.top[page] = new_top;
        // Keep the highlighted row inside the visible window.
        let cursor = &mut s.menu.cursor[page];
        if *cursor < new_top {
            *cursor = new_top;
        } else if *cursor >= new_top + VISIBLE {
            *cursor = new_top + VISIBLE - 1;
        }
        show(s);
    }
}

fn act_on(s: &mut State, act: u32) {
    let page = s.menu.page;
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let Some(&o) = list.get(at) else { return };
    s.menu.note = None;
    if let Some(e) = s.menu.edit {
        let n = s.opts[o].def.choices.len() + 1;
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            change(s, o, pick(e));
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }
    if act & UP != 0 {
        s.menu.cursor[page] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[page] = (at + 1) % list.len();
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + CATEGORIES.len() - 1) % CATEGORIES.len();
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % CATEGORIES.len();
    } else if act & CONFIRM != 0 {
        match s.opts[o].def.env.filter(|_| s.opts[o].env.is_some()) {
            Some(var) => {
                s.menu.note = Some(format!(
                    "Fixed by {var} in the environment: not changed here."
                ))
            }
            None => s.menu.edit = Some(index(s.opts[o].wanted)),
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    // The cursor's row stays in view.
    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.wanted == to {
        return;
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = match save(&s.path, &s.file.text()) {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now { "at once, by the layer" } else { "at the title's frame reset, which the layer asks for" }
                .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now { "at once" } else { "at once, by the title's frame reset" }.to_owned()
        }
        When::Start(why) => format!("at the next start ({why})"),
    };
    println!(
        "settings       menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
}

/// Words of `text` in lines of at most `width` characters.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("one line at least");
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

fn when_text(when: When) -> (&'static str, Tone) {
    match when {
        When::Now => ("now", Tone::Now),
        When::Reset => ("resets", Tone::Now),
        When::Start(_) => ("restart", Tone::Later),
    }
}

/// The Infinite Launcher-styled panel for the menu as it stands.
fn show(s: &State) {
    let page = s.menu.page % CATEGORIES.len();
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page].min(list.len().saturating_sub(1));
    let mut items = Vec::with_capacity(VISIBLE);
    for slot in 0..VISIBLE {
        let Some(&o) = list.get(top + slot) else {
            break;
        };
        let opt = &s.opts[o];
        let selected = top + slot == at;
        let (value, value_tone, status, status_tone, editing) = match (&opt.env, s.menu.edit.filter(|_| selected)) {
            (Some((text, _)), _) => (text.clone(), Tone::Fixed, "env".to_owned(), Tone::Fixed, false),
            (None, Some(e)) => {
                let (w, t) = when_text(opt.when(s.live));
                (opt.text(pick(e)), Tone::Value, w.to_owned(), t, true)
            }
            (None, None) => {
                let (w, t) = when_text(opt.when(s.live));
                (opt.text(opt.wanted), Tone::Value, w.to_owned(), t, false)
            }
        };
        items.push(MenuItem {
            label: opt.def.label.to_owned(),
            value,
            value_tone,
            status,
            status_tone,
            selected,
            editing,
        });
    }
    let selected = list.get(at).map(|&o| &s.opts[o]);
    let about = selected.map_or_else(Vec::new, |o| wrap(o.def.about, 66));
    let (effect_text, effect_tone, state_line) = match selected {
        Some(o) => match (&o.env, o.def.env) {
            (Some((text, _)), Some(var)) => (
                format!("Fixed by {var}={text} in the environment; the file's value is not used."),
                Tone::Fixed,
                String::new(),
            ),
            _ => {
                let when = o.when(s.live);
                let tone = if matches!(when, When::Now | When::Reset) { Tone::Now } else { Tone::Later };
                let running = if o.wanted != o.running && !matches!(when, When::Now | When::Reset) {
                    format!("This run: {}.", o.text(o.running))
                } else {
                    super::ours_status(o.def.target)
                };
                (file::when(when), tone, running)
            }
        },
        None => (String::new(), Tone::Dim, String::new()),
    };
    let effect = wrap(&effect_text, 66);
    let (note, note_tone) = if s.manager.is_none() && selected.is_some_and(|o| o.def.target.in_block()) {
        ("No hooks for this build: the title's settings are not changed.".to_owned(), Tone::Fixed)
    } else {
        (s.menu.note.clone().unwrap_or(state_line), Tone::Later)
    };
    let hints = if s.menu.edit.is_some() {
        vec![
            ("Left/Right".to_owned(), "Choose".to_owned()),
            ("Enter/A".to_owned(), "Apply".to_owned()),
            ("Esc/B".to_owned(), "Cancel".to_owned()),
        ]
    } else {
        vec![
            ("Up/Down".to_owned(), "Move".to_owned()),
            ("Left/Right".to_owned(), "Tab".to_owned()),
            ("Enter/A".to_owned(), "Edit".to_owned()),
            ("Esc/B".to_owned(), "Close".to_owned()),
            ("F10".to_owned(), "Hide".to_owned()),
        ]
    };
    overlay::show_menu(LauncherMenu {
        categories: CATEGORIES.iter().map(|c| c.name().to_owned()).collect(),
        active_category: page,
        subtitle: CATEGORIES[page].subtitle().to_owned(),
        counter: format!("{}/{}", if list.is_empty() { 0 } else { at + 1 }, list.len()),
        items,
        scroll_ratio: (top, VISIBLE, list.len()),
        about,
        effect,
        effect_tone,
        note,
        note_tone,
        hints,
    });
}
