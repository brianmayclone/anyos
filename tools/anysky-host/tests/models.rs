//! Service buildings must fit the ground reserved for them.
use libanysky::rules::Kind;
use libanysky::view::{buildings, shape::{Detail, FLOATS}};

#[test]
fn service_buildings_have_visible_models_on_their_lots() {
    for kind in [Kind::RepairShop, Kind::Observatory, Kind::Printworks, Kind::ReadingBox, Kind::Grabber, Kind::Crusher, Kind::Composter, Kind::TipperShed, Kind::BeamPump, Kind::WasteYard, Kind::WastePlant, Kind::Council, Kind::Fusion, Kind::School, Kind::Playground, Kind::Kindergarten] {
        let model = buildings::model(kind, 1, 0, Detail::BEST);
        let [w, d] = kind.spec().size;
        let mut height = 0.0_f32;
        for v in model.v.chunks_exact(FLOATS) {
            assert!(v[0].abs() <= w as f32 * 0.5 + 0.05, "{kind:?}: x {}", v[0]);
            assert!(v[2].abs() <= d as f32 * 0.5 + 0.05, "{kind:?}: z {}", v[2]);
            height = height.max(v[1]);
        }
        assert!(height > 1.0, "{kind:?}: {height}");
    }
}

#[test]
fn a_chamber_from_an_older_game_fits_its_four_fields() {
    let model = buildings::model(Kind::Fusion, 1, 2, Detail::BEST);
    assert!(model.v.chunks_exact(FLOATS).all(|v| v[0].abs() <= 2.05 && v[2].abs() <= 2.05));
}
