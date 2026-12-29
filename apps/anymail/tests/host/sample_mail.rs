// SPDX-License-Identifier: MIT
use crate::{mime::parse_message, store::Store};

#[test]
fn existing_fixture_keeps_languages_apostrophes_and_attachments() {
    let store = Store::new(None);
    let rows = &store.folders[0].msgs;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].uid, 3);
    let welcome = parse_message(&rows[0].data);
    assert!(welcome
        .attachments
        .iter()
        .any(|a| a.filename == "anyos-kurzanleitung.txt" && a.data.len() == 340));
    let language = parse_message(&rows[2].data);
    assert!(language.text_body.contains("Qapla'!"));
    assert!(language.text_body.contains("Sei gegrüßt!"));
    assert!(language
        .attachments
        .iter()
        .any(|a| a.filename == "tlhIngan-emblem.png" && a.data.starts_with(b"\x89PNG")));
}

#[test]
fn first_run_examples_have_one_localized_schedule() {
    for (de, subject, name, schedule) in [
        (
            true,
            "Programm fürs Sommerfest",
            "Sommerfest.txt",
            "15:45 Begrüßung\r\n16:00 Lesung\r\n17:00 Musik\r\n",
        ),
        (
            false,
            "Summer festival programme",
            "Programme.txt",
            "15:45 Welcome\r\n16:00 Reading\r\n17:00 Music\r\n",
        ),
    ] {
        let store = Store::new(Some(de));
        let rows = &store.folders[0].msgs;
        assert_eq!(rows.len(), 3);
        for row in &rows[..2] {
            assert!(parse_message(&row.data).attachments.is_empty());
        }
        let message = parse_message(&rows[2].data);
        assert_eq!(message.summary.from.name, "Lena Vogt");
        assert_eq!(message.summary.subject, subject);
        assert_eq!(message.attachments.len(), 1);
        assert_eq!(message.attachments[0].filename, name);
        assert_eq!(message.attachments[0].data, schedule.as_bytes());
    }
}
