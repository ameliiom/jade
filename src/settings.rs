//! The mod's options, shown in Options > Mods > Jade for Horizon > Config (Horizon builds the
//! screen from these specs), and the lines' colours.
use crate::kit::setting::{Number, Toggle};
use mod_api::{ClientHost, SettingSpec};

/// A line toggle: setting key, on by default.
pub const MOD_NAME: Toggle = Toggle::on("show_mod_name");
pub const HEALTH: Toggle = Toggle::on("show_health");
pub const GROWTH: Toggle = Toggle::on("show_growth");
pub const MINING: Toggle = Toggle::on("show_mining");
pub const HARVEST: Toggle = Toggle::on("show_harvest");
pub const BLOCK_STATES: Toggle = Toggle::on("show_block_states");
pub const WORK: Toggle = Toggle::on("show_work");
pub const CONTAINERS: Toggle = Toggle::on("show_containers");
pub const ANIMALS: Toggle = Toggle::on("show_animals");
pub const MOUNTS: Toggle = Toggle::on("show_mounts");
pub const OWNER: Toggle = Toggle::on("show_owner");
pub const VILLAGERS: Toggle = Toggle::on("show_villagers");
pub const TRADES: Toggle = Toggle::on("show_trades");
pub const EFFECTS: Toggle = Toggle::on("show_effects");

const TOGGLES: &[Toggle] = &[
    MOD_NAME,
    HEALTH,
    GROWTH,
    MINING,
    HARVEST,
    BLOCK_STATES,
    WORK,
    CONTAINERS,
    ANIMALS,
    MOUNTS,
    OWNER,
    VILLAGERS,
    TRADES,
    EFFECTS,
];

const POSITION: &str = "position";
const SCALE: Number = Number { key: "scale", min: 0.5, max: 2.0, step: 0.1, default: 1.0 };

pub fn specs() -> Vec<SettingSpec> {
    let mut specs = vec![
        SettingSpec::choice(
            POSITION,
            "jade.config.position",
            ["top_center", "top_left", "top_right"]
                .map(|p| format!("jade.config.position.{p}")),
            0,
        ),
        SCALE.spec(crate::MOD_ID),
    ];
    specs.extend(TOGGLES.iter().map(|t| t.spec(crate::MOD_ID)));
    specs
}

/// Whether a line toggle is on (on when the setting can't be read).
pub fn on(host: &dyn ClientHost, key: Toggle) -> bool {
    key.read_client(host)
}

pub fn scale(host: &dyn ClientHost) -> f32 {
    SCALE.read_client(host) as f32
}

/// Where the box goes along the top of the screen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Center,
    Left,
    Right,
}

pub fn position(host: &dyn ClientHost) -> Position {
    match host.setting_choice(POSITION) {
        Some(1) => Position::Left,
        Some(2) => Position::Right,
        _ => Position::Center,
    }
}

/// What a line is, which picks its colour: the game's tooltip colours (white title, grey details,
/// green and red for good and bad, blue for a mod's name).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Title,
    Info,
    Good,
    Bad,
    Love,
    Mod,
}

impl Role {
    pub fn colour(self) -> u32 {
        match self {
            Role::Title => 0xFFFF_FFFF,
            Role::Info => 0xFFAA_AAAA,
            Role::Good => 0xFF55_FF55,
            Role::Bad => 0xFFFF_5555,
            Role::Love => 0xFFFF_77CC,
            Role::Mod => 0xFF55_55FF,
        }
    }
}
