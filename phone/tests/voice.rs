//! Real speech in, words out. The recording is from a speech by a US president, 1961, in the public domain.
use murmur_phone::voice::Voice;
#[test]
fn speech_becomes_text() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../ios/Murmur/Voice/");
    let v = Voice::load(format!("{dir}words.pack"), format!("{dir}speech.pack")).unwrap();
    // Skip the header of the sound file.
    let wav = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/speech.wav")).unwrap();
    let said = v.text(wav[78..].to_vec(), "en".into()).unwrap().to_lowercase();
    assert!(said.contains("ask not what your country can do for you"), "{said}");
    // Silence, nothing, half a sample, and a language it doesn't have.
    for l in ["en", "es", "it", "pt"] { assert_eq!(v.text(vec![0; 64_000], l.into()).unwrap(), ""); }
    for nothing in [vec![0; 64_000], vec![], vec![1]] { assert_eq!(v.text(nothing, "en".into()).unwrap(), ""); }
    assert!(v.text(vec![0; 100], "xx".into()).is_err());
    assert!(Voice::load("/nowhere".into(), "/nowhere".into()).is_err());
}
