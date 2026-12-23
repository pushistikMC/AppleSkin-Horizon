use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use mod_api::{
    ClientHost, ClientStoppedEvent, DrawContext, GameMode, GuiLayerPostEvent, Hooks, PlayerRef,
    Registrar, RegistrationContext, SettingKey, SettingSpec,
};

const ID: &str = "appleskin";
const FOOD_RIGHT: f32 = 91.0;
const FOOD_ROW_BOTTOM: f32 = 39.0;
const ICON_SIZE: f32 = 9.0;
const ICON_STEP: f32 = 8.0;
const EXHAUSTION_WIDTH: usize = 81;
const EXHAUSTION_HEIGHT: usize = 9;
const EXHAUSTION_COLOR: u32 = 0x8F28_2828;
const FADE_MS: f32 = 300.0;
const PULSE_MS: u128 = 1000;
const PULSE_DEPTH: f32 = 0.4;

const SATURATION: [&[&str]; 4] = [
    &[
        ".........",
        ".........",
        ".........",
        ".........",
        "......a..",
        "......a..",
        ".....b.aa",
        "......b.a",
        "......bb.",
    ],
    &[
        "...c.....",
        "....d....",
        ".....a...",
        "......a..",
        "......a..",
        "......a..",
        "....bb.aa",
        "......b.a",
        "......bb.",
    ],
    &[
        "..cc.....",
        "....d....",
        ".....a...",
        "......a..",
        "......a..",
        "..b...a..",
        "...bbb.aa",
        "......b.a",
        "......bb.",
    ],
    &[
        "..cc.....",
        ".d..d....",
        "a....a...",
        "a.....a..",
        ".b....a..",
        "..b...a..",
        "...bbb.aa",
        "......b.a",
        "......bb.",
    ],
];

const FOOD: &[&str] = &[
    "..ee.....",
    ".efhe....",
    "efcfde...",
    "ehfdbde..",
    ".ejbbbe..",
    "..ejbbe..",
    "...eeecee",
    "......ece",
    "......ee.",
];

const PALETTE: [u32; 10] = [
    0xFFC2A100, 0xFF9F8609, 0xFFE9D262, 0xFFDDC241, 0xFF0A0A0A, 0xFFE01700, 0xFFFB1900, 0xFFAB1200,
    0xFF9B1100, 0xFF282828,
];

static SETTING_KEYS: OnceLock<[SettingKey; 4]> = OnceLock::new();
static FADE: Mutex<FadeState> = Mutex::new(FadeState {
    alpha: 0.0,
    last_ms: 0,
    shown: None,
});

#[derive(Clone, Copy)]
struct FoodPreview {
    level: i32,
    saturation: f32,
    eaten_level: i32,
    eaten_saturation: f32,
}

#[derive(Default)]
struct FadeState {
    alpha: f32,
    last_ms: u128,
    shown: Option<FoodPreview>,
}

#[derive(Default)]
struct Mod;

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        let keys = [
            registrar
                .register_setting(SettingSpec::toggle(
                    "saturation",
                    "appleskin.setting.saturation",
                    true,
                ))
                .expect("AppleSkin saturation setting must register"),
            registrar
                .register_setting(SettingSpec::toggle(
                    "exhaustion",
                    "appleskin.setting.exhaustion",
                    true,
                ))
                .expect("AppleSkin exhaustion setting must register"),
            registrar
                .register_setting(SettingSpec::toggle(
                    "preview",
                    "appleskin.setting.preview",
                    true,
                ))
                .expect("AppleSkin preview setting must register"),
            registrar
                .register_setting(SettingSpec::choice(
                    "animation",
                    "appleskin.setting.animation",
                    [
                        "appleskin.animation.fade",
                        "appleskin.animation.pulse",
                        "appleskin.animation.both",
                    ],
                    2,
                ))
                .expect("AppleSkin animation setting must register"),
        ];
        SETTING_KEYS
            .set(keys)
            .expect("AppleSkin settings are registered only once");
    }

    fn gui_layer_post(&self, host: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
        if event.layer != "minecraft:food_level"
            || !host.on(ID)
            || matches!(
                host.hud_mode(),
                mod_api::HudMode::NoHud | mod_api::HudMode::AllHidden
            )
        {
            return;
        }

        let Some(keys) = SETTING_KEYS.get() else {
            return;
        };
        let saturation_enabled = host
            .setting_bool(keys[0])
            .expect("AppleSkin saturation setting must be readable");
        let exhaustion_enabled = host
            .setting_bool(keys[1])
            .expect("AppleSkin exhaustion setting must be readable");
        let preview_enabled = host
            .setting_bool(keys[2])
            .expect("AppleSkin preview setting must be readable");
        let animation = host
            .setting_choice(keys[3])
            .expect("AppleSkin animation setting must be readable");

        let Some(player) = host.local_player() else {
            return;
        };
        if matches!(
            player.game_mode(host),
            Some(GameMode::Creative | GameMode::Spectator)
        ) {
            return;
        }
        let Some(food) = player.food(host) else {
            return;
        };

        let Some(preview) =
            held_food(host, player, food.level, food.saturation).filter(|_| preview_enabled)
        else {
            let (alpha, shown) = advance_fade(None, clock_millis());
            if let Some(shown) = shown {
                let width = event.draw.size()[0];
                draw_preview(event.draw, shown, width, alpha, false, animation);
            }
            if saturation_enabled {
                draw_saturation(event.draw, food.saturation);
            }
            if exhaustion_enabled {
                draw_exhaustion(event.draw, food.exhaustion);
            }
            return;
        };

        if saturation_enabled {
            draw_saturation(event.draw, food.saturation);
        }
        if exhaustion_enabled {
            draw_exhaustion(event.draw, food.exhaustion);
        }
        let (alpha, _) = advance_fade(Some(preview), clock_millis());
        let width = event.draw.size()[0];
        draw_preview(event.draw, preview, width, alpha, true, animation);
    }

    fn client_stopped(&self, _: &mut dyn ClientHost, _: &mut ClientStoppedEvent) {
        let mut state = FADE.lock().unwrap_or_else(|error| error.into_inner());
        *state = FadeState::default();
    }
}

fn held_food(
    host: &dyn ClientHost,
    player: PlayerRef,
    level: i32,
    saturation: f32,
) -> Option<FoodPreview> {
    let slot = player.selected_slot(host)? as u32;
    let stack = player.with_inventory(host, |inventory| {
        inventory.get(slot).and_then(|view| view.project())
    })??;
    let item_id = stack.item().id(host)?;
    let (nutrition, saturation_added) = vanilla_food(item_id)?;
    let eaten_level = (level + nutrition).clamp(0, 20);
    Some(FoodPreview {
        level,
        saturation,
        eaten_level,
        eaten_saturation: (saturation + saturation_added).clamp(0.0, eaten_level as f32),
    })
}

fn vanilla_food(id: &str) -> Option<(i32, f32)> {
    Some(match id {
        "minecraft:apple" => (4, 2.4),
        "minecraft:baked_potato" => (5, 6.0),
        "minecraft:beetroot" => (1, 1.2),
        "minecraft:beetroot_soup" | "minecraft:mushroom_stew" | "minecraft:suspicious_stew" => {
            (6, 7.2)
        }
        "minecraft:rabbit_stew" => (10, 12.0),
        "minecraft:bread" => (5, 6.0),
        "minecraft:carrot" => (3, 3.6),
        "minecraft:chicken" => (2, 0.6),
        "minecraft:cooked_chicken" => (6, 7.2),
        "minecraft:cooked_cod" => (5, 6.0),
        "minecraft:cooked_mutton" => (6, 9.6),
        "minecraft:cooked_porkchop" | "minecraft:cooked_beef" => (8, 12.8),
        "minecraft:cooked_rabbit" => (5, 6.0),
        "minecraft:cooked_salmon" => (6, 7.2),
        "minecraft:cookie" => (2, 0.4),
        "minecraft:dried_kelp" => (1, 0.6),
        "minecraft:glow_berries" | "minecraft:sweet_berries" => (2, 0.4),
        "minecraft:golden_apple" | "minecraft:enchanted_golden_apple" => (4, 9.6),
        "minecraft:golden_carrot" => (6, 14.4),
        "minecraft:honey_bottle" => (6, 1.2),
        "minecraft:melon_slice" => (2, 1.2),
        "minecraft:poisonous_potato" => (2, 0.6),
        "minecraft:porkchop" | "minecraft:beef" => (3, 1.8),
        "minecraft:potato" => (1, 0.6),
        "minecraft:pumpkin_pie" => (8, 4.8),
        "minecraft:cod" | "minecraft:salmon" => (2, 0.4),
        "minecraft:mutton" => (2, 0.6),
        "minecraft:rabbit" => (3, 0.9),
        "minecraft:rotten_flesh" => (4, 0.8),
        "minecraft:spider_eye" => (2, 0.8),
        "minecraft:tropical_fish" | "minecraft:pufferfish" => (1, 0.2),
        "minecraft:chorus_fruit" => (4, 2.4),
        _ => return None,
    })
}

fn draw_saturation(draw: &mut dyn DrawContext, saturation: f32) {
    let width = draw.size()[0];
    let right = width / 2.0 + FOOD_RIGHT;
    let y = draw.size()[1] - FOOD_ROW_BOTTOM;
    let amount = (saturation.clamp(0.0, 20.0) / 2.0).ceil() as usize;
    let units = saturation.clamp(0.0, 20.0) / 2.0;
    for i in 0..amount {
        let share = units - i as f32;
        let frame = if share >= 1.0 {
            3
        } else if share > 0.5 {
            2
        } else if share > 0.25 {
            1
        } else {
            0
        };
        draw_icon(
            draw,
            right - ICON_SIZE - ICON_STEP * i as f32,
            y,
            SATURATION[frame],
            ICON_SIZE as usize,
            1.0,
        );
    }
}

fn draw_exhaustion(draw: &mut dyn DrawContext, exhaustion: f32) {
    if !exhaustion.is_finite() {
        return;
    }
    let width = (exhaustion.clamp(0.0, 4.0) / 4.0 * EXHAUSTION_WIDTH as f32) as usize;
    let right = draw.size()[0] / 2.0 + FOOD_RIGHT;
    let y = draw.size()[1] - FOOD_ROW_BOTTOM;
    for x in 0..width {
        for row in 0..EXHAUSTION_HEIGHT {
            if (EXHAUSTION_WIDTH - width + x + row) % 2 == 1 {
                draw.fill(
                    [right - width as f32 + x as f32, y + row as f32, 1.0, 1.0],
                    EXHAUSTION_COLOR,
                );
            }
        }
    }
}

fn draw_preview(
    draw: &mut dyn DrawContext,
    preview: FoodPreview,
    width: f32,
    alpha: f32,
    present: bool,
    animation: u32,
) {
    if preview.eaten_level <= preview.level && preview.eaten_saturation <= preview.saturation {
        return;
    }
    let now = clock_millis();
    let pulse = 0.5 - 0.5 * (now % PULSE_MS) as f32 / PULSE_MS as f32 * std::f32::consts::TAU;
    let pulse = 0.5 - 0.5 * pulse.cos();
    let opacity = match animation {
        0 => alpha,
        1 if present => 1.0 - PULSE_DEPTH * pulse,
        1 => 0.0,
        _ => {
            let ramp = ((alpha - 0.9) / 0.1).clamp(0.0, 1.0);
            alpha * (1.0 - PULSE_DEPTH * pulse * ramp)
        }
    };
    if opacity <= 0.0 {
        return;
    }
    let right = width / 2.0 + FOOD_RIGHT;
    let y = draw.size()[1] - FOOD_ROW_BOTTOM;
    if preview.eaten_level > preview.level {
        let from = (preview.level / 2).max(0) as usize;
        let to = ((preview.eaten_level + 1) / 2).max(0) as usize;
        for i in from..to.min(10) {
            let half = (preview.eaten_level % 2 != 0) && i + 1 == to;
            draw_icon(
                draw,
                right - ICON_SIZE - ICON_STEP * i as f32,
                y,
                FOOD,
                if half { 4 } else { 9 },
                opacity * 0.7,
            );
        }
    }
    let saturation = preview.eaten_saturation.clamp(0.0, 20.0) / 2.0;
    for i in 0..saturation.ceil() as usize {
        let share = saturation - i as f32;
        let frame = if share >= 1.0 {
            3
        } else if share > 0.5 {
            2
        } else if share > 0.25 {
            1
        } else {
            0
        };
        draw_icon(
            draw,
            right - ICON_SIZE - ICON_STEP * i as f32,
            y,
            SATURATION[frame],
            9,
            opacity * 0.7,
        );
    }
}

fn draw_icon(
    draw: &mut dyn DrawContext,
    x: f32,
    y: f32,
    grid: &[&str],
    columns: usize,
    opacity: f32,
) {
    for (row, line) in grid.iter().enumerate() {
        let bytes = line.as_bytes();
        let mut col = 0;
        while col < columns {
            let ch = bytes[col];
            let start = col;
            while col < columns && bytes[col] == ch {
                col += 1;
            }
            if ch != b'.' {
                let color = PALETTE[usize::from(ch - b'a')];
                let alpha = (((color >> 24) as f32) * opacity.clamp(0.0, 1.0)) as u32;
                draw.fill(
                    [x + start as f32, y + row as f32, (col - start) as f32, 1.0],
                    (alpha << 24) | (color & 0x00FF_FFFF),
                );
            }
        }
    }
}

fn advance_fade(current: Option<FoodPreview>, now: u128) -> (f32, Option<FoodPreview>) {
    let mut state = FADE.lock().unwrap_or_else(|error| error.into_inner());
    let delta = if state.last_ms == 0 {
        0.0
    } else {
        now.saturating_sub(state.last_ms).min(100) as f32
    };
    state.last_ms = now;
    let target = if current.is_some() { 1.0 } else { 0.0 };
    if state.alpha < target {
        state.alpha = (state.alpha + delta / FADE_MS).min(target);
    } else {
        state.alpha = (state.alpha - delta / FADE_MS).max(target);
    }
    if let Some(preview) = current {
        state.shown = Some(preview);
    } else if state.alpha == 0.0 {
        state.shown = None;
    }
    (state.alpha, state.shown)
}

fn clock_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis())
}
