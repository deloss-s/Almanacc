//! A file that takes the settings and accounts to another device. It has passwords, so it is always
//! encrypted with one that the user chooses.

use almanacc_core::{Error, Result, model::MailSettings};
use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    pbkdf2, rand,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

use crate::profile::AppSettings;

const FORMAT: &str = "almanacc-settings";
const VERSION: u32 = 1;
/// Makes guessing slow. OWASP recommends this many for SHA-256. Other numbers need a new version.
const ITERATIONS: std::num::NonZeroU32 = std::num::NonZeroU32::new(600_000).unwrap();
const SHORTEST_PASSWORD: usize = 10;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Contents {
    /// Appearance and layout as the UI saved them.
    pub ui_state: Option<String>,
    pub app_settings: AppSettings,
    pub google_client: Option<String>,
    pub accounts: Vec<MovedAccount>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedAccount {
    pub kind: String,
    pub address: String,
    pub name: String,
    pub label: String,
    pub color: String,
    pub notify: bool,
    pub calendars_visible: bool,
    pub mail: Option<bool>,
    pub calendar: Option<bool>,
    pub tasks: Option<bool>,
    pub contacts: Option<bool>,
    pub settings: MailSettings,
    /// The password, or the sign-in of Google.
    pub secret: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    format: String,
    version: u32,
    salt: String,
    nonce: String,
    data: String,
}

fn key(password: &str, salt: &[u8]) -> Result<LessSafeKey> {
    let mut key = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        ITERATIONS,
        salt,
        password.as_bytes(),
        &mut key,
    );
    let key = UnboundKey::new(&AES_256_GCM, &key);
    Ok(LessSafeKey::new(key.map_err(|_| failure())?))
}

fn failure() -> Error {
    Error::Provider("the encryption does not work on this device".into())
}

pub fn seal(contents: &Contents, password: &str) -> Result<String> {
    if password.chars().count() < SHORTEST_PASSWORD {
        return Err(Error::Invalid(
            "the password needs at least 10 characters, because it protects all your accounts",
        ));
    }
    let mut salt = [0; 16];
    let mut nonce = [0; NONCE_LEN];
    rand::fill(&mut salt).map_err(|_| failure())?;
    rand::fill(&mut nonce).map_err(|_| failure())?;
    let mut data = serde_json::to_vec(contents).expect("the contents are plain values");
    key(password, &salt)?
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut data)
        .map_err(|_| failure())?;
    let envelope = Envelope {
        format: FORMAT.into(),
        version: VERSION,
        salt: STANDARD.encode(salt),
        nonce: STANDARD.encode(nonce),
        data: STANDARD.encode(data),
    };
    Ok(serde_json::to_string_pretty(&envelope).expect("the envelope is plain text"))
}

pub fn open(file: &str, password: &str) -> Result<Contents> {
    const FOREIGN: Error = Error::Invalid("this is not a settings file of Almanacc");
    let envelope: Envelope = serde_json::from_str(file).map_err(|_| FOREIGN)?;
    if envelope.format != FORMAT {
        return Err(FOREIGN);
    }
    if envelope.version != VERSION {
        return Err(Error::Invalid(
            "this file comes from a newer version of Almanacc. Update the app first",
        ));
    }
    let bytes = |text: &str| STANDARD.decode(text).map_err(|_| FOREIGN);
    let nonce = Nonce::try_assume_unique_for_key(&bytes(&envelope.nonce)?).map_err(|_| FOREIGN)?;
    let mut data = bytes(&envelope.data)?;
    let data = key(password, &bytes(&envelope.salt)?)?
        .open_in_place(nonce, Aad::empty(), &mut data)
        .map_err(|_| Error::Invalid("the password is wrong, or the file is damaged"))?;
    serde_json::from_slice(data).map_err(|_| FOREIGN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_password_opens_the_file() {
        let contents = Contents {
            google_client: Some("very secret".into()),
            ..Contents::default()
        };
        assert!(seal(&contents, "short").is_err());
        let file = seal(&contents, "a long password").unwrap();
        assert!(!file.contains("secret"));
        let opened = open(&file, "a long password").unwrap();
        assert_eq!(opened.google_client, contents.google_client);
        assert!(open(&file, "another password").is_err());
        assert!(open("{}", "a long password").is_err());
        let newer = file.replace("\"version\": 1", "\"version\": 2");
        assert!(open(&newer, "a long password").is_err());
        // The same contents never look the same.
        assert_ne!(file, seal(&contents, "a long password").unwrap());
    }
}
