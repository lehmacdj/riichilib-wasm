use wasm_bindgen::prelude::*;

use riichi::algo::point::Point;
use riichi::algo::shanten;
use riichi::algo::structure::{ViewStyle, analyze_hand_styled, shape_stats};
use riichi::hand::hand;
use riichi::state::{ActionCandidate, PlayerState};

use serde::Serialize;

/// Exact self-draw EV and nested probability geometry for every discard.
/// JSON uses the versioned libriichi::algo::discard_ev request/report schema.
#[wasm_bindgen(js_name = "analyzeDiscardEv")]
pub fn wasm_analyze_discard_ev(request_json: &str) -> Result<String, JsError> {
    riichi::algo::discard_ev::analyze_json(request_json)
        .map_err(|e| JsError::new(&format!("{e:#}")))
}

/// Initialize lookup tables and set up the panic hook for
/// better error messages.
#[wasm_bindgen]
pub fn init() {
    console_error_panic_hook::set_once();
    shanten::ensure_init();
    riichi::algo::agari::ensure_init();
}

/// Analyze a hand and return a recursive `TileGroup` structure.
/// Pass `refined = true` to cluster interpretations that agree
/// on sub-shape boundaries, factoring shared blocks out and
/// nesting disagreements as sub-groups (greedy tie-breaking);
/// omit it or pass `false` for one flat view per interpretation.
#[wasm_bindgen(js_name = "analyzeHand")]
pub fn wasm_analyze_hand(
    hand_str: &str,
    mg: u8,
    pg: u8,
    refined: Option<bool>,
) -> Result<JsValue, JsError> {
    let tiles = hand(hand_str).map_err(|e| JsError::new(&e.to_string()))?;
    let style = if refined.unwrap_or(false) {
        ViewStyle::Refined
    } else {
        ViewStyle::Flat
    };
    let root = analyze_hand_styled(&tiles, mg, pg, style);
    serde_wasm_bindgen::to_value(&root).map_err(|e| JsError::new(&e.to_string()))
}

/// Acceptance metrics for a shape toward a (mentsu, pair) goal:
/// distance (tiles needed), acceptance tiles (draws that reduce
/// the distance) and improvement tiles (draws that widen the
/// acceptance), each with live-copy weighted counts.
#[wasm_bindgen(js_name = "shapeStats")]
pub fn wasm_shape_stats(hand_str: &str, mg: u8, pg: u8) -> Result<JsValue, JsError> {
    let tiles = hand(hand_str).map_err(|e| JsError::new(&e.to_string()))?;
    let stats = shape_stats(&tiles, &[(mg, pg)]);
    serde_wasm_bindgen::to_value(&stats).map_err(|e| JsError::new(&e.to_string()))
}

/// Calculate shanten from a tenhou-format hand string
/// (e.g. "123m456p789s1234z"). `len_div3` is the number of
/// complete sets expected (typically 4 for a 13-tile hand).
#[wasm_bindgen(js_name = "calcShanten")]
pub fn calc_shanten(hand_str: &str, len_div3: u8) -> Result<i8, JsError> {
    let tiles = hand(hand_str).map_err(|e| JsError::new(&e.to_string()))?;
    Ok(shanten::calc_all(&tiles, len_div3))
}

/// Calculate shanten from a 34-element tile count array.
/// `len_div3` is the number of complete sets expected.
#[wasm_bindgen(js_name = "calcShantenRaw")]
pub fn calc_shanten_raw(tiles: &[u8], len_div3: u8) -> Result<i8, JsError> {
    let tiles: [u8; 34] = tiles
        .try_into()
        .map_err(|_| JsError::new("tiles must be 34 elements"))?;
    Ok(shanten::calc_all(&tiles, len_div3))
}

/// Calculate point values for a given fu/han combination.
/// Returns a JS object with `ron`, `tsumo_ko`, `tsumo_oya`.
#[wasm_bindgen(js_name = "calcPoint")]
pub fn calc_point(is_oya: bool, fu: u8, han: u8) -> Result<JsValue, JsError> {
    let pt = Point::calc(is_oya, fu, han);
    let obj = PointResult {
        ron: pt.ron,
        tsumo_ko: pt.tsumo_ko,
        tsumo_oya: pt.tsumo_oya,
    };
    serde_wasm_bindgen::to_value(&obj).map_err(|e| JsError::new(&e.to_string()))
}

#[derive(Serialize)]
struct PointResult {
    ron: i32,
    tsumo_ko: i32,
    tsumo_oya: i32,
}

/// WASM wrapper around `riichi::state::PlayerState`.
#[wasm_bindgen(js_name = "PlayerState")]
pub struct WasmPlayerState {
    inner: PlayerState,
}

#[derive(Serialize)]
struct ActionCandidateJs {
    can_discard: bool,
    can_chi_low: bool,
    can_chi_mid: bool,
    can_chi_high: bool,
    can_pon: bool,
    can_daiminkan: bool,
    can_kakan: bool,
    can_ankan: bool,
    can_riichi: bool,
    can_tsumo_agari: bool,
    can_ron_agari: bool,
    can_ryukyoku: bool,
    can_chi: bool,
    can_kan: bool,
    can_agari: bool,
    can_pass: bool,
    can_act: bool,
    target_actor: u8,
}

impl From<ActionCandidate> for ActionCandidateJs {
    fn from(c: ActionCandidate) -> Self {
        Self {
            can_discard: c.can_discard,
            can_chi_low: c.can_chi_low,
            can_chi_mid: c.can_chi_mid,
            can_chi_high: c.can_chi_high,
            can_pon: c.can_pon,
            can_daiminkan: c.can_daiminkan,
            can_kakan: c.can_kakan,
            can_ankan: c.can_ankan,
            can_riichi: c.can_riichi,
            can_tsumo_agari: c.can_tsumo_agari,
            can_ron_agari: c.can_ron_agari,
            can_ryukyoku: c.can_ryukyoku,
            can_chi: c.can_chi(),
            can_kan: c.can_kan(),
            can_agari: c.can_agari(),
            can_pass: c.can_pass(),
            can_act: c.can_act(),
            target_actor: c.target_actor,
        }
    }
}

#[derive(Serialize)]
struct RequiredTileJs {
    tile: String,
    count: u8,
}

#[derive(Serialize)]
struct CandidateJs {
    tile: String,
    tenpai_probs: Vec<f32>,
    win_probs: Vec<f32>,
    exp_values: Vec<f32>,
    required_tiles: Vec<RequiredTileJs>,
    num_required_tiles: u8,
    shanten_down: bool,
}

#[wasm_bindgen(js_class = "PlayerState")]
impl WasmPlayerState {
    /// Create a new player state for the given seat (0..3).
    #[wasm_bindgen(constructor)]
    pub fn new(player_id: u8) -> Self {
        Self {
            inner: PlayerState::new(player_id),
        }
    }

    /// Feed an mjai JSON event. Returns an ActionCandidate
    /// object describing legal actions.
    pub fn update(&mut self, mjai_json: &str) -> Result<JsValue, JsError> {
        let cans = self
            .inner
            .update_json(mjai_json)
            .map_err(|e| JsError::new(&e.to_string()))?;
        let js: ActionCandidateJs = cans.into();
        serde_wasm_bindgen::to_value(&js).map_err(|e| JsError::new(&e.to_string()))
    }

    /// Validate that a reaction event is legal given current
    /// state. Throws on invalid reaction.
    #[wasm_bindgen(js_name = "validateReaction")]
    pub fn validate_reaction(&self, mjai_json: &str) -> Result<(), JsError> {
        self.inner
            .validate_reaction_json(mjai_json)
            .map_err(|e| JsError::new(&e.to_string()))
    }

    /// Get the player's seat id.
    #[wasm_bindgen(getter, js_name = "playerId")]
    pub fn player_id(&self) -> u8 {
        self.inner.player_id()
    }

    /// Get the current shanten number.
    #[wasm_bindgen(getter)]
    pub fn shanten(&self) -> i8 {
        self.inner.shanten()
    }

    /// Get the 34-element tile count array for the hand.
    #[wasm_bindgen(getter)]
    pub fn tehai(&self) -> Vec<u8> {
        self.inner.tehai().to_vec()
    }

    /// Get a 34-element boolean array of tiles the player is
    /// waiting on.
    #[wasm_bindgen(getter)]
    pub fn waits(&self) -> Vec<u8> {
        self.inner.waits().iter().map(|&b| b as u8).collect()
    }

    /// Whether the player is in furiten.
    #[wasm_bindgen(getter, js_name = "atFuriten")]
    pub fn at_furiten(&self) -> bool {
        self.inner.at_furiten()
    }

    /// Current turn number.
    #[wasm_bindgen(getter, js_name = "atTurn")]
    pub fn at_turn(&self) -> u8 {
        self.inner.at_turn()
    }

    /// A human-readable summary of the current state.
    #[wasm_bindgen(js_name = "briefInfo")]
    pub fn brief_info(&self) -> String {
        self.inner.brief_info()
    }

    /// Compute single-player EV tables. Returns an array of
    /// candidate objects.
    #[wasm_bindgen(js_name = "singlePlayerTables")]
    pub fn single_player_tables(&self) -> Result<JsValue, JsError> {
        let tables = self
            .inner
            .single_player_tables()
            .map_err(|e| JsError::new(&e.to_string()))?;
        let js_candidates: Vec<CandidateJs> = tables
            .max_ev_table
            .into_iter()
            .map(|c| CandidateJs {
                tile: c.tile.to_string(),
                tenpai_probs: c.tenpai_probs.to_vec(),
                win_probs: c.win_probs.to_vec(),
                exp_values: c.exp_values.to_vec(),
                required_tiles: c
                    .required_tiles
                    .iter()
                    .map(|r| RequiredTileJs {
                        tile: r.tile.to_string(),
                        count: r.count,
                    })
                    .collect(),
                num_required_tiles: c.num_required_tiles,
                shanten_down: c.shanten_down,
            })
            .collect();
        serde_wasm_bindgen::to_value(&js_candidates).map_err(|e| JsError::new(&e.to_string()))
    }

    /// Get a 34-element boolean array (as u8) of tiles that
    /// can be discarded.
    #[wasm_bindgen(js_name = "discardCandidates")]
    pub fn discard_candidates(&self) -> Vec<u8> {
        self.inner
            .discard_candidates()
            .iter()
            .map(|&b| b as u8)
            .collect()
    }
}
