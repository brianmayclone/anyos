//! The puzzles and the solving steps of Sudoku.
#[path = "../apps/sudoku/src/logic.rs"]
mod logic;
#[path = "../apps/sudoku/src/puzzle.rs"]
mod puzzle;
#[path = "../apps/sudoku/src/game.rs"]
mod game;

use game::{Act, Game, Hint};
use logic::*;
use puzzle::*;

/// A second, plain way to count solutions, so that the search does not check itself.
fn count(grid: &mut Grid, from: usize, left: &mut usize) {
    let Some(cell) = (from..CELLS).find(|c| grid[*c] == 0) else {
        *left -= 1;
        return;
    };
    for digit in 1..=9 {
        if *left > 0 && !(0..CELLS).any(|c| sees(cell, c) && grid[c] == digit) {
            grid[cell] = digit;
            count(grid, cell + 1, left);
            grid[cell] = 0;
        }
    }
}

fn grid(text: &str) -> Grid {
    let digits: Vec<u8> = text.bytes().map(|b| if b == b'.' { 0 } else { b - b'0' }).collect();
    digits.try_into().unwrap()
}

#[test]
fn units_are_right() {
    for n in 0..27 {
        let cells = unit(n);
        for a in cells {
            assert_eq!([row(a), 9 + column(a), 18 + block(a)].contains(&n), true);
            assert_eq!(cells.iter().filter(|b| sees(a, **b)).count(), 8);
        }
    }
    assert!((0..CELLS).all(|a| (0..CELLS).filter(|b| sees(a, *b)).count() == 20));
}

#[test]
fn every_puzzle_has_one_solution_and_the_steps_of_its_level() {
    for level in LEVELS {
        let (from, to) = level.ways();
        let (start, mut longest, mut given) = (std::time::Instant::now(), 0, 0);
        for seed in 0..60 {
            let one = std::time::Instant::now();
            let (puzzle, full) = make(level, &mut Random(seed * 77), || false).unwrap();
            longest = longest.max(one.elapsed().as_millis());
            let mut left = 2;
            count(&mut puzzle.clone(), 0, &mut left);
            assert_eq!(left, 1, "{level:?} {seed}: not exactly one solution");
            assert_eq!(solution(&puzzle), Some(full));
            assert!(full.iter().all(|d| (1..=9).contains(d)) && !conflicts(&full).contains(&true));
            assert!(puzzle.iter().zip(&full).all(|(p, f)| *p == 0 || p == f));
            let way = hardest(&puzzle, Way::Swordfish).unwrap();
            assert!(way >= from && way <= to, "{level:?}: {way:?}");
            given += puzzle.iter().filter(|d| **d != 0).count();
        }
        println!("{level:?}: {:?} each, longest {longest} ms, {} given", start.elapsed() / 60, given / 60);
    }
}

#[test]
fn no_step_contradicts_the_solution() {
    let mut ways = std::collections::BTreeMap::new();
    for seed in 0..150 {
        let (puzzle, full) = make(LEVELS[seed as usize % 4], &mut Random(seed + 5000), || false).unwrap();
        let (mut now, mut open) = (puzzle, marks(&puzzle));
        while let Some(step) = next_step(&open, Way::Swordfish) {
            if let Some((cell, digit)) = step.place {
                assert_eq!(full[cell], digit, "{step:?}");
            }
            for (cell, gone) in &step.remove {
                assert_eq!(gone >> full[*cell] & 1, 0, "{step:?}");
                assert_eq!(open[*cell] & gone, *gone);
            }
            *ways.entry(format!("{:?}", step.way)).or_insert(0) += 1;
            apply(&mut now, &mut open, &step);
        }
        assert_eq!(now, full);
    }
    println!("{ways:?}");
}

#[test]
fn known_grids() {
    let known = grid("53..7....6..195....98....6.8...6...34..8.3..17...2...6.6....28....419..5....8..79");
    assert_eq!(solution(&known), Some(grid("534678912672195348198342567859761423426853791713924856961537284287419635345286179")));
    assert!(hardest(&known, Way::Swordfish).is_some());
    assert_eq!(solution(&[0; CELLS]), None);
    let mut twice = known;
    twice[2] = 5;
    assert_eq!(solution(&twice), None);
    assert_eq!(conflicts(&twice).iter().filter(|c| **c).count(), 2);
}

#[test]
fn making_a_puzzle_can_be_stopped() {
    assert!(make(Level::Expert, &mut Random(1), || true).is_none());
}

#[test]
fn hints_alone_solve_every_puzzle() {
    for seed in 0..40 {
        let (puzzle, _) = make(LEVELS[seed as usize % 4], &mut Random(seed + 900), || false).unwrap();
        let mut game = Game::new(puzzle).unwrap();
        for _ in 0..400 {
            match game.hint() {
                Some(Hint::Step(step)) => {
                    if let Some((cell, digit)) = step.place {
                        assert!(game.act(Act::Digit { cell: cell as u8, digit, tidy: true }));
                    }
                }
                Some(Hint::Wrong(cell)) => panic!("{cell} is right"),
                None => break,
            }
        }
        assert!(game.solved());
    }
}

#[test]
fn a_mistake_is_the_first_hint() {
    let (puzzle, full) = make(Level::Easy, &mut Random(3), || false).unwrap();
    let mut game = Game::new(puzzle).unwrap();
    let cell = puzzle.iter().position(|d| *d == 0).unwrap();
    game.act(Act::Digit { cell: cell as u8, digit: full[cell] % 9 + 1, tidy: false });
    assert!(matches!(game.hint(), Some(Hint::Wrong(c)) if c == cell));
}

#[test]
fn acts_can_be_taken_back_and_saved() {
    for seed in 0..40u64 {
        let (puzzle, _) = make(LEVELS[seed as usize % 4], &mut Random(seed), || false).unwrap();
        let mut game = Game::new(puzzle).unwrap();
        let first = *game.position();
        let mut random = seed as u32;
        for _ in 0..300 {
            random = random.wrapping_mul(1103515245).wrapping_add(12345);
            let (cell, digit) = ((random >> 16) as u8 % 81, (random >> 24) as u8 % 9 + 1);
            game.act(match random >> 12 & 7 {
                0 | 1 => Act::Digit { cell, digit, tidy: random >> 11 & 1 == 0 },
                2 => Act::Clear { cell },
                3 if random >> 9 & 7 == 0 => Act::AllNotes,
                _ => Act::Note { cell, digit },
            });
            assert!((0..81).all(|c| puzzle[c] == 0 || game.position().grid[c] == puzzle[c]));
        }
        for _ in 0..5 {
            game.undo();
        }
        let again = Game::load(&game.save()).unwrap();
        assert!(again.position() == game.position() && again.can_redo() && again.act_count() == game.act_count());
        let last = *game.position();
        assert!(game.undo() && game.redo() && *game.position() == last);
        game.restart();
        assert!(*game.position() == first && game.act_count() == 0);
        // Starting again can be taken back as well.
        for _ in 0..again.act_count() {
            assert!(game.redo());
        }
        assert!(*game.position() == last);
    }
}

#[test]
fn broken_files_are_refused() {
    let (puzzle, _) = make(Level::Easy, &mut Random(8), || false).unwrap();
    let good = Game::new(puzzle).unwrap().save();
    assert!(Game::load(&good).is_some());
    let given = puzzle.iter().position(|d| *d != 0).unwrap();
    for text in ["", ";;", &good[1..], &good.replace(";0;", ";1;"), &format!("{good}1819"), &format!("{good}9000"),
                 &format!("{good}{}", 1000 + given * 10 + 1 + puzzle[given] as usize % 9), &"0".repeat(81), &format!("{};0;", "0".repeat(81))] {
        assert!(Game::load(text).is_none(), "{text}");
    }
}
