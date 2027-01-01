//! Covers up abusive words where strangers can write: the public chat, and pins and comments for everyone. On this phone only.
//! Nothing is held back, as someone may be swearing about a fire. Not for warnings, nor between people who've met.

/// Slurs, and the strongest swearing and sexual words. Only words that mean little else, in small letters. Nothing about
/// violence: "rape" or "shooting" may be just what people need to read.
const WORDS: &[&str] = &[
    "fuck", "fucker", "motherfucker", "motherfucking", "shit", "shitty", "bullshit", "bitch", "bitches", "bitchy", "cunt", "asshole", "dickhead", "cocksucker", "pussy", "pussies", "whore", "slut", "slutty", "wanker", "twat",
    "nigger", "nigga", "faggot", "kike", "spic", "chink", "gook", "wetback", "raghead", "towelhead", "paki", "tranny", "trannies", "retard",
    "porn", "porno", "blowjob", "handjob", "jizz", "dildo", "pedo",
    "puta", "puto", "mierda", "pendejo", "pendeja", "cabron", "maricon", "chingar", "chinga", "coño", "gilipollas",
    "putain", "salope", "connard", "connasse", "encule", "pute",
    "fotze", "hurensohn", "schlampe", "wichser", "scheisse", "scheiße",
    "caralho", "buceta", "viado", "cazzo", "vaffanculo", "puttana", "stronzo",
];
const ENDS: &[&str] = &["", "s", "es", "ed", "er", "ers", "in", "ing"];

fn plain(c: char) -> char {
    match c {
        '0' => 'o', '1' | '!' => 'i', '3' => 'e', '4' | '@' => 'a', '5' | '$' => 's', '7' => 't',
        'á' | 'à' | 'â' | 'ä' => 'a', 'é' | 'è' | 'ê' => 'e', 'í' | 'î' => 'i', 'ó' | 'ô' | 'ö' => 'o', 'ú' | 'ù' | 'û' | 'ü' => 'u', c => c,
    }
}
/// With every run of three or more of the same letter cut to `n`.
fn short(w: &[char], n: usize) -> String {
    w.chunk_by(|a, b| a == b).flat_map(|r| r.iter().take(if r.len() > 2 { n } else { r.len() })).collect()
}
fn rude(word: &[char]) -> bool {
    // "455" is just a number.
    if !word.iter().any(|c| c.is_alphabetic()) { return false; }
    let w: Vec<char> = word.iter().flat_map(|c| c.to_lowercase()).map(plain).collect();
    [short(&w, 1), short(&w, 2)].iter().any(|w| WORDS.iter().any(|bad| w.strip_prefix(bad).is_some_and(|end| ENDS.contains(&end))))
}
/// The same text, with all but the first letter of such words as stars.
pub fn cover(text: &str) -> String {
    let mut t: Vec<char> = text.chars().collect();
    let part = |t: &[char], i: usize| t[i].is_alphanumeric() || matches!(t[i], '@' | '$') || t[i] == '!' && i > 0 && t[i - 1].is_alphanumeric() && t.get(i + 1).is_some_and(|c| c.is_alphanumeric());
    let mut words: Vec<(usize, usize)> = vec![];
    let mut i = 0;
    while i < t.len() {
        let from = i;
        while i < t.len() && part(&t, i) { i += 1; }
        if i > from { words.push((from, i)); } else { i += 1; }
    }
    let mut hits: Vec<Vec<usize>> = words.iter().filter(|(a, b)| rude(&t[*a..*b])).map(|(a, b)| (*a..*b).collect()).collect();
    // Spelled out, with one thing between letters: "f u c k", "f.u.c.k".
    for run in words.chunk_by(|a, b| a.1 - a.0 == 1 && b.1 - b.0 == 1 && b.0 == a.1 + 1).filter(|r| r.len() > 2) {
        let at: Vec<usize> = run.iter().map(|w| w.0).collect();
        if rude(&at.iter().map(|i| t[*i]).collect::<Vec<_>>()) { hits.push(at); }
    }
    for h in hits { for i in &h[1..] { t[*i] = '*'; } }
    t.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::cover;
    #[test]
    fn covers_abuse_and_leaves_the_rest() {
        for (said, seen) in [
            ("Holy SHIT, fire at gate 3!", "Holy S***, fire at gate 3!"), ("fuuuuck you", "f****** you"), ("f u c k off", "f * * * off"), ("sh1t! b!tch", "s***! b****"), ("fucking", "f******"),
            ("#shit happens", "#s*** happens"), ("qué mierda", "qué m*****"), ("MARICÓN", "M******"),
        ] { assert_eq!(cover(said), seen); }
        for fine in ["Meet in Scunthorpe, class of 455, Dick and Essex", "I passed the assessment", "Shooting by the gate, run!", "a b c d", "Shiitake, pakistan, spice, retardant, cocktail", "", "!!!", "警察 на мосту 👍", "$5 @ the gate"] { assert_eq!(cover(fine), fine); }
    }
}
