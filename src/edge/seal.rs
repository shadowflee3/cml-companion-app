//! Closes what goes between this app and the member's Edge screen, so that CML.tools can pass it on without being able to
//! read it or to make up a button press. All keys follow from the key in the member's link. That key is behind the `#`, and
//! a browser never sends that part of an address to a site. The page does the same in page/relay.js.
//!
//! A line is a random number (12 bytes) and the text closed with AES-256-GCM, together in base64.

use base64::prelude::{Engine, BASE64_STANDARD};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::hkdf::{KeyType, Prk, Salt, HKDF_SHA256};

/// Length of a room's name, in bytes.
const ROOM_LEN: usize = 16;

pub struct Keys {
    /// The name under which both sides find each other at CML.tools.
    pub room: String,
    to_page: LessSafeKey,
    to_app: LessSafeKey,
}

struct RoomLength;

impl KeyType for RoomLength {
    fn len(&self) -> usize {
        ROOM_LEN
    }
}

impl Keys {
    /// `link_key` is what the member's link has behind the `#`.
    pub fn new(link_key: &str) -> Self {
        let secret = Salt::new(HKDF_SHA256, b"cml-edge").extract(link_key.as_bytes());
        let mut room = [0; ROOM_LEN];
        let made = secret.expand(&[b"room"], RoomLength).and_then(|name| name.fill(&mut room));
        made.expect("16 bytes are never too many");
        Keys {
            room: crate::edge::hexadecimal(&room),
            to_page: aes(&secret, b"to page"),
            to_app: aes(&secret, b"to app"),
        }
    }

    /// For the page.
    pub fn close(&self, text: &str) -> String {
        close_with(&self.to_page, text)
    }

    /// From the page. None when it wasn't made with the key of this link.
    pub fn open(&self, line: &str) -> Option<String> {
        open_with(&self.to_app, line)
    }
}

fn aes(secret: &Prk, what: &[u8]) -> LessSafeKey {
    let info = [what];
    let key = secret.expand(&info, &AES_256_GCM).expect("32 bytes are never too many");
    LessSafeKey::new(UnboundKey::from(key))
}

fn close_with(key: &LessSafeKey, text: &str) -> String {
    let mut number = [0; NONCE_LEN];
    getrandom::fill(&mut number).expect("the system gives random numbers");
    let mut closed = text.as_bytes().to_vec();
    let sealed = key.seal_in_place_append_tag(Nonce::assume_unique_for_key(number), Aad::empty(), &mut closed);
    sealed.expect("a reading is far below the limit of 64 GB");
    BASE64_STANDARD.encode([&number[..], &closed].concat())
}

fn open_with(key: &LessSafeKey, line: &str) -> Option<String> {
    let bytes = BASE64_STANDARD.decode(line).ok()?;
    let (number, closed) = bytes.split_at_checked(NONCE_LEN)?;
    let mut closed = closed.to_vec();
    let number = Nonce::try_assume_unique_for_key(number).ok()?;
    let text = key.open_in_place(number, Aad::empty(), &mut closed).ok()?;
    String::from_utf8(text.to_vec()).ok()
}

/// The other side, for tests: what the page does.
#[cfg(test)]
impl Keys {
    #[cfg_attr(not(feature = "mock"), expect(dead_code))]
    pub fn close_as_page(&self, text: &str) -> String {
        close_with(&self.to_app, text)
    }

    pub fn open_as_page(&self, line: &str) -> Option<String> {
        open_with(&self.to_page, line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_key_and_direction_open_a_line() {
        let (own, other) = (Keys::new("a key"), Keys::new("another key"));
        let line = own.close("hello");
        assert_eq!(own.open_as_page(&line).as_deref(), Some("hello"));
        assert_eq!(other.open_as_page(&line), None);
        assert_eq!(own.open(&line), None, "a line for the page can't come back as an ask");
        assert_ne!(line, own.close("hello"), "each one has a number of its own");
        assert_ne!(own.room, other.room);
        for odd in ["", "AAAA", "not base64!", &line[..line.len() - 4]] {
            assert_eq!(own.open_as_page(odd), None, "{odd}");
        }
    }

    /// Made with `keysOf` and `close` of page/relay.js, so this fails when the two sides differ.
    #[test]
    fn does_the_same_as_the_page() {
        let keys = Keys::new("the-key-of-the-link");
        assert_eq!(keys.room, "186a9fce629fb9e05f03225d3fda339e");
        assert_eq!(
            keys.open("BwcHBwcHBwcHBwcH/b/0qvU8IyKUwumTsBKEPPb/PbHE9qVbiurO9cHQew==").as_deref(),
            Some(r#"{"path":"/org"}"#)
        );
    }
}
