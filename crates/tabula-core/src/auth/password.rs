use std::sync::LazyLock;

use tokio::sync::Semaphore;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

/// Caps concurrent argon2 work at the CPU count, so unauthenticated requests
/// can't pile up blocking threads.
static PERMITS: LazyLock<Semaphore> =
    LazyLock::new(|| Semaphore::new(std::thread::available_parallelism().map_or(4, |n| n.get())));

pub fn hash(password: &str) -> String {
    Argon2::default()
        .hash_password(password.as_bytes())
        .expect("argon2 with default parameters doesn't fail")
        .to_string()
}

pub fn verify(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
}

/// Argon2 takes tens of milliseconds of CPU, so it runs off the async runtime.
pub async fn hash_blocking(password: String) -> String {
    let _permit = PERMITS.acquire().await.expect("semaphore is never closed");
    tokio::task::spawn_blocking(move || hash(&password))
        .await
        .expect("password hashing panicked")
}

/// Checks `password` against `hash`. With no hash (unknown email) it still
/// spends the time of a real check, so timing doesn't reveal which emails exist.
pub async fn verify_blocking(password: String, hash: Option<String>) -> bool {
    static DUMMY: LazyLock<String> = LazyLock::new(|| self::hash("dummy password"));
    let _permit = PERMITS.acquire().await.expect("semaphore is never closed");
    tokio::task::spawn_blocking(move || match hash {
        Some(hash) => verify(&password, &hash),
        None => {
            verify(&password, &DUMMY);
            false
        }
    })
    .await
    .expect("password verification panicked")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_argon2id_and_verifies() {
        let h = hash("correct horse");
        assert!(h.starts_with("$argon2id$"), "{h}");
        assert!(verify("correct horse", &h));
        assert!(!verify("wrong horse", &h));
        assert!(!verify("anything", "not a hash"));
    }
}
