//! Tower roster and individual drone upgrades.

pub static WORDS: [(&str, &str); 15] = [
    ("Am Boden", "Grounded"),
    (
        "Bei laufenden Flügen werden die Teile sofort bezahlt und nach der Landung eingebaut.",
        "For drones in flight, parts are paid for now and installed on return.",
    ),
    ("Drohne {} · Stufe {}", "Drone {} - Level {}"),
    ("Drohnen ausbauen", "Upgrade drones"),
    ("Erforscht bis Stufe {}", "Researched up to level {}"),
    ("Hinflug", "Outbound"),
    ("Inselflug: {} m", "Between islands: {} m"),
    ("Rückflug", "Returning"),
    ("Startbereit", "Ready"),
    ("Umbau bei Rückkehr", "Upgrade on return"),
    ("Umkreis: {} Felder", "Radius: {} tiles"),
    ("Ziel zu weit entfernt", "Destination too far"),
    ("Zur Forschung", "Go to research"),
    ("{} Waren · {} ms/Feld", "{} goods - {} ms/tile"),
    ("{} · {} m", "{} - {} m"),
];
