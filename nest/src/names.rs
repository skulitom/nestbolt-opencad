//! What a layer's name says of what is on it, in the languages of the drawings that we have seen.

/// Parts of names that say that a layer is not cut through, in small letters.
const MARKS: [&str; 9] = [
    "bend", "fold", "bieg", "kant", "mark", "grav", "etch", "score", "scribe",
];

/// The same, but pieces may have these names too: a pocket of a bag, a sink.
const POCKETS: [&str; 10] = [
    "pocket", "recess", "groove", "carv", "sink", "tasche", "senk", "kiesz", "counterb", "cbore",
];

/// What looks like one of them and isn't: a sketch, a sink's cutout, outer edges and contours, a
/// vertical, scarf joints.
const NOT_MARKS: [&str; 11] = [
    "sketch",
    "stretch",
    "manifold",
    "scaffold",
    "sinkcut",
    "heatsink",
    "aussenkant",
    "innenkant",
    "aussen",
    "senkrecht",
    "scarv",
];

/// Parts of names that say that a layer is cut through, and of those that say that it isn't.
const CUTS: [&str; 13] = [
    "hole",
    "slot",
    "cut",
    "bore",
    "bohr",
    "drill",
    "opening",
    "otw",
    "wyci",
    "loch",
    "löch",
    "loech",
    "ausschnitt",
];
const NOT_CUTS: [&str; 10] = [
    "uncut",
    "nocut",
    "notcut",
    "blind",
    "sackl",
    "kisscut",
    "vcut",
    "halfcut",
    "partialcut",
    "nieprzelot",
];

/// Dimensions: parts of words that are long enough to be sure of, and whole words.
const DIMENSIONS: [&str; 12] = [
    "dimens",
    "bemass",
    "vermass",
    "masslin",
    "wymiar",
    "cotation",
    "acota",
    "quotatur",
    "maatvoer",
    "måttsätt",
    "kótova",
    "размер",
];
const DIMENSION_WORDS: [&str; 17] = [
    "dim", "dims", "masse", "koty", "kóty", "kota", "kote", "cote", "cotes", "cota", "cotas",
    "quota", "quotas", "quote", "quotes", "mått", "misure",
];

fn plain(layer: &str) -> String {
    let dropped = [' ', '-', '_', '.', '\'', '’', '`', '´'];
    let layer = layer.to_lowercase().replace('ß', "ss");
    layer.replace(dropped, "")
}

fn has(name: &str, words: &[&str]) -> bool {
    words.iter().any(|w| name.contains(w))
}

fn without_false_friends(layer: &str) -> String {
    let without = |name: String, word: &&str| name.replace(word, "|");
    NOT_MARKS.iter().fold(plain(layer), without)
}

/// How a text calls a layer. Some exporters write one without a name.
pub fn shown(layer: &str) -> &str {
    if layer.is_empty() { "(no name)" } else { layer }
}

pub fn says_mark(layer: &str) -> bool {
    has(&without_false_friends(layer), &MARKS)
}

pub fn says_pocket(layer: &str) -> bool {
    has(&without_false_friends(layer), &POCKETS)
}

pub fn says_cut(layer: &str) -> bool {
    has(&plain(layer), &CUTS) && !has(&plain(layer), &NOT_CUTS)
}

pub fn says_dimension(layer: &str) -> bool {
    let layer = layer.to_lowercase().replace('ß', "ss");
    let mut words = layer.split(|c: char| !c.is_alphabetic());
    has(&layer, &DIMENSIONS) || words.any(|w| DIMENSION_WORDS.contains(&w))
}
