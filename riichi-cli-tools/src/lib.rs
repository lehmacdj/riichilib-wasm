pub mod discard_ev;

/// A whole hand's distance in the standard riichi terms: shanten
/// is the tiles still needed minus one, so one tile away is
/// tenpai and none is complete. Only hand-level distances read
/// this way; a share's `:N` stays a tile count, because shares
/// add up to the hand's distance and shanten numbers do not.
pub fn format_shanten(tiles_away: u16) -> String {
    match tiles_away {
        0 => "complete".to_owned(),
        1 => "tenpai".to_owned(),
        n => format!("{}-shanten", n - 1),
    }
}
