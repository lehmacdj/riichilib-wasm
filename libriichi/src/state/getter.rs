use super::{ActionCandidate, PlayerState};
use crate::tile::Tile;

impl PlayerState {
    #[inline]
    #[must_use]
    pub const fn player_id(&self) -> u8 {
        self.player_id
    }
    #[inline]
    #[must_use]
    pub const fn kyoku(&self) -> u8 {
        self.kyoku
    }
    #[inline]
    #[must_use]
    pub const fn honba(&self) -> u8 {
        self.honba
    }
    #[inline]
    #[must_use]
    pub const fn kyotaku(&self) -> u8 {
        self.kyotaku
    }
    #[inline]
    #[must_use]
    pub const fn is_oya(&self) -> bool {
        self.oya == 0
    }

    #[inline]
    #[must_use]
    pub const fn tehai(&self) -> [u8; 34] {
        self.tehai
    }
    #[inline]
    #[must_use]
    pub const fn akas_in_hand(&self) -> [bool; 3] {
        self.akas_in_hand
    }

    #[inline]
    #[must_use]
    pub fn chis(&self) -> &[u8] {
        &self.chis
    }
    #[inline]
    #[must_use]
    pub fn pons(&self) -> &[u8] {
        &self.pons
    }
    #[inline]
    #[must_use]
    pub fn minkans(&self) -> &[u8] {
        &self.minkans
    }
    #[inline]
    #[must_use]
    pub fn ankans(&self) -> &[u8] {
        &self.ankans
    }

    #[inline]
    #[must_use]
    pub const fn at_turn(&self) -> u8 {
        self.at_turn
    }
    #[inline]
    #[must_use]
    pub const fn shanten(&self) -> i8 {
        self.shanten
    }
    #[inline]
    #[must_use]
    pub const fn waits(&self) -> [bool; 34] {
        self.waits
    }

    #[inline]
    #[must_use]
    pub const fn last_self_tsumo(&self) -> Option<Tile> {
        self.last_self_tsumo
    }
    #[inline]
    #[must_use]
    pub const fn last_kawa_tile(&self) -> Option<Tile> {
        self.last_kawa_tile
    }

    #[inline]
    #[must_use]
    pub fn ankan_candidates(&self) -> &[Tile] {
        &self.ankan_candidates
    }
    #[inline]
    #[must_use]
    pub fn kakan_candidates(&self) -> &[Tile] {
        &self.kakan_candidates
    }

    #[inline]
    #[must_use]
    pub const fn last_cans(&self) -> ActionCandidate {
        self.last_cans
    }

    #[inline]
    #[must_use]
    pub const fn can_w_riichi(&self) -> bool {
        self.can_w_riichi
    }
    #[inline]
    #[must_use]
    pub const fn self_riichi_declared(&self) -> bool {
        self.riichi_declared[0]
    }
    #[inline]
    #[must_use]
    pub const fn self_riichi_accepted(&self) -> bool {
        self.riichi_accepted[0]
    }

    #[inline]
    #[must_use]
    pub const fn at_furiten(&self) -> bool {
        self.at_furiten
    }
}

#[cfg(feature = "pymod")]
#[pyo3::prelude::pymethods]
impl PlayerState {
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_player_id(&self) -> u8 {
        self.player_id()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_kyoku(&self) -> u8 {
        self.kyoku()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_honba(&self) -> u8 {
        self.honba()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_kyotaku(&self) -> u8 {
        self.kyotaku()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_is_oya(&self) -> bool {
        self.is_oya()
    }

    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_tehai(&self) -> [u8; 34] {
        self.tehai()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_akas_in_hand(&self) -> [bool; 3] {
        self.akas_in_hand()
    }

    #[getter]
    #[inline]
    #[must_use]
    pub fn py_chis(&self) -> Vec<u8> {
        self.chis.to_vec()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub fn py_pons(&self) -> Vec<u8> {
        self.pons.to_vec()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub fn py_minkans(&self) -> Vec<u8> {
        self.minkans.to_vec()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub fn py_ankans(&self) -> Vec<u8> {
        self.ankans.to_vec()
    }

    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_at_turn(&self) -> u8 {
        self.at_turn()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_shanten(&self) -> i8 {
        self.shanten()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_waits(&self) -> [bool; 34] {
        self.waits()
    }

    #[inline]
    #[pyo3(name = "last_self_tsumo")]
    fn last_self_tsumo_py(&self) -> Option<String> {
        self.last_self_tsumo.map(|t| t.to_string())
    }
    #[inline]
    #[pyo3(name = "last_kawa_tile")]
    fn last_kawa_tile_py(&self) -> Option<String> {
        self.last_kawa_tile.map(|t| t.to_string())
    }

    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_last_cans(&self) -> ActionCandidate {
        self.last_cans()
    }

    #[inline]
    #[pyo3(name = "ankan_candidates")]
    fn ankan_candidates_py(&self) -> Vec<String> {
        self.ankan_candidates
            .iter()
            .map(|t| t.to_string())
            .collect()
    }
    #[inline]
    #[pyo3(name = "kakan_candidates")]
    fn kakan_candidates_py(&self) -> Vec<String> {
        self.kakan_candidates
            .iter()
            .map(|t| t.to_string())
            .collect()
    }

    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_can_w_riichi(&self) -> bool {
        self.can_w_riichi()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_self_riichi_declared(&self) -> bool {
        self.self_riichi_declared()
    }
    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_self_riichi_accepted(&self) -> bool {
        self.self_riichi_accepted()
    }

    #[getter]
    #[inline]
    #[must_use]
    pub const fn py_at_furiten(&self) -> bool {
        self.at_furiten()
    }
}
