//! The passphrase in the desktop's keyring: GNOME Keyring, KWallet, KeePassXC, or another one that offers the Secret
//! Service over D-Bus (https://specifications.freedesktop.org/secret-service/). The keyring encrypts it with the member's
//! password. On its way there it is encrypted too.
//!
//! These calls wait for the keyring, which may ask the member to unlock it first. So the app calls them away from the
//! thread that handles clicks.

use std::future::Future;
use std::time::Duration;

use secret_service::{EncryptionType, Error, SecretService};
use zeroize::Zeroizing;

const LABEL: &str = "CML Companion: Star Citizen telemetry passphrase";
/// How the entry is found again. These must stay the same between versions.
const ATTRIBUTES: [(&str, &str); 2] = [("application", "cml-companion"), ("type", "telemetry-passphrase")];
/// Time for the member to unlock the keyring.
const PATIENCE: Duration = Duration::from_secs(120);
/// KWallet only offers the Secret Service once it runs. These names start it, in new and in older versions of Plasma.
const KWALLET: [&str; 3] = ["org.kde.secretservicecompat", "org.kde.kwalletd6", "org.kde.kwalletd5"];

/// Err holds a reason that fits after "Passphrase not saved:".
pub fn save(passphrase: &str) -> Result<(), String> {
    wait_for(async {
        let keyring = connect().await?;
        let folder = match keyring.get_default_collection().await {
            // The first program that saves something here. The keyring asks the member for a new password.
            Err(Error::NoResult) => keyring.create_collection("Default", "default").await?,
            folder => folder?,
        };
        folder.unlock().await?;
        folder.create_item(LABEL, ATTRIBUTES.into(), passphrase.trim().as_bytes(), true, "text/plain").await?;
        Ok(())
    })
}

pub fn load() -> Option<Zeroizing<String>> {
    let load = async {
        let keyring = connect().await?;
        let found = keyring.search_items(ATTRIBUTES.into()).await?;
        let item = match (found.unlocked.first(), found.locked.first()) {
            (Some(item), _) => item,
            (None, Some(item)) => {
                item.unlock().await?;
                item
            }
            (None, None) => return Err(Error::NoResult),
        };
        Ok(Zeroizing::new(item.get_secret().await?))
    };
    let bytes = wait_for(load).ok()?;
    std::str::from_utf8(&bytes).ok().map(|text| Zeroizing::new(text.to_owned()))
}

pub fn forget() {
    // Without a keyring, or without an entry in it, there is nothing to delete.
    let _ = wait_for(async {
        let keyring = connect().await?;
        let found = keyring.search_items(ATTRIBUTES.into()).await?;
        for item in found.unlocked.iter().chain(&found.locked) {
            item.delete().await?;
        }
        Ok(())
    });
}

async fn connect() -> Result<SecretService<'static>, Error> {
    let mut result = SecretService::connect(EncryptionType::Dh).await;
    if result.is_ok() {
        return result;
    }
    let bus = zbus::Connection::session().await?;
    let starter = zbus::fdo::DBusProxy::new(&bus).await?;
    for name in KWALLET {
        if starter.start_service_by_name(name.try_into()?, 0).await.is_ok() {
            result = SecretService::connect(EncryptionType::Dh).await;
            if result.is_ok() {
                break;
            }
        }
    }
    result
}

/// Runs this on a thread of its own, because the caller may already be part of a tokio runtime.
fn wait_for<T: Send>(work: impl Future<Output = Result<T, Error>> + Send) -> Result<T, String> {
    let work = || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        let result = runtime.block_on(async { tokio::time::timeout(PATIENCE, work).await });
        match result {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(reason(&error)),
            Err(_) => Err("the keyring didn't answer".into()),
        }
    };
    std::thread::scope(|scope| scope.spawn(work).join()).unwrap_or_else(|_| Err("the keyring failed".into()))
}

fn reason(error: &Error) -> String {
    match error {
        Error::Prompt | Error::Locked => "the keyring stayed locked".into(),
        _ => "this desktop has no keyring that is ready to use".into(),
    }
}
