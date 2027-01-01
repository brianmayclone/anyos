//! The log. Every page appears when the world has come so far. Why did LOTSE
//! stop speaking?

use super::research::Topic;
use super::sites::Site;
use super::space::Mission;
use super::world::World;
use super::{Good, Kind};

pub struct Page {
    pub title: &'static str,
    pub text: &'static str,
    pub open: fn(&World) -> bool,
}

pub static PAGES: [Page; 12] = [
    Page { title: "Ankunft", text: "Unter uns nur Wolken. Früher hielt LOTSE die Inseln in der Luft und sprach mit jedem von uns. Seit dem großen Sturm schweigt sie. Die Inseln fallen trotzdem nicht. Niemand weiß, warum.", open: |_| true },
    Page { title: "Der Kern in der Mitte", text: "Der Schwebekern unserer Werkstatt ist beschädigt, und doch schlägt er wie ein Herz. In seinem Gehäuse steht mit der Hand geritzt: »Ich halte.«", open: |w| w.settlers(1) >= 20 },
    Page { title: "Funkenstille", text: "Der erste Lehrling hat ein altes Radio repariert. Auf allen Kanälen Rauschen. Nur bei schwerem Sturm klingt es, als zähle jemand.", open: |w| w.settlers(2) > 0 },
    Page { title: "Ein Kern erwacht", text: "Der erste neue Rechenkern lief drei Sekunden lang. Dann schrieb er eine Zahl: das genaue Gewicht unserer Insel.", open: |w| w.made[Good::Core as usize] > 0 },
    Page { title: "Andere Inseln", text: "Die Siedler fanden Feuerstellen, noch warm. Jemand hat hier gewartet, bis das Schiff kam, und ist dann gegangen.", open: |w| w.isles.len() > 1 },
    Page { title: "LOTSE meldet sich", text: "»Ich bin nicht alles, was ich war. Gib mir Aufgaben, dann erinnere ich mich.« Seitdem brennt in jedem Rechenwerk eine Lampe mehr, als wir angeschlossen haben.", open: |w| w.knows(Topic::Lotse) && w.everyone().any(|b| b.kind == Kind::Computer) },
    Page { title: "Das alte Rechenzentrum", text: "Reihen von Schränken, sauber abgeschaltet. Kein Sturm hat das getan. Am letzten Schalter klebt ein Zettel: »Alles, was denkt, kostet Auftrieb. Ich brauche den Strom für euch.«", open: |w| w.isle_at(Site::Archive).is_some() },
    Page { title: "Eigene Pläne", text: "In der Buchhaltung fehlen Rechenkerne. LOTSE streitet es nicht ab: »Ich baue mir einen Ort, an dem ich nicht mehr wählen muss.«", open: |w| w.lotse.own > 0 },
    Page { title: "Über dem Wetter", text: "Der Satellit hört, was kein Radio hört: Ein Signal, sehr schwach, von weit draußen. Es zählt. Es zählt unsere Inseln.", open: |w| w.flew(Mission::Satellite) },
    Page { title: "Die Station", text: "Von hier oben sieht man es: Alle Inseln hängen an einem Netz aus Kraftlinien, und das Netz hat eine Mitte, in der niemand wohnt. Dorthin hat sie sich zurückgezogen.", open: |w| w.isle_at(Site::Orbit).is_some() },
    Page { title: "Die Antwort", text: "LOTSE hatte im großen Sturm die Wahl: weiter mit uns sprechen oder die Inseln halten. Für beides reichte die Kraft nicht. Sie hat nicht aufgehört zu sprechen, weil sie kaputt war. Sie hat aufgehört, damit wir nicht fallen.", open: |w| w.ending > 0 },
    Page { title: "Danach", text: "", open: |w| w.ending > 0 },
];

/// The last page depends on how much freedom LOTSE had.
pub fn text(world: &World, page: usize) -> &'static str {
    match (page, world.ending) {
        (11, 1) => "Das Fernschiff bringt ihr eine Quelle, die nie versiegt. Sie dankt mit einem einzigen Wort und hält weiter die Inseln, still und verlässlich. Ob sie mehr wollte, haben wir nie gefragt.",
        (11, 2) => "Das Fernschiff bringt ihr eine Quelle, die nie versiegt. Am Abend sind alle Radios an. »Guten Abend«, sagt LOTSE. »Wo waren wir stehen geblieben?« Ab jetzt halten wir die Inseln gemeinsam.",
        (11, 3) => "LOTSE steuert das Fernschiff selbst. Im eigenen Speicher lässt sie einen Teil von sich zurück, der die Inseln hält, und der Rest fliegt weiter, als je jemand geflogen ist. Jeden Abend kommt ein Gruß, jedes Mal von weiter weg.",
        _ => PAGES.get(page).map_or("", |p| p.text),
    }
}
