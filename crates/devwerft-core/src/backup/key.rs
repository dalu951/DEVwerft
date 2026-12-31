//! Schlüssel einer geschützten Sicherung (ADR-0132). Verschlüsselt wird mit
//! `age`, einem offenen, geprüften Format. Die Dateien gehen an einen
//! zufälligen Schlüssel, und nur dieser ist mit dem Passwort verschlossen. So
//! läuft die Sicherung ohne Nachfrage, solange der Schlüssel im Schlüsselbund
//! liegt, und ein neues Passwort braucht keine neue Sicherung.
//!
//! Der verschlossene Schlüssel liegt neben den Sicherungen. Mit dem Passwort
//! lassen sie sich deshalb auch auf einem anderen Rechner öffnen.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use age::secrecy::{ExposeSecret, SecretString};
use age::{Decryptor, Encryptor, pq, scrypt};
use sha2::{Digest, Sha256};

use super::BackupError;
use crate::storage::write_atomic;

/// So viele Zeichen braucht ein Passwort. Wer das Laufwerk hat, kann beliebig
/// lange raten.
pub const MIN_PASSWORD: usize = 10;
/// Rechenaufwand je Versuch (2^18, die Vorgabe von `age`), rund eine Sekunde.
const WORK: u8 = 18;
/// Mehr Aufwand verlangt nur eine fremde oder beschädigte Datei.
const MAX_WORK: u8 = 20;
const ID_LENGTH: usize = 16;

#[derive(Clone)]
pub struct Key {
    id: String,
    identity: pq::Identity,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Key({})", self.id)
    }
}

impl Key {
    pub fn generate() -> Self {
        Self::from_identity(pq::Identity::generate())
    }

    fn from_identity(identity: pq::Identity) -> Self {
        let public = identity.to_public().to_string();
        let mut id = hex(public.as_bytes());
        id.truncate(ID_LENGTH);
        Self { id, identity }
    }

    /// Der Schlüssel, wie er im Schlüsselbund steht.
    pub fn from_secret(secret: &str) -> Option<Self> {
        secret.trim().parse().ok().map(Self::from_identity)
    }

    pub fn secret(&self) -> String {
        self.identity.to_string().expose_secret().to_string()
    }

    /// Unterscheidet Schlüssel, verrät aber nichts über sie.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Verschließt den Schlüssel mit einem Passwort.
    pub fn lock(&self, password: &str) -> Result<Vec<u8>, BackupError> {
        if password.chars().count() < MIN_PASSWORD {
            return Err(BackupError::WeakPassword);
        }
        let mut recipient = scrypt::Recipient::new(SecretString::from(password.to_string()));
        recipient.set_work_factor(WORK);
        age::encrypt(&recipient, self.secret().as_bytes())
            .map_err(|e| BackupError::Io(e.to_string()))
    }

    pub fn unlock(locked: &[u8], password: &str) -> Result<Self, BackupError> {
        let mut identity = scrypt::Identity::new(SecretString::from(password.to_string()));
        identity.set_max_work_factor(MAX_WORK);
        let plain = age::decrypt(&identity, locked).map_err(|_| BackupError::WrongPassword)?;
        std::str::from_utf8(&plain)
            .ok()
            .and_then(Self::from_secret)
            .ok_or(BackupError::WrongPassword)
    }

    /// Name, der ohne den Schlüssel nichts über `text` verrät.
    pub(super) fn alias(&self, text: &str) -> String {
        let mut name = hex(format!("ordner\0{}\0{text}", self.secret()).as_bytes());
        name.truncate(ID_LENGTH);
        name
    }

    /// Schreibt verschlüsselt nach `out`. `fill` liefert den Inhalt.
    pub(super) fn seal<W: Write, T>(
        &self,
        out: W,
        fill: impl FnOnce(&mut dyn Write) -> Result<T, BackupError>,
    ) -> Result<(W, T), BackupError> {
        let recipient = self.identity.to_public();
        let encryptor = Encryptor::with_recipients(std::iter::once(&recipient as _))
            .map_err(|e| BackupError::Io(e.to_string()))?;
        let mut writer = encryptor.wrap_output(out)?;
        let value = fill(&mut writer)?;
        Ok((writer.finish()?, value))
    }

    pub(super) fn seal_bytes(&self, plain: &[u8]) -> Result<Vec<u8>, BackupError> {
        self.seal(Vec::new(), |w| Ok(w.write_all(plain)?))
            .map(|(out, ())| out)
    }

    /// Öffnet etwas Verschlüsseltes. Jede Änderung daran fällt beim Lesen auf.
    pub(super) fn open<R: Read>(&self, input: R) -> std::io::Result<impl Read> {
        let broken = |e: age::DecryptError| match e {
            age::DecryptError::Io(e) => e,
            _ => std::io::ErrorKind::InvalidData.into(),
        };
        Decryptor::new(input)
            .map_err(broken)?
            .decrypt(std::iter::once(&self.identity as _))
            .map_err(broken)
    }

    pub(super) fn open_bytes(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
        let mut plain = Vec::new();
        self.open(sealed)?.read_to_end(&mut plain)?;
        Ok(plain)
    }
}

pub(super) fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Der verschlossene Schlüssel liegt zweimal da: Ein einzelner Lesefehler soll
/// nicht alles kosten.
fn places(folder: &Path, id: &str) -> [PathBuf; 2] {
    ["", "-kopie"].map(|end| folder.join(format!("schluessel-{id}{end}.age")))
}

/// Legt den verschlossenen Schlüssel neben die Sicherungen, falls er dort fehlt
/// oder ein anderer liegt.
pub fn place_lock(folder: &Path, id: &str, locked: &[u8]) -> Result<(), BackupError> {
    for file in places(folder, id) {
        if fs::read(&file).ok().as_deref() != Some(locked) {
            write_atomic(&file, locked)?;
        }
    }
    Ok(())
}

/// Verschlossene Schlüssel im Sicherungsordner, je Kennung alle Fassungen.
pub fn locks(folder: &Path) -> BTreeMap<String, Vec<Vec<u8>>> {
    let mut found: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let id = name
            .strip_prefix("schluessel-")
            .and_then(|n| n.strip_suffix(".age"))
            .map(|n| n.strip_suffix("-kopie").unwrap_or(n));
        if let Some(id) = id.filter(|id| is_id(id))
            && let Ok(locked) = fs::read(entry.path())
        {
            let copies = found.entry(id.to_string()).or_default();
            if !copies.contains(&locked) {
                copies.push(locked);
            }
        }
    }
    found
}

pub(super) fn is_id(text: &str) -> bool {
    text.len() == ID_LENGTH && text.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_das_richtige_passwort_oeffnet_den_schluessel() {
        let key = Key::generate();
        assert_eq!(key.lock("zu kurz"), Err(BackupError::WeakPassword));
        let locked = key.lock("ein langes Passwort").unwrap();
        let again = Key::unlock(&locked, "ein langes Passwort").unwrap();
        assert_eq!((again.id(), again.secret()), (key.id(), key.secret()));
        assert_eq!(
            Key::unlock(&locked, "ein anderes Passwort").unwrap_err(),
            BackupError::WrongPassword
        );
        assert_eq!(Key::from_secret(&key.secret()).unwrap().id(), key.id());
        assert!(Key::from_secret("quatsch").is_none());
        assert!(!format!("{key:?}").contains("SECRET"));
    }

    #[test]
    fn jede_aenderung_faellt_beim_oeffnen_auf() {
        let key = Key::generate();
        let sealed = key.seal_bytes(b"geheim").unwrap();
        assert_eq!(key.open_bytes(&sealed).unwrap(), b"geheim");
        assert!(Key::generate().open_bytes(&sealed).is_err());
        assert!(key.open_bytes(&sealed[..sealed.len() - 1]).is_err());
        let mut changed = sealed.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(key.open_bytes(&changed).is_err());
    }

    #[test]
    fn eine_beschaedigte_fassung_des_schluessels_schadet_nicht() {
        let dir = tempfile::tempdir().unwrap();
        let id = "0123456789abcdef";
        place_lock(dir.path(), id, b"zu").unwrap();
        assert_eq!(locks(dir.path())[id], [b"zu".to_vec()]);
        fs::write(places(dir.path(), id)[0].clone(), b"kaputt").unwrap();
        assert!(locks(dir.path())[id].contains(&b"zu".to_vec()));
        place_lock(dir.path(), id, b"zu").unwrap();
        assert_eq!(locks(dir.path())[id], [b"zu".to_vec()]);
        fs::write(dir.path().join("schluessel-fremd.age"), b"x").unwrap();
        assert_eq!(locks(dir.path()).len(), 1);
    }
}
