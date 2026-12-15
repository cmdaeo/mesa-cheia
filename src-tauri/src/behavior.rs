use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pairing {
    Level,
    Random,
    Mexicano,
    Americano,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawOrder {
    Shuffle,
    Arrival,
    Pots,
    Seeded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Behavior {
    pub pairing: Pairing,
    pub repeat_partners: bool,
    pub repeat_opponents: bool,
    pub rematch_cooldown: u32, // 0 = avoid forever (when repeat_opponents = false), >0 = wait N rounds
    pub bye_grants_win: bool,
    pub late_registration: bool,
    pub revert_any_round: bool,
    pub draw_order: DrawOrder,
}

impl Behavior {
    pub fn default_for(mode: &str) -> Self {
        Self {
            pairing: Pairing::Level,
            repeat_partners: false,
            repeat_opponents: false,
            rematch_cooldown: 0,
            bye_grants_win: true,
            late_registration: true,
            revert_any_round: false,
            draw_order: if mode == "random_once" { DrawOrder::Shuffle } else { DrawOrder::Arrival },
        }
    }

    pub fn from_json(v: &serde_json::Value, mode: &str) -> Self {
        let d = Self::default_for(mode);
        let repeat_opponents = v.get("repeat_opponents").and_then(|x| x.as_bool()).unwrap_or(d.repeat_opponents);
        let cooldown = v.get("rematch_cooldown").and_then(|x| x.as_u64()).unwrap_or(d.rematch_cooldown as u64) as u32;

        Self {
            pairing: v.get("pairing").and_then(|x| x.as_str()).and_then(pairing_of).unwrap_or(d.pairing),
            repeat_partners: v.get("repeat_partners").and_then(|x| x.as_bool()).unwrap_or(d.repeat_partners),
            repeat_opponents,
            rematch_cooldown: cooldown,
            bye_grants_win: v.get("bye_grants_win").and_then(|x| x.as_bool()).unwrap_or(d.bye_grants_win),
            late_registration: v.get("late_registration").and_then(|x| x.as_bool()).unwrap_or(d.late_registration),
            revert_any_round: v.get("revert_any_round").and_then(|x| x.as_bool()).unwrap_or(d.revert_any_round),
            draw_order: v.get("draw_order").and_then(|x| x.as_str()).and_then(draw_of).unwrap_or(d.draw_order),
        }
    }

    pub fn apply_json(&mut self, v: &serde_json::Value) {
        if let Some(x) = v.get("pairing").and_then(|x| x.as_str()).and_then(pairing_of) { self.pairing = x; }
        if let Some(x) = v.get("repeat_partners").and_then(|x| x.as_bool()) { self.repeat_partners = x; }
        if let Some(x) = v.get("repeat_opponents").and_then(|x| x.as_bool()) { self.repeat_opponents = x; }
        if let Some(x) = v.get("rematch_cooldown").and_then(|x| x.as_u64()) { self.rematch_cooldown = x as u32; }
        if let Some(x) = v.get("bye_grants_win").and_then(|x| x.as_bool()) { self.bye_grants_win = x; }
        if let Some(x) = v.get("late_registration").and_then(|x| x.as_bool()) { self.late_registration = x; }
        if let Some(x) = v.get("revert_any_round").and_then(|x| x.as_bool()) { self.revert_any_round = x; }
        if let Some(x) = v.get("draw_order").and_then(|x| x.as_str()).and_then(draw_of) { self.draw_order = x; }
    }

    pub fn write_json(&self, map: &mut serde_json::Map<String, serde_json::Value>) {
        map.insert("pairing".into(), serde_json::json!(self.pairing));
        map.insert("repeat_partners".into(), serde_json::json!(self.repeat_partners));
        map.insert("repeat_opponents".into(), serde_json::json!(self.repeat_opponents));
        map.insert("rematch_cooldown".into(), serde_json::json!(self.rematch_cooldown));
        map.insert("bye_grants_win".into(), serde_json::json!(self.bye_grants_win));
        map.insert("late_registration".into(), serde_json::json!(self.late_registration));
        map.insert("revert_any_round".into(), serde_json::json!(self.revert_any_round));
        map.insert("draw_order".into(), serde_json::json!(self.draw_order));
    }

    /// `None` = avoid rematches forever; `Some(n)` = wait `n` rounds before repeating opponents.
    pub fn effective_cooldown(&self) -> Option<u32> {
        if self.rematch_cooldown > 0 {
            Some(self.rematch_cooldown)
        } else if self.repeat_opponents {
            Some(0)
        } else {
            None
        }
    }
}

pub fn pairing_of(s: &str) -> Option<Pairing> {
    match s {
        "level" => Some(Pairing::Level),
        "random" => Some(Pairing::Random),
        "mexicano" => Some(Pairing::Mexicano),
        "americano" => Some(Pairing::Americano),
        _ => None,
    }
}

pub fn draw_of(s: &str) -> Option<DrawOrder> {
    match s {
        "shuffle" => Some(DrawOrder::Shuffle),
        "arrival" => Some(DrawOrder::Arrival),
        "pots" => Some(DrawOrder::Pots),
        "seeded" => Some(DrawOrder::Seeded),
        _ => None,
    }
}
