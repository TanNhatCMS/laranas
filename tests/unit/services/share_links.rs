use app::services::share_links::*;
use laravel::time::Timestamp;

#[test]
fn token_is_32_bytes_and_hash_is_sha256_hex() {
    use base64::Engine;
    let token = generate_token().unwrap();
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&token).unwrap();
    assert_eq!(raw.len(), TOKEN_BYTES);
    assert_ne!(token, generate_token().unwrap());
    let hash = hash_token(&token);
    assert_eq!(hash.len(), 64);
    assert_ne!(hash, token);
    assert_eq!(
        hash_token("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn role_and_download_rules() {
    let v = access_for("viewer", false).unwrap();
    assert!(v.read && !v.update && !v.create && !v.delete && v.download);
    let e = access_for("editor", true).unwrap();
    assert!(e.read && e.update && e.create && !e.download);
    assert!(access_for("admin", false).is_none());
}

#[test]
fn active_requires_not_revoked_and_not_expired() {
    let now = Timestamp::from_second(1_800_000_000).unwrap();
    let past = Timestamp::from_second(now.as_second() - 10).unwrap();
    let future = Timestamp::from_second(now.as_second() + 10).unwrap();
    assert!(is_active(None, None, now));
    assert!(is_active(Some(future), None, now));
    assert!(!is_active(Some(past), None, now));
    assert!(!is_active(None, Some(past), now));
}
