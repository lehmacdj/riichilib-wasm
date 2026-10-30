//! The facts every mode reads, as flags: the turn, the winds, the
//! dora, and the tiles out of the wall. They become one
//! [`Situation`], checked once, whatever the analysis.
use crate::flag_names;
use riichi::algo::situation::{Fields, Situation, TooMany, count};
use riichi::algo::structure::draws_left;
use riichi::hand::{hand, hand_with_aka};

#[derive(clap::Args, Debug, Clone)]
#[command(next_help_heading = "Situation (every mode)")]
pub struct Facts {
    /// Current turn (1-18). Plans are ordered by how likely they
    /// are to complete in the draws you have left (18 - turn),
    /// so the turn decides whether a slow but wide shape has
    /// time to pay off: early, a lone tile two draws from a
    /// mentsu can outrank a narrow taatsu one draw away; late,
    /// it cannot. --fractal searches no further than the draws
    /// left
    #[arg(long, default_value_t = 6, value_parser = clap::value_parser!(u8).range(1..=18))]
    pub turn: u8,

    /// Dora indicators, as tiles (e.g. --dora 3m5p). They are out
    /// of the wall in every mode. Without them the analysis is
    /// simply dora-blind: every plan is valued as if it held none
    #[arg(long, value_parser = parse_indicators)]
    pub dora: Option<Indicators>,

    /// Seat wind (E/S/W/N). East is the dealer, paid as the
    /// dealer under --value and --fractal. Without it the wind
    /// yaku are simply not candidates: the analysis is blind to
    /// them rather than guessing which wind scores, and the hand
    /// is not the dealer's. Under --fractal an unknown wind is
    /// nobody's: no yakuhai, no pair fu
    #[arg(long, value_parser = parse_wind)]
    pub seat: Option<u8>,

    /// Round wind (E/S/W/N), as --seat
    #[arg(long, value_parser = parse_wind)]
    pub round: Option<u8>,

    /// Other known tiles, excluding the hand and the dora
    /// indicators: discards, calls, anything shown. They are out
    /// of the wall in every mode
    #[arg(long)]
    pub visible: Option<String>,

    /// The exact unseen pool, already excluding all known tiles:
    /// the wall every mode draws from, in place of the tiles
    /// that are left
    #[arg(long)]
    pub pool: Option<String>,

    /// Use four ordinary fives per suit instead of three
    /// ordinary and one red. Outside --fractal it only decides
    /// how many plain fives the tiles given may hold: the plan
    /// tree and --value read a red five as a five, and price only
    /// the reds the hand holds
    #[arg(long)]
    pub no_red_fives: bool,
}

impl Facts {
    /// Red fives in play, per suit.
    pub const fn red_fives(&self) -> [u8; 3] {
        if self.no_red_fives { [0; 3] } else { [1; 3] }
    }

    /// The facts as text, the form [`Situation`]s are parsed from,
    /// for `hand` (already parsed as tiles).
    pub fn fields<'a>(&'a self, hand: &'a str) -> Fields<'a> {
        Fields {
            hand,
            visible: self.visible.as_deref().unwrap_or_default(),
            dora_indicators: self.dora.as_ref().map_or("", |d| d.text.as_str()),
            pool: self.pool.as_deref(),
            seat: self.seat.map(wind_name),
            round: self.round.map(wind_name),
            red_fives: self.red_fives(),
            draws_left: Some(draws_left(self.turn)),
        }
    }

    /// The situation of `hand` (already parsed as tiles), checked,
    /// with any refusal in flag terms.
    pub fn situation(&self, hand: &str) -> Result<Situation, String> {
        if self.no_red_fives && hand_with_aka(hand).is_ok_and(|t| t[34..].iter().any(|&n| n > 0)) {
            return Err(
                "the hand holds a red five (0m/0p/0s) but --no-red-fives says there \
                 are none: write it as a plain 5 or drop --no-red-fives"
                    .to_owned(),
            );
        }
        let fields = self.fields(hand);
        fields.parse().map_err(|e| {
            let Some(t) = e.downcast_ref::<TooMany>() else {
                return flag_names(&format!("{e:#}"));
            };
            let suit = ["m", "p", "s"][t.tile % 34 / 9];
            let limit = if t.tile < 34 {
                t.limit.clone()
            } else if self.no_red_fives {
                "--no-red-fives says there are none".to_owned()
            } else {
                // The command line plays one red five per suit.
                format!("only 1 red 5{suit} is in play")
            };
            // Four plain fives, none of them written red, with a red
            // one in play: the usual slip is the red five written as
            // a plain one, and writing it red makes the tiles legal.
            let reds = |text: &str| hand_with_aka(text).map_or(0, |c| c[34 + t.tile / 9]);
            let hint = if [4, 13, 22].contains(&t.tile)
                && !self.no_red_fives
                && t.known == 4
                && reds(fields.hand) + reds(fields.visible) + reds(fields.dora_indicators) == 0
            {
                format!("; write the red one as 0{suit}, or pass --no-red-fives")
            } else {
                String::new()
            };
            flag_names(&format!(
                "too many {}: {}, but {limit}{hint}",
                t.name, t.sources
            ))
        })
    }

    /// The facts a header names, in order: the winds and the dora.
    pub fn context(&self) -> Vec<String> {
        let mut parts = Vec::new();
        for (name, wind) in [("seat", self.seat), ("round", self.round)] {
            if let Some(wind) = wind {
                parts.push(format!("{name} {}", wind_letter(wind)));
            }
        }
        if let Some(dora) = &self.dora {
            parts.push(format!("dora {}", dora.text));
        }
        parts
    }

    /// The winds a header says it ignored, when it was not told
    /// them.
    pub fn blind_winds(&self) -> String {
        let blind: Vec<&str> = [("seat", self.seat), ("round", self.round)]
            .into_iter()
            .filter_map(|(name, wind)| wind.is_none().then_some(name))
            .collect();
        if blind.is_empty() {
            return String::new();
        }
        format!(
            "  [no --{} given: {} wind{} ignored]",
            blind.join("/--"),
            blind.join(" and "),
            if blind.len() > 1 { "s" } else { "" }
        )
    }

    /// What a header says when no dora were given.
    pub fn blind_dora(&self) -> &'static str {
        if self.dora.is_none() {
            "  [no dora given: priced without dora]"
        } else {
            ""
        }
    }

    /// The tiles known to be out of the wall beside the hand and
    /// the indicators, as every header names them: the visible
    /// tiles, and the pool given in place of the wall.
    pub fn seen(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if let Some(visible) = self.visible.as_deref().filter(|t| !t.is_empty()) {
            parts.push(format!("visible {visible}"));
        }
        match self.pool.as_deref() {
            Some("") => parts.push("an empty pool".to_owned()),
            Some(pool) => parts.push(format!("pool {pool}")),
            None => {}
        }
        parts
    }

    /// The wall, as the tree and value headers name it, when
    /// anything beside the hand is known to be out of it.
    pub fn wall(&self, situation: &Situation) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(dora) = &self.dora {
            parts.push(format!("dora {}", dora.text));
        }
        parts.extend(self.seen());
        (!parts.is_empty()).then(|| {
            format!(
                "{} unseen ({})",
                count(situation.unseen()),
                parts.join(", ")
            )
        })
    }

    /// Why a situation has no draws to make: the turn's, or an
    /// empty pool's.
    pub fn no_draws(&self, situation: &Situation) -> &'static str {
        if situation.draws_left() == 0 {
            "no draws left"
        } else {
            "the pool is empty"
        }
    }
}

/// A wind (a tile id) by its tile name, `1z`.
fn wind_name(wind: u8) -> &'static str {
    ["1z", "2z", "3z", "4z"][usize::from(wind - 27)]
}

/// A wind (a tile id) as the letter a player says.
fn wind_letter(wind: u8) -> &'static str {
    match wind {
        27 => "E",
        28 => "S",
        29 => "W",
        _ => "N",
    }
}

/// `--seat` and `--round`: one wind, as its tile id.
fn parse_wind(text: &str) -> Result<u8, String> {
    const EXPECTED: &str = "expected one wind: E, S, W, N or 1z-4z";
    let counts = hand(text).map_err(|e| format!("{EXPECTED} ({e})"))?;
    match (27..31).find(|&t| counts[t] > 0) {
        Some(t) if counts.iter().sum::<u8>() == 1 => Ok(t as u8),
        _ => Err(EXPECTED.to_owned()),
    }
}

/// `--dora`: the indicators as written, which parse as tiles. How
/// many there may be is the situation's to check.
#[derive(Debug, Clone)]
pub struct Indicators {
    pub text: String,
}

fn parse_indicators(text: &str) -> Result<Indicators, String> {
    hand(text).map_err(|e| format!("expected tiles, e.g. 3m5p ({e})"))?;
    Ok(Indicators {
        text: text.to_owned(),
    })
}
