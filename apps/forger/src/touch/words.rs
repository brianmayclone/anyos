//! What hints about keys say to fingers.

use super::on;

const WORDS: [(&str, &str); 20] = [
    ("Mouse speed", "Speed of the view"),
    ("Click into the picture, then move the mouse.", "Swipe over the picture to look around."),
    ("Walk a few steps with these keys.", "Push the stick on the left. Push it far to run."),
    ("Jump over a step. In water the same key brings you up.", "Tap the arrow to jump over a step. In water it brings you up."),
    ("Aim at the ground or a trunk and hold the button until the block comes loose.", "Aim at the ground or a trunk and rest your finger until the block comes loose."),
    ("The bar below shows what you carry. Choose something else to hold.", "The bar below shows what you carry. Tap something else to hold it."),
    ("Hold a block and aim at the ground to put it down. The same button opens doors and speaks to people.", "Hold a block and tap the picture to put it down at the cross. This also opens doors and speaks to people."),
    ("Open your supplies. There you also make tools and everything else.", "Tap the bag to open your supplies. There you also make tools and everything else."),
    ("Look at the list of all keys. You also find it in the pause.", "The pause has a list of all that you can do."),
    ("Enter: skip the introduction", "Tap here: skip the introduction"),
    ("Keys and mouse", "Playing with fingers"),
    ("Esc closes this.", "The cross closes this."),
    ("Choose with the number keys. It cannot be taken back.", "Tap your choice. It cannot be taken back."),
    ("Right-click once more to hand over what you carry.", "Tap here once more to hand over what you carry."),
    ("1–9, mouse wheel   Choose a slot     Click   Put material on slot {}", "Tap something to put it on slot {}. Swipe for more."),
    ("E   Close", ""),
    ("Click or Enter: come back to life", "Tap here: come back to life"),
    ("Search   Tab", "Search"),
    ("W S: drive, A D: switches, H: whistle, X: uncouple, V: look from outside, space: get off", "Push the stick to drive and to set the switches. The arrow up lets you get off."),
    ("W A S D: steer, V: look from outside, space: get off", "Push the stick to steer. The arrow up lets you get off."),
];

pub fn say(text: &'static str) -> &'static str {
    let found = WORDS.iter().find(|(keys, _)| on() && *keys == text);
    found.map_or(text, |(_, fingers)| fingers)
}
