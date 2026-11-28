//! Client side: builds the tooltip for the crosshair's target and draws it.
use crate::payloads::{BLOCK_INFO, ENTITY_INFO};
use crate::settings::{self as s, Position, Role};
use crate::kit::gui;
use crate::text::*;
use crate::{lock, MINING, TICKS};
use mod_api::{
    BlockState, ClientHost, CrosshairTarget, DrawContext, EntityRef, GuiDraw, Hand,
    HostBlockStates, ItemKey, Text,
};
#[allow(unused_imports)]
use mod_api::prelude::*;
use mod_api::client::hud_layout::PoseOp;
use std::sync::atomic::Ordering;

/// The mining bar shows while the last mining prediction is at most this many ticks old.
const MINING_FRESH: u32 = 4;
/// Container contents shown at most: two rows of nine.
const MAX_ITEMS: usize = 18;
const ITEMS_PER_ROW: usize = 9;

/// Vanilla crops whose `age` property is growth. Any modded block with an `age` property also
/// counts; vanilla's other `age` blocks (fire, cactus, sugar cane, kelp, bamboo…) use it as an
/// internal counter.
const VANILLA_CROPS: &[&str] = &[
    "wheat",
    "carrots",
    "potatoes",
    "beetroots",
    "melon_stem",
    "pumpkin_stem",
    "cocoa",
    "nether_wart",
    "sweet_berry_bush",
    "torchflower_crop",
    "pitcher_crop",
];

/// What the overlay shows: an optional icon, lines of text, a row of items (container
/// contents, an item frame's item), a villager's trades and an optional progress bar (mining).
pub struct Tooltip {
    icon: Option<ItemKey>,
    lines: Vec<(String, Role)>,
    /// A mob's health and most, drawn as the HUD's hearts under the title.
    hearts: Option<(f32, f32)>,
    items: Vec<(ItemKey, i32)>,
    trades: Vec<Trade>,
    bar: Option<f32>,
}

/// One trade row: its costs (one or two), its result, and whether it is out of stock.
pub struct Trade {
    costs: Vec<(ItemKey, i32)>,
    result: (ItemKey, i32),
    out: bool,
}

/// A trade row's cells, left to right in a left-to-right language: the costs' cells, the
/// arrow's and the result's.
fn trade_cells(costs: usize) -> (std::ops::Range<usize>, usize, usize) {
    (0..costs, costs, costs + 1)
}

/// The arrow between a trade's costs and its result: it points the way the row reads.
fn trade_arrow(rtl: bool) -> &'static str {
    if rtl { "←" } else { "→" }
}

/// The tooltip for what the crosshair is on, or None when it's on nothing.
pub fn look(host: &dyn ClientHost) -> Option<Tooltip> {
    match host.crosshair_target()? {
        CrosshairTarget::Block { pos, state, .. } => {
            look_block(host, [pos.x, pos.y, pos.z], state)
        }
        CrosshairTarget::Entity { entity, .. } => look_entity(host, entity),
        _ => None,
    }
}

use crate::kit::lang::item_key;

/// Whether a mod's name line is said: never for the game's own things (every box said
/// "Minecraft": seen in the game).
fn mod_line(namespace: &str) -> bool {
    namespace != "minecraft"
}

/// Whether to warn that the block will drop nothing: only while it is being mined, with the
/// tool really in the hand then (Hands may have swapped the hotbar's best tool in on the first
/// hit, so the item held before the hit says nothing; "needs the right tool" over plain stone
/// went stale that way: seen in the game). A tool that can harvest says nothing.
fn wrong_tool(mining: bool, needs_tool: bool, held_ok: bool) -> bool {
    mining && needs_tool && !held_ok
}

/// A box worth showing: more than a name (plain stone or grass shows nothing).
fn worth(lines: usize, items: usize, trades: usize, hearts: bool, bar: bool) -> bool {
    lines > 1 || items > 0 || trades > 0 || hearts || bar
}

fn look_block(host: &dyn ClientHost, pos: [i32; 3], state: BlockState) -> Option<Tooltip> {
    let block = state.block();
    let id = block.id(host);
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", &id));
    let mut lines = vec![(id_name(host, "block", &id), Role::Title)];
    let mut items = Vec::new();
    let states = host.block_states();
    let text_of = |name: &str| -> Option<String> {
        Some(state.property(&states, name).ok()??.to_owned())
    };
    let number_of = |name: &str| -> Option<(u32, u32)> {
        let value: u32 = text_of(name)?.parse().ok()?;
        let max = states
            .definition(block)?
            .into_iter()
            .find(|p| p.name == name)?
            .values
            .iter()
            .filter_map(|v| v.parse::<u32>().ok())
            .max()?;
        Some((value, max))
    };
    let mut push = |key: &str, args: &[&str], role: Role| lines.push((tr(host, key, args), role));

    // Crop growth, as Jade's "Growth: 57%" / "Mature".
    if s::on(host, s::GROWTH)
        && (namespace != "minecraft" || VANILLA_CROPS.contains(&path))
        && let Some((age, max)) = number_of("age")
        && max > 0
    {
        if age >= max {
            push("jade.mature", &[], Role::Good);
        } else {
            push("jade.growth", &[&format!("{}%", age * 100 / max)], Role::Info);
        }
    }

    // Block state details: levels, redstone, note blocks…
    if s::on(host, s::BLOCK_STATES) {
        let level = |value: u32, max: u32| (format!("{value} / {max}"), value >= max);
        let mut lvl = |key: &str, prop: &str| {
            if let Some((value, max)) = number_of(prop) {
                let (text, full) = level(value, max);
                push(key, &[&text], if full { Role::Good } else { Role::Info });
            }
        };
        match path {
            "beehive" | "bee_nest" => lvl("jade.honey", "honey_level"),
            "composter" => lvl("jade.compost", "level"),
            "respawn_anchor" => lvl("jade.charges", "charges"),
            "farmland" => lvl("jade.moisture", "moisture"),
            "turtle_egg" | "sniffer_egg" => lvl("jade.hatch", "hatch"),
            "redstone_wire" | "daylight_detector" | "target" | "sculk_sensor"
            | "calibrated_sculk_sensor" | "weighted_pressure_plate" => {
                if let Some((power, _)) = number_of("power") {
                    push("jade.power", &[&power.to_string()], Role::Info);
                }
            }
            "repeater" => {
                if let Some(delay) = text_of("delay") {
                    push("jade.delay", &[&delay], Role::Info);
                }
            }
            "comparator" => {
                if let Some(mode) = text_of("mode") {
                    push(&format!("jade.comparator.{mode}"), &[], Role::Info);
                }
            }
            "lever" => {
                let on = text_of("powered").as_deref() == Some("true");
                push(
                    if on { "jade.on" } else { "jade.off" },
                    &[],
                    if on { Role::Good } else { Role::Bad },
                );
            }
            "note_block" => {
                if let Some((note, _)) = number_of("note") {
                    let instrument = text_of("instrument").map(|i| words(&i)).unwrap_or_default();
                    let text = format!("{} ({note}) \u{2013} {instrument}", note_name(note));
                    push("jade.note", &[&text], Role::Info);
                }
            }
            "cake" => {
                if let Some((bites, max)) = number_of("bites") {
                    let left = (max + 1 - bites).to_string();
                    push("jade.slices", &[&left, &(max + 1).to_string()], Role::Info);
                }
            }
            _ => {}
        }
    }

    // Server-side block entity data.
    if let Some(info) = lock(&BLOCK_INFO).as_ref().filter(|i| [i.x, i.y, i.z] == pos) {
        if s::on(host, s::WORK) {
            if let Some(f) = info.cooking {
                push("jade.cooking", &[&percent(f)], Role::Info);
            }
            if let Some(f) = info.brewing {
                push("jade.brewing", &[&percent(f)], Role::Info);
            }
        }
        if s::on(host, s::BLOCK_STATES) {
            if let Some(mob) = &info.spawner {
                push("jade.spawner", &[&id_name(host, "entity", mob)], Role::Info);
            }
            if let Some(bees) = info.bees {
                push("jade.bees", &[&bees.to_string()], Role::Info);
            }
            if let Some(record) = &info.record {
                let (ns, disc) = record.split_once(':').unwrap_or(("minecraft", record));
                let song = disc.strip_prefix("music_disc_").unwrap_or(disc);
                let name = translated(host, &format!("jukebox_song.{ns}.{song}"), song);
                push("jade.record", &[&name], Role::Info);
            }
        }
        if s::on(host, s::CONTAINERS) {
            if info.loot {
                push("jade.loot", &[], Role::Info);
            }
            items = info
                .items
                .iter()
                .filter_map(|i| Some((item_key(host, &i.id)?, i.count)))
                .take(MAX_ITEMS)
                .collect();
        }
    }

    let now = TICKS.load(Ordering::Relaxed);
    let mining = lock(&MINING)
        .filter(|(at, progress, seen)| {
            *at == pos && *progress > 0.0 && now.wrapping_sub(*seen) <= MINING_FRESH
        })
        .map(|(_, progress, _)| progress.min(1.0));

    // Harvestability, for blocks that drop nothing without the right tool.
    if s::on(host, s::HARVEST) {
        let needs_tool = states.requires_correct_tool(state) == Some(true);
        let held_ok = host
            .local_player()
            .and_then(|p| host.living(p.entity()))
            .and_then(|l| l.hand_item(host, Hand::Main))
            .and_then(|stack| states.is_correct_tool_for_drops(state, &stack))
            .unwrap_or(false);
        if wrong_tool(mining.is_some(), needs_tool, held_ok) {
            push("jade.wrong_tool", &[], Role::Bad);
        }
    }
    if s::on(host, s::MOD_NAME) && mod_line(namespace) {
        lines.push((words(namespace), Role::Mod));
    }
    let bar = mining.filter(|_| s::on(host, s::MINING));

    worth(lines.len(), items.len(), 0, false, bar.is_some()).then(|| Tooltip {
        icon: host.block_item(block),
        lines,
        hearts: None,
        items,
        trades: Vec::new(),
        bar,
    })
}

fn look_entity(host: &dyn ClientHost, entity: EntityRef) -> Option<Tooltip> {
    let name = entity.name(host).unwrap_or_default();
    let title = name.clone();
    let mut lines = vec![(name, Role::Title)];
    let mut items = Vec::new();
    let mut trades = Vec::new();
    let mut hearts = None;
    let info = lock(&ENTITY_INFO);
    if let Some(info) = info.as_ref().filter(|i| i.id.0 as u32 == entity.id()) {
        let mut push =
            |key: &str, args: &[&str], role: Role| lines.push((tr(host, key, args), role));
        if s::on(host, s::HEALTH)
            && let (Some(health), Some(max)) = (info.health, info.max_health)
        {
            hearts = Some((health, max));
        }
        if s::on(host, s::OWNER)
            && let Some(owner) = &info.owner
        {
            push("jade.owner", &[owner], Role::Info);
        }
        if s::on(host, s::MOUNTS) {
            if let Some(speed) = info.speed {
                push("jade.speed", &[&number(speed)], Role::Info);
            }
            if let Some(jump) = info.jump {
                push("jade.jump", &[&number(jump)], Role::Info);
            }
            if let Some(strength) = info.strength {
                push("jade.strength", &[&strength.to_string()], Role::Info);
            }
        }
        if s::on(host, s::ANIMALS) {
            match info.age {
                Some(age) if age < 0 => push("jade.grows_up", &[&duration(-age)], Role::Info),
                Some(age) if age > 0 => {
                    push("jade.breed_cooldown", &[&duration(age)], Role::Info)
                }
                _ => {}
            }
            if info.in_love.is_some() {
                push("jade.in_love", &[], Role::Love);
            }
            if let Some(egg) = info.egg.filter(|t| *t > 0) {
                push("jade.next_egg", &[&duration(egg)], Role::Info);
            }
        }
        if s::on(host, s::VILLAGERS) {
            if let Some(profession) = &info.profession {
                let (ns, job) = profession.split_once(':').unwrap_or(("minecraft", profession));
                let job = translated(host, &format!("entity.{ns}.villager.{job}"), job);
                let level = info
                    .villager_level
                    .map(|l| translated(host, &format!("merchant.level.{l}"), &l.to_string()))
                    .unwrap_or_default();
                // A villager with a job is already named after it: say the job once.
                if job == title {
                    push("jade.villager_level", &[&level], Role::Info);
                } else {
                    push("jade.villager", &[&job, &level], Role::Info);
                }
            }
            if let Some(time) = info.conversion {
                push("jade.curing", &[&duration(time)], Role::Good);
            }
        }
        if s::on(host, s::TRADES) {
            let key = |i: &crate::payloads::ItemCount| Some((item_key(host, &i.id)?, i.count));
            trades = info
                .trades
                .iter()
                .filter_map(|t| {
                    Some(Trade {
                        costs: t.costs.iter().map(key).collect::<Option<_>>()?,
                        result: key(&t.result)?,
                        out: t.out,
                    })
                })
                .collect();
        }
        if let Some(fuse) = info.fuse {
            push("jade.fuse", &[&number(fuse as f32 / 20.0)], Role::Bad);
        }
        if s::on(host, s::EFFECTS) {
            for effect in &info.effects {
                let name = id_name(host, "effect", &effect.id);
                let time = if effect.duration < 0 {
                    "\u{221E}".to_owned()
                } else {
                    duration(effect.duration)
                };
                let text = format!("{name} {} ({time})", roman(effect.amplifier));
                lines.push((text, Role::Info));
            }
        }
        if let Some(item) = &info.item
            && let Some(key) = item_key(host, &item.id)
        {
            items.push((key, item.count));
        }
        if s::on(host, s::MOD_NAME)
            && let Some((namespace, _)) = info.kind.split_once(':')
            && mod_line(namespace)
        {
            lines.push((words(namespace), Role::Mod));
        }
    }
    if lines.len() == 1 && lines[0].0.is_empty() && items.is_empty() {
        return None;
    }
    Some(Tooltip {
        icon: None,
        lines,
        hearts,
        items,
        trades,
        bar: None,
    })
}

/// An item count as Jade shows it under an icon: 64, 1.2k.
fn count_text(count: i32) -> String {
    if count >= 1000 {
        format!("{}k", number(count as f32 / 1000.0))
    } else {
        count.to_string()
    }
}

impl Tooltip {
    pub fn draw(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext) {
        const PAD: f32 = 4.0;
        const LINE: f32 = 10.0;
        const ICON: f32 = 16.0;
        const CELL: f32 = 18.0;
        const BAR: f32 = 2.0;
        const MARGIN: f32 = 4.0;
        const BAR_BACK: u32 = 0xFF40_4040;
        const BAR_FILL: u32 = 0xFFFF_FFFF;
        // A trade's arrow gets a wider cell, so the counts beside the icons never touch it.
        const ARROW: f32 = 24.0;
        // A trade's icons stand a little apart, so a count never runs into the next icon.
        const TRADE: f32 = 22.0;
        let scale = s::scale(host);

        let icon_room = if self.icon.is_some() { ICON + 4.0 } else { 0.0 };
        let text_w = self
            .lines
            .iter()
            .map(|(text, _)| draw.text_width(text))
            .fold(0.0, f32::max);
        // Hearts: the HUD's rows of ten under the title, or one heart and the numbers for a
        // mob with more than two rows (`hearts_text`).
        let shape = self.hearts.map(|(_, max)| gui::heart_rows(max, 2));
        let hearts_text = self
            .hearts
            .filter(|_| matches!(shape, Some(None)))
            .map(|(h, m)| format!("{} / {}", number(h), number(m)));
        let hearts_w = match (shape, &hearts_text) {
            (Some(Some((n, _))), _) => n.min(10) as f32 * gui::ICON + 1.0,
            (_, Some(t)) => gui::ICON + 3.0 + draw.text_width(t),
            _ => 0.0,
        };
        let hearts_h = match shape {
            Some(Some((_, rows))) => rows as f32 * (gui::ICON + 2.0) + 1.0,
            Some(None) => LINE,
            None => 0.0,
        };
        let text_h = self.lines.len() as f32 * LINE - 1.0 + hearts_h;
        let content_h = text_h.max(if self.icon.is_some() { ICON } else { 0.0 });
        let rows = self.items.len().div_ceil(ITEMS_PER_ROW);
        let items_w = self.items.len().min(ITEMS_PER_ROW) as f32 * CELL;
        let items_h = rows as f32 * CELL;
        let items_room = if rows > 0 { items_h + 3.0 } else { 0.0 };
        let trades_w = self.trades.iter().map(|t| (t.costs.len() + 1) as f32 * TRADE + ARROW).fold(0.0, f32::max);
        let trades_room = if self.trades.is_empty() { 0.0 } else { self.trades.len() as f32 * CELL + 3.0 };
        let bar_room = if self.bar.is_some() { BAR + 3.0 } else { 0.0 };
        let w = (icon_room + text_w.max(hearts_w)).max(items_w).max(trades_w) + 2.0 * PAD;
        let h = content_h + items_room + trades_room + bar_room + 2.0 * PAD;

        let [screen_w, _] = draw.size();
        let x = match s::position(host) {
            Position::Center => ((screen_w - w * scale) / 2.0).round(),
            Position::Left => MARGIN,
            Position::Right => (screen_w - w * scale - MARGIN).round(),
        };
        let origin = [x, MARGIN];
        // Right-to-left languages mirror the box: icon on the right, lines right-aligned,
        // item rows and the bar filling from the right. `flip` maps an LTR box x to its place.
        let rtl = crate::kit::rtl::right_to_left(host);
        let flip = |x: f32, width: f32| if rtl { w - x - width } else { x };

        // The size setting goes through the GUI pose, which applies only inside one `gui_paint`
        // buffer: the frame, the lines and the bar go in one buffer, in box pixels, after a
        // `Push` that moves and scales them. Item icons can't go in a buffer (its `Item` op only
        // draws hotbar slots), so they are drawn on their own at scaled positions and sizes,
        // then a second buffer draws the stack counts over them.
        // The game's tooltip panel (as Team's cards): its visible edge is the box's edge.
        let mut paint = Painter::new(origin, scale);
        let v = gui::VISIBLE;
        paint.ops.extend(gui::panel([v, v, w - 2.0 * v, h - 2.0 * v], gui::PLAIN));

        let text_x = PAD + icon_room;
        let text_y = PAD + ((content_h - text_h) / 2.0).round();
        // Line i's top: the title, then the hearts, then the rest.
        let line_y = |i: usize| text_y + i as f32 * LINE + if i > 0 { hearts_h } else { 0.0 };
        for (i, (text, role)) in self.lines.iter().enumerate() {
            let at = [flip(text_x, draw.text_width(text)), line_y(i)];
            paint.text(text, at, role.colour(), true);
        }
        if let Some((health, _)) = self.hearts {
            let top = text_y + LINE;
            match (shape, &hearts_text) {
                (Some(Some((n, rows))), _) => {
                    for row in 0..rows {
                        let count = (n - row * 10).min(10);
                        // Icon i from the row's reading start, so a mirrored row fills from the right.
                        let x = |i: usize| flip(text_x + i as f32 * gui::ICON, gui::ICON + 1.0);
                        let value = gui::halves(health) - 20 * row as i32;
                        let y = top + row as f32 * (gui::ICON + 2.0);
                        paint.ops.extend(gui::icon_row(gui::HEARTS, value, count, x, y));
                    }
                }
                (_, Some(t)) => {
                    let heart = [flip(text_x, gui::ICON + 1.0), top, gui::ICON + 1.0, gui::ICON + 1.0];
                    paint.ops.push(gui::sprite(gui::HEARTS[0], heart, gui::PLAIN));
                    // The numbers one character at a time from the left: "18 / 20" keeps its
                    // order in Arabic (it read "20 / 18": seen in the game).
                    let tw = draw.text_width(t);
                    let mut x = flip(text_x + gui::ICON + 3.0, tw);
                    for ch in t.chars().map(String::from) {
                        paint.text(&ch, [x, top], Role::Bad.colour(), true);
                        x += draw.text_width(&ch);
                    }
                }
                _ => {}
            }
        }

        let items_y = PAD + content_h + 3.0;
        // Trades: one row each, cells from the left (from the right in a right-to-left language).
        let trades_y = PAD + content_h + items_room + 3.0;
        let trade_cell = |row: usize, slot: usize, arrow_slot: usize| {
            let x = PAD + slot as f32 * TRADE + 1.0 + if slot > arrow_slot { ARROW - TRADE } else { 0.0 };
            let width = if slot == arrow_slot { ARROW } else { ICON };
            [flip(x, width), trades_y + row as f32 * CELL + 1.0]
        };
        let mut icons: Vec<([f32; 2], ItemKey, i32)> = Vec::new();
        let arrow = trade_arrow(rtl);
        let arrow_w = draw.text_width(arrow);
        for (row, t) in self.trades.iter().enumerate() {
            let (costs, arrow_slot, result_slot) = trade_cells(t.costs.len());
            for (slot, (key, count)) in costs.zip(&t.costs) {
                icons.push((trade_cell(row, slot, arrow_slot), *key, *count));
            }
            let [ax, ay] = trade_cell(row, arrow_slot, arrow_slot);
            let colour = if t.out { Role::Bad } else { Role::Info }.colour();
            paint.text(arrow, [ax + (ARROW - arrow_w) / 2.0, ay + 4.0], colour, true);
            icons.push((trade_cell(row, result_slot, arrow_slot), t.result.0, t.result.1));
        }
        if let Some(progress) = self.bar {
            let bar_y = items_y + items_room + trades_room;
            let bar_w = w - 2.0 * PAD;
            paint.fill([PAD, bar_y, bar_w, BAR], BAR_BACK);
            let fill_w = (bar_w * progress).round();
            paint.fill([flip(PAD, fill_w), bar_y, fill_w, BAR], BAR_FILL);
        }
        paint.finish(draw);

        // Icons: box pixels → screen pixels by hand.
        let on_screen = |[bx, by]: [f32; 2]| [origin[0] + bx * scale, origin[1] + by * scale];
        if let Some(icon) = self.icon {
            let icon_y = PAD + ((content_h - ICON) / 2.0).round();
            draw.item(icon, on_screen([flip(PAD, ICON), icon_y]), ICON * scale);
        }
        let cell = |i: usize| {
            let cx = PAD + (i % ITEMS_PER_ROW) as f32 * CELL + 1.0;
            let cy = items_y + (i / ITEMS_PER_ROW) as f32 * CELL + 1.0;
            [flip(cx, ICON), cy]
        };
        let icons: Vec<([f32; 2], ItemKey, i32)> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, (key, count))| (cell(i), *key, *count))
            .chain(icons)
            .collect();
        for (at, key, _) in &icons {
            draw.item(*key, on_screen(*at), ICON * scale);
        }
        // Counts over the icons, bottom-right as vanilla's.
        if icons.iter().any(|(_, _, count)| *count > 1) {
            let mut counts = Painter::new(origin, scale);
            for (at, _, count) in &icons {
                if *count > 1 {
                    let [cx, cy] = *at;
                    let label = count_text(*count);
                    let lw = draw.text_width(&label);
                    counts.text(&label, [cx + ICON + 1.0 - lw, cy + 9.0], 0xFFFF_FFFF, true);
                }
            }
            counts.finish(draw);
        }
    }
}

/// One `gui_paint` buffer drawn in box pixels: it opens with a pose that moves the box to
/// `origin` (screen pixels) and scales it, and closes the pose at the end.
struct Painter {
    ops: Vec<GuiDraw>,
}

impl Painter {
    fn new(origin: [f32; 2], scale: f32) -> Self {
        Self {
            ops: vec![GuiDraw::Push(vec![
                PoseOp::Translate(origin[0], origin[1]),
                PoseOp::Scale(scale, scale),
            ])],
        }
    }
    /// `[x, y, w, h]` → the op's sorted corners.
    fn corners([x, y, w, h]: [f32; 4]) -> [i32; 4] {
        let r = |v: f32| v.round() as i32;
        [r(x), r(y), r(x + w), r(y + h)]
    }
    fn fill(&mut self, rect: [f32; 4], color: u32) {
        let [x0, y0, x1, y1] = Self::corners(rect);
        self.ops.push(GuiDraw::Fill { x0, y0, x1, y1, color });
    }
    fn text(&mut self, text: &str, [x, y]: [f32; 2], color: u32, shadow: bool) {
        self.ops.push(GuiDraw::Text {
            text: Text::literal(text),
            x: x.round() as i32,
            y: y.round() as i32,
            color,
            shadow,
        });
    }
    fn finish(mut self, draw: &mut dyn DrawContext) {
        self.ops.push(GuiDraw::Pop);
        // A refusal (text too deep) would only drop this frame's tooltip.
        let _ = draw.gui_paint(&self.ops);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trade_row_reads_costs_arrow_result() {
        assert_eq!(trade_cells(1), (0..1, 1, 2));
        assert_eq!(trade_cells(2), (0..2, 2, 3));
        assert_eq!(trade_arrow(false), "→");
        assert_eq!(trade_arrow(true), "←");
    }

    #[test]
    fn the_box_says_only_news() {
        // Plain terrain: a name alone is no box.
        assert!(!worth(1, 0, 0, false, false));
        assert!(worth(2, 0, 0, false, false));
        assert!(worth(1, 0, 0, false, true), "while mining");
        assert!(worth(1, 0, 0, true, false), "a mob's hearts");
        assert!(!mod_line("minecraft"));
        assert!(mod_line("create"));
    }

    #[test]
    fn the_tool_warning_follows_the_tool_really_used() {
        assert!(!wrong_tool(false, true, false), "looking is not mining: Hands may still swap");
        assert!(wrong_tool(true, true, false), "mining stone by hand");
        assert!(!wrong_tool(true, true, true), "the pickaxe Hands brought");
        assert!(!wrong_tool(true, false, false), "dirt needs no tool");
    }

    #[test]
    fn trades_are_capped_in_their_order() {
        assert_eq!(crate::payloads::capped(1..=10), vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(crate::payloads::capped(vec![7, 8]), vec![7, 8]);
    }

    #[test]
    fn counts_shorten_past_a_thousand() {
        assert_eq!(count_text(64), "64");
        assert_eq!(count_text(1234), "1.2k");
        assert_eq!(count_text(2000), "2k");
    }
}
