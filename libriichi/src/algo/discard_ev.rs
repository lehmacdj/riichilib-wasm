//! Exact finite-horizon self-draw analysis. Decisions precede unknown draws;
//! overlapping shape readings never serve as probability events.

use super::agari::{Agari, AgariCalculator};
use super::shanten;
use crate::hand::hand_with_aka;
use crate::tile::Tile;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

pub const MAX_HORIZON: usize = 6;
/// Largest search budget a request may ask for.
pub const MAX_WORK: usize = 10_000_000;
/// Largest display budget per discard a request may ask for.
pub const MAX_NODES: usize = 4096;
type Counts = [u8; 37];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    pub hand: String,
    /// Other known tiles, excluding the hand and indicators below.
    pub visible: String,
    pub dora_indicators: String,
    /// Optional exact unseen pool, already excluding all known tiles.
    pub pool: Option<String>,
    pub seat: String,
    pub round: String,
    pub red_fives: [u8; 3],
    pub horizon: u8,
    pub max_work: usize,
    /// Display budget per discard. Does not change analysis or policy.
    pub max_nodes: usize,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            hand: String::new(),
            visible: String::new(),
            dora_indicators: String::new(),
            pool: None,
            seat: "S".into(),
            round: "E".into(),
            red_fives: [1; 3],
            horizon: 2,
            max_work: 2_000_000,
            max_nodes: 512,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub schema_version: u8,
    pub model: String,
    pub request: Request,
    pub unseen_tiles: u16,
    /// What the hand pays as a tsumo as it stands, when it is
    /// already complete: the best over which of its tiles was
    /// drawn last. Absent for a hand that is not a win.
    pub tsumo_points: Option<f64>,
    pub work: usize,
    pub cached_states: usize,
    pub best_win_probability: f64,
    pub scales: Vec<ValueScale>,
    pub candidates: Vec<Candidate>,
    pub assumptions: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ValueScale {
    pub name: String,
    pub reference_points: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub discard: String,
    pub discard_id: u8,
    pub shanten: i8,
    pub ukeire: u16,
    pub improving_tiles: Vec<LiveTile>,
    pub win_probability: f64,
    pub no_win_probability: f64,
    pub ev: f64,
    pub mean_win_points: f64,
    pub mean_win_draw: Option<f64>,
    pub cumulative_win_probability: Vec<f64>,
    pub grouped_nodes: usize,
    pub nodes: Vec<Branch>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LiveTile {
    pub tile: String,
    pub copies: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Developing,
    Win,
    NoWin,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Branch {
    pub id: usize,
    pub depth: u8,
    pub draw: Option<String>,
    pub discard: Option<String>,
    pub status: Status,
    /// Probability of reaching this state, including unsuccessful futures.
    pub path_probability: f64,
    /// Unconditional winning mass within this branch (the winning width).
    pub winning_mass: f64,
    pub ev_contribution: f64,
    pub mean_win_points: f64,
    /// Start of this interval in the candidate's absolute winning mass.
    pub x: f64,
    pub children: Vec<usize>,
    pub grouped: bool,
}

#[derive(Clone, Copy, Default, Debug)]
struct Stats {
    win: f64,
    ev: f64,
    /// Probability of first accepted win on each subsequent draw.
    timing: [f64; MAX_HORIZON],
    max_points: f64,
}

impl Stats {
    fn terminal(points: f64) -> Self {
        Self {
            win: 1.,
            ev: points,
            max_points: points,
            ..Self::default()
        }
    }

    fn mean_points(self) -> f64 {
        if self.win > 0. {
            self.ev / self.win
        } else {
            0.
        }
    }

    fn time_mass(self) -> f64 {
        self.timing
            .iter()
            .enumerate()
            .map(|(i, p)| (i + 1) as f64 * p)
            .sum()
    }

    fn better_than(self, other: Self) -> bool {
        self.ev
            .total_cmp(&other.ev)
            .then_with(|| self.win.total_cmp(&other.win))
            .then_with(|| other.time_mass().total_cmp(&self.time_mass()))
            .is_gt()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct State {
    hand: Counts,
    pool: Counts,
    remaining: u8,
}

#[derive(Clone, Copy)]
struct Choice {
    stats: Stats,
    discard: Option<usize>,
}

struct Engine {
    seat: u8,
    round: u8,
    dora: [u8; 34],
    budget: usize,
    work: usize,
    cache: HashMap<State, Stats>,
}

pub fn tile_name(id: usize) -> String {
    if id >= 34 {
        format!("0{}", ["m", "p", "s"][id - 34])
    } else {
        format!("{}{}", id % 9 + 1, ["m", "p", "s", "z"][id / 9])
    }
}

fn plain(tiles: &Counts) -> [u8; 34] {
    let mut result = [0; 34];
    result.copy_from_slice(&tiles[..34]);
    for (suit, five) in [4, 13, 22].into_iter().enumerate() {
        result[five] += tiles[34 + suit];
    }
    result
}

fn count(tiles: &Counts) -> u16 {
    tiles.iter().map(|&n| u16::from(n)).sum()
}

fn wind(text: &str) -> Result<u8> {
    let tiles = hand_with_aka(text).context("wind must be E, S, W, N or 1z-4z")?;
    ensure!(
        count(&tiles) == 1,
        "wind must contain exactly one wind tile"
    );
    let id = tiles.iter().position(|&n| n == 1).unwrap();
    ensure!((27..31).contains(&id), "seat and round must be wind tiles");
    Ok(id as u8)
}

/// Copies of one tile the request already accounts for, or an
/// error naming where they all are when that is more than exist.
fn known_copies(
    id: usize,
    hand: &Counts,
    visible: &Counts,
    indicators: &Counts,
    stock: &Counts,
) -> Result<u8> {
    let sources = [
        ("hand", hand[id]),
        ("visible", visible[id]),
        ("dora_indicators", indicators[id]),
    ];
    let known: u16 = sources.iter().map(|&(_, n)| u16::from(n)).sum();
    if known <= u16::from(stock[id]) {
        return Ok(known as u8);
    }
    let held: Vec<String> = sources
        .iter()
        .filter(|&&(_, n)| n > 0)
        .map(|(source, n)| format!("{source} {n}"))
        .collect();
    let total = if held.len() > 1 {
        format!(" = {known}")
    } else {
        String::new()
    };
    let (name, limit) = if id >= 34 {
        (
            format!("{} (red 5{})", tile_name(id), ["m", "p", "s"][id - 34]),
            format!("the red-five inventory (red_fives) has {}", stock[id]),
        )
    } else if stock[id] < 4 {
        (
            tile_name(id),
            format!(
                "only {} plain {} exist beside {} red",
                stock[id],
                tile_name(id),
                4 - stock[id]
            ),
        )
    } else {
        (tile_name(id), "only 4 exist".to_owned())
    };
    bail!("too many {name}: {}{total}, but {limit}", held.join(" + "))
}

fn prepare(request: &Request) -> Result<(Counts, Counts, Engine)> {
    ensure!(
        (1..=MAX_HORIZON as u8).contains(&request.horizon),
        "horizon must be between 1 and {MAX_HORIZON} own draws"
    );
    ensure!(
        (1..=MAX_WORK).contains(&request.max_work),
        "max_work must be between 1 and {MAX_WORK}"
    );
    ensure!(
        (1..=MAX_NODES).contains(&request.max_nodes),
        "max_nodes must be between 1 and {MAX_NODES} per discard"
    );
    ensure!(
        request.red_fives.iter().all(|&n| n <= 4),
        "each suit can have at most four red fives"
    );
    let hand = hand_with_aka(&request.hand).context("invalid hand")?;
    ensure!(
        count(&hand) == 14,
        "discard analysis needs a closed 14-tile hand, one that has just drawn; got {} tiles",
        count(&hand)
    );
    let visible = hand_with_aka(&request.visible).context("invalid visible tiles")?;
    let indicators = hand_with_aka(&request.dora_indicators).context("invalid dora_indicators")?;
    ensure!(
        count(&indicators) <= 5,
        "at most five dora indicators are allowed"
    );
    let mut stock = [4; 37];
    for (suit, five) in [4, 13, 22].into_iter().enumerate() {
        stock[five] -= request.red_fives[suit];
        stock[34 + suit] = request.red_fives[suit];
    }
    let mut available = [0; 37];
    for id in 0..37 {
        let known = known_copies(id, &hand, &visible, &indicators, &stock)?;
        available[id] = stock[id] - known;
    }
    let pool = if let Some(text) = &request.pool {
        let pool = hand_with_aka(text).context("invalid pool")?;
        for id in 0..37 {
            ensure!(
                pool[id] <= available[id],
                "pool has {} {} but only {} remain unseen beside the hand, visible \
                 tiles and dora_indicators",
                pool[id],
                tile_name(id),
                available[id]
            );
        }
        pool
    } else {
        available
    };
    ensure!(
        count(&pool) >= u16::from(request.horizon),
        "pool holds {} tile{}, fewer than the {} draws horizon asks for",
        count(&pool),
        if count(&pool) == 1 { "" } else { "s" },
        request.horizon
    );
    let mut dora = [0; 34];
    for (id, n) in indicators.into_iter().enumerate() {
        dora[Tile::try_from(id).unwrap().next().as_usize()] += n;
    }
    Ok((
        hand,
        pool,
        Engine {
            seat: wind(&request.seat)?,
            round: wind(&request.round)?,
            dora,
            budget: request.max_work,
            work: 0,
            cache: HashMap::new(),
        },
    ))
}

impl Engine {
    fn score(&self, hand: &Counts, winning: usize) -> Option<f64> {
        let tehai = plain(hand);
        if shanten::calc_all(&tehai, 4) != -1 {
            return None;
        }
        let calculator = AgariCalculator {
            tehai: &tehai,
            is_menzen: true,
            chis: &[],
            pons: &[],
            minkans: &[],
            ankans: &[],
            bakaze: self.round,
            jikaze: self.seat,
            winning_tile: Tile::try_from(winning).unwrap().deaka().as_u8(),
            is_ron: false,
        };
        let doras: u8 = tehai.iter().zip(self.dora).map(|(n, d)| n * d).sum::<u8>()
            + hand[34..].iter().sum::<u8>();
        // Closed tsumo supplies a yaku even when there is no other yaku.
        let agari: Agari = calculator.agari(1, doras)?;
        let dealer = self.seat == 27;
        Some(f64::from(agari.point(dealer).tsumo_total(dealer)))
    }

    fn solve(&mut self, state: State) -> Result<Stats> {
        self.work += 1;
        if self.work > self.budget {
            let advice = if self.budget < MAX_WORK {
                format!("lower horizon or raise max_work (at most {MAX_WORK})")
            } else {
                "lower horizon; max_work is already at its cap".to_owned()
            };
            bail!(
                "exact search exceeded max_work={}; {advice}. No partial discard \
                 ranking was returned",
                self.budget
            );
        }
        if state.remaining == 0
            || shanten::calc_all(&plain(&state.hand), 4) >= state.remaining as i8
        {
            return Ok(Stats::default());
        }
        if let Some(&stats) = self.cache.get(&state) {
            return Ok(stats);
        }
        ensure!(
            self.cache.len() < 150_000,
            "exact search reached its memory limit; lower horizon"
        );
        let total = f64::from(count(&state.pool));
        let mut result = Stats::default();
        for id in 0..37 {
            let copies = state.pool[id];
            if copies == 0 {
                continue;
            }
            let mut next = state;
            next.pool[id] -= 1;
            next.hand[id] += 1;
            next.remaining -= 1;
            let choice = self.choose(next, id)?;
            let p = f64::from(copies) / total;
            result.win += p * choice.stats.win;
            result.ev += p * choice.stats.ev;
            result.max_points = result.max_points.max(choice.stats.max_points);
            if choice.discard.is_none() {
                result.timing[0] += p;
            } else {
                for draw in 1..MAX_HORIZON {
                    result.timing[draw] += p * choice.stats.timing[draw - 1];
                }
            }
        }
        self.cache.insert(state, result);
        Ok(result)
    }

    fn choose(&mut self, state: State, winning: usize) -> Result<Choice> {
        let score = self.score(&state.hand, winning);
        let mut best = Choice {
            stats: score.map_or_else(Stats::default, Stats::terminal),
            discard: score.is_none().then_some(0),
        };
        // At the horizon no continuation can produce points.
        if state.remaining == 0 {
            best.discard = score
                .is_none()
                .then_some(state.hand.iter().position(|&n| n > 0).unwrap());
            return Ok(best);
        }
        let mut first = score.is_none();
        for discard in 0..37 {
            if state.hand[discard] == 0 {
                continue;
            }
            let mut next = state;
            next.hand[discard] -= 1;
            let stats = self.solve(next)?;
            if first || stats.better_than(best.stats) {
                first = false;
                best = Choice {
                    stats,
                    discard: Some(discard),
                };
            }
        }
        Ok(best)
    }
}

fn branch(id: usize, depth: u8, p: f64, stats: Stats, status: Status) -> Branch {
    Branch {
        id,
        depth,
        draw: None,
        discard: None,
        status,
        path_probability: p,
        winning_mass: p * stats.win,
        ev_contribution: p * stats.ev,
        mean_win_points: stats.mean_points(),
        x: 0.,
        children: vec![],
        grouped: false,
    }
}

fn tree(engine: &mut Engine, state: State, stats: Stats, limit: usize) -> Result<Vec<Branch>> {
    let mut nodes = vec![branch(
        0,
        0,
        1.,
        stats,
        if stats.win > 0. {
            Status::Developing
        } else {
            Status::NoWin
        },
    )];
    let mut queue = VecDeque::from([(0, state)]);
    while let Some((parent, state)) = queue.pop_front() {
        if nodes[parent].status != Status::Developing {
            continue;
        }
        let child_count = state.pool.iter().filter(|&&n| n > 0).count();
        if nodes.len() + child_count > limit {
            nodes[parent].grouped = true;
            continue;
        }
        let total = f64::from(count(&state.pool));
        let mut children = vec![];
        for draw in 0..37 {
            if state.pool[draw] == 0 {
                continue;
            }
            let p = nodes[parent].path_probability * f64::from(state.pool[draw]) / total;
            let mut next = state;
            next.pool[draw] -= 1;
            next.hand[draw] += 1;
            next.remaining -= 1;
            let choice = engine.choose(next, draw)?;
            let status = if choice.discard.is_none() {
                Status::Win
            } else if choice.stats.win == 0. {
                Status::NoWin
            } else {
                Status::Developing
            };
            let mut child = branch(0, nodes[parent].depth + 1, p, choice.stats, status);
            child.draw = Some(tile_name(draw));
            child.discard = choice.discard.map(tile_name);
            if let Some(discard) = choice.discard {
                next.hand[discard] -= 1;
            }
            children.push((child, next));
        }
        children.sort_by(|(a, _), (b, _)| {
            b.winning_mass
                .total_cmp(&a.winning_mass)
                .then_with(|| b.path_probability.total_cmp(&a.path_probability))
        });
        let mut x = nodes[parent].x;
        for (mut child, next) in children {
            child.id = nodes.len();
            child.x = x;
            x += child.winning_mass;
            nodes[parent].children.push(child.id);
            queue.push_back((child.id, next));
            nodes.push(child);
        }
    }
    Ok(nodes)
}

/// Analyze all unique physical discards. A failed budget yields an error,
/// never partial values. Display limits only collapse exact subtrees.
pub fn analyze(request: &Request) -> Result<Report> {
    let (hand, pool, mut engine) = prepare(request)?;
    let mut candidates = vec![];
    let mut roots = vec![];
    let mut max_points: f64 = 0.;
    for discard in 0..37 {
        if hand[discard] == 0 {
            continue;
        }
        let mut kept = hand;
        kept[discard] -= 1;
        let state = State {
            hand: kept,
            pool,
            remaining: request.horizon,
        };
        let stats = engine.solve(state)?;
        let base = shanten::calc_all(&plain(&kept), 4);
        let mut improving_tiles = vec![];
        for draw in 0..37 {
            if pool[draw] == 0 {
                continue;
            }
            let mut next = kept;
            next[draw] += 1;
            if shanten::calc_all(&plain(&next), 4) < base {
                improving_tiles.push(LiveTile {
                    tile: tile_name(draw),
                    copies: pool[draw],
                });
            }
        }
        let mut cumulative = 0.;
        let cumulative_win_probability = stats.timing[..request.horizon as usize]
            .iter()
            .map(|p| {
                cumulative += p;
                cumulative
            })
            .collect();
        max_points = max_points.max(stats.max_points);
        candidates.push(Candidate {
            discard: tile_name(discard),
            discard_id: discard as u8,
            shanten: base,
            ukeire: improving_tiles.iter().map(|t| u16::from(t.copies)).sum(),
            improving_tiles,
            win_probability: stats.win,
            no_win_probability: (1. - stats.win).max(0.),
            ev: stats.ev,
            mean_win_points: stats.mean_points(),
            mean_win_draw: (stats.win > 0.).then(|| stats.time_mass() / stats.win),
            cumulative_win_probability,
            grouped_nodes: 0,
            nodes: vec![],
        });
        roots.push((state, stats));
    }
    let search_work = engine.work;
    // Extraction replays cached decisions. Give it a separate budget so the
    // display cap cannot silently affect which candidate can be analyzed.
    engine.work = 0;
    engine.budget = MAX_WORK;
    for (candidate, (state, stats)) in candidates.iter_mut().zip(roots) {
        candidate.nodes = tree(&mut engine, state, stats, request.max_nodes)?;
        candidate.grouped_nodes = candidate.nodes.iter().filter(|n| n.grouped).count();
    }
    // Where the horizon cannot tell discards apart, the shape
    // still can: nearer first, then wider.
    candidates.sort_by(|a, b| {
        b.ev.total_cmp(&a.ev)
            .then_with(|| b.win_probability.total_cmp(&a.win_probability))
            .then_with(|| a.shanten.cmp(&b.shanten))
            .then_with(|| b.ukeire.cmp(&a.ukeire))
            .then_with(|| a.discard_id.cmp(&b.discard_id))
    });
    let tsumo_points = (0..37)
        .filter(|&id| hand[id] > 0)
        .filter_map(|id| engine.score(&hand, id))
        .reduce(f64::max);
    let best_win_probability = candidates
        .iter()
        .map(|c| c.win_probability)
        .fold(0., f64::max);
    let multiplier = if engine.seat == 27 { 1.5 } else { 1. };
    Ok(Report {
        schema_version: 1,
        model: "exact_closed_self_draw".into(),
        request: request.clone(),
        unseen_tiles: count(&pool),
        tsumo_points,
        work: search_work,
        cached_states: engine.cache.len(),
        best_win_probability,
        scales: vec![
            ValueScale {
                name: "mangan".into(),
                reference_points: 8000. * multiplier,
            },
            ValueScale {
                name: "yakuman".into(),
                reference_points: 32000. * multiplier,
            },
            ValueScale {
                name: "automatic".into(),
                reference_points: max_points.max(1000.),
            },
        ],
        candidates,
        assumptions: vec![
            "Closed self-draw only; no opponents, calls, ron, or deal-in risk.".into(),
            "No riichi, honba, deposits, ura-dora, or situational bonus yaku.".into(),
            "Uniform unseen pool without replacement; discards stay out of the pool.".into(),
            "Adaptive maximum expected tsumo receipts; legal wins may be accepted or declined."
                .into(),
            "Exact within the horizon; no-win means zero receipts, not a points loss.".into(),
        ],
    })
}

/// JSON seam shared by CLI, worker, and external consumers.
pub fn analyze_json(input: &str) -> Result<String> {
    let request: Request = serde_json::from_str(input).context("invalid analysis request")?;
    serde_json::to_string(&analyze(&request)?).context("could not encode analysis report")
}

#[cfg(test)]
mod tests;
