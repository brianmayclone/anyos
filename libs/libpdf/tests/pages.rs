use libpdf::{Command, Document, Segment};

/// Objects one after the other, without the table that real files have.
fn file(objects: &[&str]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    for (n, object) in objects.iter().enumerate() {
        out.extend(format!("{} 0 obj\n{object}\nendobj\n", n + 1).bytes());
    }
    out.extend(b"trailer << /Root 1 0 R >>\n%%EOF");
    out
}
fn page(contents: &str, resources: &str, more: &[&str]) -> Vec<u8> {
    let stream = format!("<< /Length {} >>\nstream\n{contents}\nendstream", contents.len());
    let node = format!("<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 40 20] /Resources << {resources} >> >>");
    let mut all = vec!["<< /Type /Catalog /Pages 2 0 R >>", &node, "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Rotate -90 >>", &stream];
    all.extend(more);
    file(&all)
}
fn draw(contents: &str, resources: &str, more: &[&str]) -> Vec<Command> {
    let commands = Document::open(page(contents, resources, more)).unwrap().draw(0);
    // Without the clip to the page around it.
    commands[2..commands.len() - 1].to_vec()
}

#[test]
fn boxes() {
    let d = Document::open(page("", "", &[])).unwrap();
    assert_eq!((d.version, d.is_locked(), d.pages().len()), ((1, 4), false, 1));
    let p = &d.pages()[0];
    assert_eq!((p.media, p.crop, p.art, p.rotation), ([0., 0., 40., 20.], p.media, p.media, 270));
    assert!(Document::open(b"no such file".to_vec()).is_none());
    assert!(Document::open(Vec::new()).is_none());
}

#[test]
fn outlines() {
    let all = draw("1 0 0 rg 0 0 10 5 re f* 2 w 1 2 m 3 4 l 5 6 7 8 9 10 c s", "", &[]);
    assert_eq!(all[0], Command::FillColour([1., 0., 0.]));
    let Command::Fill { path, even_odd: true } = &all[1] else { panic!("{:?}", all[1]) };
    assert_eq!((path.len(), path[2]), (5, Segment::Line([10., 5.])));
    assert_eq!(all[2], Command::LineWidth(2.));
    let Command::Stroke(path) = &all[3] else { panic!() };
    assert_eq!(path[2..], [Segment::Curve([[5., 6.], [7., 8.], [9., 10.]]), Segment::Close]);
}

#[test]
fn state_stays_balanced() {
    let all = draw("Q Q q q 2 0 0 2 0 0 cm 0 0 0 0 0 0 cm Q q", "", &[]);
    let count = |what: Command| all.iter().filter(|c| **c == what).count();
    assert_eq!((count(Command::Save), count(Command::Restore)), (3, 3));
    assert_eq!(all.iter().filter(|c| matches!(c, Command::Transform(_))).count(), 1);
}

#[test]
fn gradient_and_form() {
    let all = draw("/P cs /S scn 0 0 5 5 re f /F Do", "/Pattern << /S 5 0 R >> /XObject << /F 6 0 R >> /ColorSpace << /P /Pattern >>", &[
        "<< /PatternType 2 /Matrix [1 0 0 1 3 0] /Shading << /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 10 0] /Extend [true false]
            /Function << /FunctionType 2 /Domain [0 1] /C0 [0 0 0] /C1 [1 0.5 0] /N 2 >> >> >>",
        "<< /Subtype /Form /BBox [0 0 9 9] /Group << >> /Length 13 >>\nstream\n0 0 1 1 re f \nendstream",
    ]);
    let linear = all.iter().find_map(|c| if let Command::Linear { points, extend, colours } = c { Some((points, extend, colours)) } else { None }).unwrap();
    assert_eq!((linear.0, linear.1), (&[[0., 0.], [10., 0.]], &[true, false]));
    assert!((linear.2[32][0] - 0.25).abs() < 1e-9 && linear.2[64] == [1., 0.5, 0.]);
    assert!(all.contains(&Command::Transform([1., 0., 0., 1., 3., 0.])));
    let begin = all.iter().position(|c| *c == Command::BeginGroup).unwrap();
    assert!(matches!(all[begin + 1], Command::Fill { .. }) && all[begin + 2] == Command::EndGroup);
}

#[test]
fn pictures() {
    let all = draw("/A Do /B Do /C Do", "/XObject << /A 5 0 R /B 6 0 R /C 7 0 R >>", &[
        "<< /Subtype /Image /Width 2 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceRGB /Filter /ASCIIHexDecode /Length 13 >>\nstream\nff000000ff00>\nendstream",
        "<< /Subtype /Image /Width 2 /Height 1 /BitsPerComponent 4 /ColorSpace [/Indexed /DeviceRGB 1 <0000ff102030>] /Filter /ASCIIHexDecode /Length 3 >>\nstream\n10>\nendstream",
        "<< /Subtype /Image /Width 2 /Height 1 /ImageMask true /Filter /ASCIIHexDecode /Length 3 >>\nstream\n40>\nendstream",
    ]);
    let pixels: Vec<_> = all.iter().map(|c| if let Command::Picture(p) = c { (p.pixels.to_vec(), p.stencil) } else { panic!("{c:?}") }).collect();
    assert_eq!(pixels[0], (vec![255, 0, 0, 255, 0, 255, 0, 255], false));
    assert_eq!(pixels[1], (vec![16, 32, 48, 255, 0, 0, 255, 255], false));
    assert_eq!(pixels[2], (vec![0, 0, 0, 255, 0, 0, 0, 0], true));
}

/// Changed bytes must neither stop the program nor take long.
#[test]
fn damaged() {
    let good = page("/P cs /S scn 0 0 5 5 re f q /F Do Q 1 2 m [1 2] 0 d (a\\)) Tj /A Do", "/Pattern << /S 5 0 R >> /XObject << /F 6 0 R /A 7 0 R >>", &[
        "<< /PatternType 2 /Shading << /ShadingType 3 /ColorSpace [/Separation /X /DeviceCMYK 8 0 R] /Coords [0 0 1 0 0 5] /Function 8 0 R >> >>",
        "<< /Subtype /Form /BBox [0 0 9 9] /Resources 6 0 R /XObject << /F 6 0 R >> /Length 6 >>\nstream\n/F Do \nendstream",
        "<< /Subtype /Image /Width 2 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceRGB /Filter [/ASCII85Decode /FlateDecode] /DecodeParms [null << /Predictor 15 /Columns 2 /Colors 3 >>] /SMask 7 0 R /Length 9 >>\nstream\nGhVa~>zz!\nendstream",
        "<< /FunctionType 3 /Domain [0 1] /Bounds [0.5] /Encode [0 1 0 1] /Functions [<< /FunctionType 2 /N 1.5 /C0 [0 0 0 0] /C1 [1 1 1 1] >> 8 0 R] >>",
    ]);
    let mut seed = 1u64;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    for _ in 0..20000 {
        let mut bad = good.clone();
        for _ in 0..1 + random(6) {
            let (at, len) = (random(bad.len()), bad.len());
            match random(4) {
                0 => bad[at] = random(256) as u8,
                1 => bad[at] = b"0123456789[]<>()/ "[random(18)],
                2 => drop(bad.drain(at..(at + random(20)).min(len))),
                _ => bad.truncate(at.max(10)),
            }
            if bad.len() < 20 {
                break;
            }
        }
        if let Some(d) = Document::open(bad) {
            d.draw(0);
        }
    }
}
