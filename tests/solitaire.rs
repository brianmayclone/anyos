//! The rules and the solver of Solitaire.
#[path = "../apps/solitaire/src/game.rs"]
mod game;
#[path = "../apps/solitaire/src/solver.rs"]
mod solver;

use game::*;

/// Every card is somewhere exactly once.
fn complete(table: &Table) -> bool {
    let mut seen = vec![false; CARDS];
    let columns = (0..COLUMNS).flat_map(|n| table.column(n).iter().copied());
    let home = (0..4u8).flat_map(|s| (0..table.home[s as usize]).map(move |r| s * 13 + r));
    let cards: Vec<Card> = columns.chain(home).chain(table.waste().iter().copied()).chain(table.stock().iter().copied()).collect();
    cards.len() == CARDS && cards.iter().all(|c| !std::mem::replace(&mut seen[*c as usize], true))
}

fn all_moves() -> Vec<Move> {
    let piles: Vec<Pile> = [Pile::Stock, Pile::Waste].into_iter().chain((0..4).map(Pile::Foundation)).chain((0..7).map(Pile::Column)).collect();
    piles.iter().flat_map(|from| piles.iter().flat_map(move |to| (0..=20).map(move |count| Move::new(*from, *to, count)))).collect()
}

#[test]
fn a_deal_has_every_card_and_the_usual_shape() {
    for seed in 0..200 {
        let table = Table::deal(&shuffled(seed), 1);
        assert!(complete(&table));
        for n in 0..COLUMNS {
            assert_eq!((table.column(n).len(), table.hidden(n)), (n + 1, n));
        }
        assert_eq!((table.stock().len(), table.waste().len()), (24, 0));
    }
    assert_ne!(shuffled(1), shuffled(2));
}

#[test]
fn random_play_keeps_the_cards_and_can_be_taken_back_and_saved() {
    let moves = all_moves();
    for seed in 0..60u64 {
        let mut game = Game::new(shuffled(seed), if seed % 2 == 0 { 1 } else { 3 });
        let first = *game.table();
        let mut random = seed as usize;
        for _ in 0..400 {
            let allowed: Vec<Move> = moves.iter().copied().filter(|m| game.table().allows(*m)).collect();
            random = random.wrapping_mul(1103515245).wrapping_add(12345);
            let Some(m) = allowed.get((random >> 16) % allowed.len().max(1)) else { break };
            assert!(game.play(*m));
            assert!(complete(game.table()), "{m:?}");
            assert_eq!(Move::from_code(m.code()), Some(*m));
        }
        for _ in 0..7 {
            game.undo();
        }
        let again = Game::load(&game.save()).unwrap();
        assert!(again.table() == game.table());
        assert_eq!((again.points(), again.move_count(), again.can_redo()), (game.points(), game.move_count(), true));
        let last = *game.table();
        assert!(game.undo() && game.redo() && *game.table() == last);
        game.restart();
        assert!(*game.table() == first);
        assert_eq!((game.points(), game.move_count()), (0, 0));
        // Starting again can be taken back as well.
        for _ in 0..again.move_count() {
            assert!(game.redo());
        }
        assert!(*game.table() == last && game.points() == again.points());
    }
}

#[test]
fn broken_files_are_refused() {
    let good = Game::new(shuffled(5), 3).save();
    assert!(Game::load(&good).is_some());
    for text in ["", ";;;", "1,2,3;1;0;", "x;1;0;", &good.replace(";3;", ";2;"), &good.replace(";3;0;", ";3;9;"),
                 &format!("{good}4294967295"), &format!("{good}12021"), &good.replacen(',', ",,", 1)] {
        assert!(Game::load(text).is_none(), "{text}");
    }
}

#[test]
fn hints_are_allowed_and_never_run_in_circles() {
    for seed in 0..300 {
        for draw in [1, 3] {
            let mut game = Game::new(shuffled(seed), draw);
            for turn in 0.. {
                assert!(turn < 1500, "seed {seed}");
                let Some(m) = game.table().hint() else { break };
                assert!(game.play(m), "{m:?}");
            }
        }
    }
}

#[test]
fn the_solver_wins_by_the_rules() {
    for draw in [1, 3] {
        let (mut won, start) = (0, std::time::Instant::now());
        for seed in 0..200 {
            let mut game = Game::new(shuffled(seed), draw);
            let Some(way) = solver::solve(game.table(), solver::EFFORT, || false) else { continue };
            for m in way {
                assert!(game.play(m), "seed {seed}: {m:?}");
            }
            assert!(game.table().won());
            won += 1;
        }
        println!("draw {draw}: {won} of 200 won, {:?} each", start.elapsed() / 200);
        assert!(won >= 60);
    }
}

#[test]
fn a_game_without_hidden_cards_is_finished() {
    let (mut finished, mut stuck) = (0, 0);
    for seed in 0..200 {
        for draw in [1, 3] {
            let mut game = Game::new(shuffled(seed), draw);
            while let Some(m) = game.table().hint().filter(|_| !game.table().open()) {
                game.play(m);
            }
            if game.table().open() {
                let found = solver::solve(game.table(), solver::EFFORT, || false).is_some();
                // Three cards at a time can hide the needed one for good.
                assert!(found || draw == 3, "seed {seed}");
                finished += found as u32;
                stuck += !found as u32;
            }
        }
    }
    println!("{finished} finished, {stuck} stuck");
    assert!(finished > 20 * stuck);
}
