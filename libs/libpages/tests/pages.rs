use libpages::pictures::Pictures;
use libpages::*;
use std::cell::Cell;

/// Pages with their number as colour.
struct Book {
    pages: Vec<(u64, u64)>,
    drawn: Cell<usize>,
}
impl Paged for Book {
    fn pages(&self) -> usize {
        self.pages.len()
    }
    fn page_id(&self, page: usize) -> u64 {
        self.pages[page].0
    }
    fn size(&self, _: usize) -> (f64, f64) {
        (100., 200.)
    }
    fn version(&self, page: usize) -> u64 {
        self.pages[page].1
    }
    fn paint(&self, page: usize, view: [f64; 6], area: Area, on: &mut Surface) {
        assert_eq!((view[0], view[3], area), (0.1, 0.1, [0, 0, 10, 20]));
        self.drawn.set(self.drawn.get() + 1);
        on.pixels[0] = self.pages[page].0 as u32;
    }
    fn marks(&self, _: usize) -> Vec<Mark> {
        Vec::new()
    }
    fn pointer(&mut self, _: Pointer) -> Reaction {
        Reaction::default()
    }
    fn key(&mut self, _: Key) -> Reaction {
        Reaction::default()
    }
    fn find(&mut self, _: &Search) {}
    fn find_step(&mut self) -> Progress {
        Progress::default()
    }
    fn find_next(&mut self, _: bool) -> Reaction {
        Reaction::default()
    }
    fn subject(&self) -> Subject {
        Subject::Nothing
    }
}

#[test]
fn pictures_follow_their_page() {
    let mut book = Book { pages: vec![(1, 0), (2, 0), (3, 0)], drawn: Cell::new(0) };
    let mut p = Pictures::new(1000);
    for i in 0..3 {
        assert!(p.make(&book, i, 10, 20));
    }
    // Moving a page draws nothing again, a change of it does.
    book.pages.swap(0, 2);
    assert!((0..3).all(|i| !p.make(&book, i, 10, 20)));
    assert_eq!(p.get(3).unwrap().pixels[..2], [3, !0]);
    book.pages[1].1 = 7;
    assert!(!p.is_ready(&book, 1, 10, 20) && p.make(&book, 1, 10, 20) && !p.make(&book, 1, 10, 20));
    assert_eq!(book.drawn.get(), 4);
}

#[test]
fn far_pictures_go_first() {
    let book = Book { pages: (0..9).map(|i| (i, 0)).collect(), drawn: Cell::new(0) };
    let mut p = Pictures::new(600);
    for i in 0..9 {
        p.make(&book, i, 10, 20);
    }
    assert_eq!((0..9).filter(|i| p.get(*i).is_some()).collect::<Vec<_>>(), [6, 7, 8]);
}

#[test]
fn marks_stay_on_their_page() {
    let (w, h) = (40, 40);
    let mut pixels = vec![!0u32; w * h];
    let look = marks::Look { accent: 0x0000ff, scale: 1., caret: true };
    let all = [Mark::Caret { top: [5., 5.], bottom: [5., 15.] }, Mark::Fillable([10., 10., 100., 100.])];
    marks::draw(&all, [1., 0., 0., 1., 0., 0.], [0, 0, 30, 30], &look, &mut Surface { pixels: &mut pixels, width: w, height: h });
    let at = |x: usize, y: usize| pixels[y * w + x];
    assert_eq!(at(5, 8) & 0xff_ffff, 0);
    assert!(at(20, 20) != !0 && at(35, 20) == !0 && at(20, 35) == !0);
}

#[test]
fn reactions_add_up() {
    let r = Reaction { close_edit: true, reveal: Some((1, [0.; 4])), ..Reaction::pages() }.and(Reaction { reveal: Some((2, [0.; 4])), ..Default::default() });
    assert!(r.used && r.pages && r.subject && r.redraw && r.close_edit);
    assert_eq!(r.reveal.unwrap().0, 2);
}

#[test]
fn layout_and_places() {
    let l = Layout::new(&[(100., 200.); 3], Zoom::Percent(75), (500, 400));
    assert_eq!((l.scale, l.pages[0].w, l.pages[1].h), (1., 100., 200.));
    assert_eq!((l.page_at(0.), l.page_at(300.), l.page_at(9e9)), (0, 1, 2));
}
