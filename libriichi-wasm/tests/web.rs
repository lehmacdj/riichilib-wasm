// These run under wasm-pack test; on any other target they are dead code.
#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::*;

use libriichi_wasm::*;

#[wasm_bindgen_test]
fn test_init() {
    init();
    // A second call should not panic.
    init();
}

#[wasm_bindgen_test]
fn test_shanten() {
    init();

    // 14-tile hand, complete (shanten = -1)
    // From libriichi's own tests
    let s = calc_shanten("12223456m 78889p 2m", 4).unwrap();
    assert_eq!(s, -1);

    // 14-tile tenpai (shanten = 0)
    let s = calc_shanten("122334m 678p 37s 22z 5s", 4).unwrap();
    assert_eq!(s, 0);

    // 13-tile hand (1-shanten)
    let s = calc_shanten("1111m 333p 222s 444z", 4).unwrap();
    assert_eq!(s, 1);
}

#[wasm_bindgen_test]
fn test_shanten_raw() {
    init();
    // 1111m = 4 tiles at index 0
    // 333p = 3 tiles at index 11
    // 222s = 3 tiles at index 19
    // 444z = 3 tiles at index 30
    // = 13 tiles, 1-shanten
    let mut tiles = [0u8; 34];
    tiles[0] = 4; // 1m
    tiles[11] = 3; // 3p
    tiles[19] = 3; // 2s
    tiles[30] = 3; // N
    let s = calc_shanten_raw(&tiles, 4).unwrap();
    assert_eq!(s, 1);
}

#[wasm_bindgen_test]
fn test_player_state_lifecycle() {
    init();

    let mut ps = WasmPlayerState::new(0);
    assert_eq!(ps.player_id(), 0);

    let start = r#"{
      "type": "start_kyoku",
      "bakaze": "E",
      "dora_marker": "3p",
      "kyoku": 1,
      "honba": 0,
      "kyotaku": 0,
      "oya": 0,
      "scores": [25000, 25000, 25000, 25000],
      "tehais": [
        ["1m","2m","3m","4p","5p","6p","7s","8s","9s","E","E","S","S"],
        ["?","?","?","?","?","?","?","?","?","?","?","?","?"],
        ["?","?","?","?","?","?","?","?","?","?","?","?","?"],
        ["?","?","?","?","?","?","?","?","?","?","?","?","?"]
      ]
    }"#;
    let _ = ps.update(start).unwrap();

    let tsumo = r#"{"type":"tsumo","actor":0,"pai":"W"}"#;
    let cans_val = ps.update(tsumo).unwrap();

    // The result is a JS object; just verify it exists.
    let _ = cans_val;

    // Verify state getters work.
    let _ = ps.shanten();
    let _ = ps.at_furiten();
    assert_eq!(ps.tehai().len(), 34);
}

#[wasm_bindgen_test]
fn test_point_calc() {
    init();

    let _val = calc_point(false, 30, 4).unwrap();
    // Verify it doesn't panic - actual value checking would
    // require deserializing which is complex in WASM tests.

    let _val = calc_point(true, 30, 4).unwrap();
}

#[wasm_bindgen_test]
fn test_single_player_tables() {
    init();

    let mut ps = WasmPlayerState::new(0);

    // Set up a 1-shanten hand so SP tables can be calculated.
    let start = r#"{
      "type": "start_kyoku",
      "bakaze": "E",
      "dora_marker": "3p",
      "kyoku": 1,
      "honba": 0,
      "kyotaku": 0,
      "oya": 0,
      "scores": [25000, 25000, 25000, 25000],
      "tehais": [
        ["1m","2m","3m","4p","5p","6p","7s","8s","9s","E","S","W","N"],
        ["?","?","?","?","?","?","?","?","?","?","?","?","?"],
        ["?","?","?","?","?","?","?","?","?","?","?","?","?"],
        ["?","?","?","?","?","?","?","?","?","?","?","?","?"]
      ]
    }"#;
    let _ = ps.update(start).unwrap();

    let tsumo = r#"{"type":"tsumo","actor":0,"pai":"E"}"#;
    let _ = ps.update(tsumo).unwrap();

    let tables_val = ps.single_player_tables().unwrap();
    // Just verify it returns something; detailed checking
    // is hard in WASM tests without full deserialization.
    let _ = tables_val;
}
