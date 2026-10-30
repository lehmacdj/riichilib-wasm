pub mod discard_ev;
pub mod situation;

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

/// libriichi names a situation's request fields, which is what a
/// JSON caller sends; a CLI user typed flags, so say those
/// instead.
pub fn flag_names(message: &str) -> String {
    const FLAGS: [(&str, &str); 5] = [
        ("max_work", "--max-work"),
        ("horizon", "--horizon"),
        ("dora_indicators", "--dora"),
        ("visible", "--visible"),
        ("pool", "--pool"),
    ];
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let mut out = String::new();
    let mut rest = message;
    while let Some(start) = rest.find(|c: char| word(c)) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c: char| !word(c)).unwrap_or(rest.len());
        let token = &rest[..end];
        out.push_str(
            FLAGS
                .iter()
                .find(|(field, _)| *field == token)
                .map_or(token, |(_, flag)| flag),
        );
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_errors_name_flags_not_fields() {
        assert_eq!(
            flag_names("exceeded max_work=5; lower horizon, dora_indicators 2"),
            "exceeded --max-work=5; lower --horizon, --dora 2"
        );
        assert_eq!(flag_names("unseen visible_tiles"), "unseen visible_tiles");
    }
}
