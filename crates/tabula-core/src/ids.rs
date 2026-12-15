use rand::RngExt;

const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// `prefix`, an underscore, and `len` random base62 characters, e.g. `usr_a1Xk9p`.
pub fn new_id(prefix: &str, len: usize) -> String {
    let mut rng = rand::rng();
    let mut id = String::with_capacity(prefix.len() + 1 + len);
    id.push_str(prefix);
    id.push('_');
    for _ in 0..len {
        id.push(ALPHABET[rng.random_range(0..ALPHABET.len())] as char);
    }
    id
}

/// Retries a 6-character id until the body writes a row.
///
/// `$body` is a `sqlx::Result<bool>` (true when a row was written). It is
/// expanded inside an async block in the caller, so it may `.await` on the
/// caller's connection. The whole expression is that `sqlx::Result<String>`.
macro_rules! fresh {
    ($prefix:expr, |$id:ident| $body:block) => {
        async {
            loop {
                let $id = $crate::ids::new_id($prefix, 6);
                if $body? {
                    return Ok($id);
                }
            }
        }
        .await
    };
}
pub(crate) use fresh;
