// SPDX-License-Identifier: MIT
//! Fictional correspondence for a newly created local mailbox.
use super::store::Folder;
use anyos_std::format;

pub fn populate(inbox: &mut Folder, german: bool) {
    let messages = if german {
        [
            ("Paul Weber", "Raum für die Lesung", "Der große Saal ist noch frei. Ich habe ihn bis Freitag für uns reserviert.\r\n\r\nViele Grüße\r\nPaul"),
            ("Mika Neumann", "Fotos vom Wochenende", "Die Bilder vom See sind fertig. Soll ich ein paar Abzüge für die Ausstellung mitbringen?\r\n\r\nLiebe Grüße\r\nMika"),
            ("Lena Vogt", "Programm fürs Sommerfest", "Der aktuelle Ablauf ist im Anhang. Die Lesung beginnt jetzt um 16 Uhr, direkt nach der Begrüßung.\r\n\r\nPassen die Zeiten für dein Team? Dann gebe ich das Programm morgen in Druck.\r\n\r\nViele Grüße\r\nLena"),
        ]
    } else {
        [
            ("Paul Weber", "Room for the reading", "The main hall is still available. I've reserved it for us until Friday.\r\n\r\nBest,\r\nPaul"),
            ("Mika Neumann", "Weekend photos", "The photos from the lake are ready. Should I bring a few prints for the exhibition?\r\n\r\nBest,\r\nMika"),
            ("Lena Vogt", "Summer festival programme", "I've attached the latest schedule. The reading now starts at 4 pm, right after the welcome.\r\n\r\nDo the times work for your team? If so, I'll send the programme to the printer tomorrow.\r\n\r\nBest,\r\nLena"),
        ]
    };
    for (i, (from, subject, body)) in messages.iter().enumerate() {
        let local = ["paul", "mika", "lena"][i];
        let time = ["08:20", "09:50", "10:24"][i];
        let mut raw = format!("From: {from} <{local}@example.invalid>\r\nTo: Alex <test@anyos>\r\nSubject: {subject}\r\nDate: Fri, 12 Jun 2026 {time}:00 +0000\r\nMessage-ID: <{local}-summer@example.invalid>\r\nMIME-Version: 1.0\r\n");
        if i == 2 {
            raw.push_str(
                "Content-Type: multipart/mixed; boundary=\"festival\"\r\n\r\n--festival\r\n",
            );
        }
        raw.push_str(
            "Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n",
        );
        raw.push_str(body);
        raw.push_str("\r\n");
        if i == 2 {
            let (name, content) = if german {
                (
                    "Sommerfest.txt",
                    "15:45 Begrüßung\r\n16:00 Lesung\r\n17:00 Musik\r\n",
                )
            } else {
                (
                    "Programme.txt",
                    "15:45 Welcome\r\n16:00 Reading\r\n17:00 Music\r\n",
                )
            };
            let encoded = super::store::b64_wrapped(content.as_bytes());
            raw.push_str(&format!("--festival\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\r\n{encoded}--festival--\r\n"));
        }
        inbox.append(
            raw.as_bytes(),
            if i == 0 { super::store::F_SEEN } else { 0 },
        );
    }
}
