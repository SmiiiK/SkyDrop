use crate::lang::Lang;
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// Toutes les erreurs, avec un message prêt à afficher. Elles voyagent aussi
/// sur le réseau, pour que chaque côté explique ce qui s'est passé, dans sa langue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Error {
    Cancelled,
    PeerCancelled,
    Disconnected,
    DisconnectedAtEnd,
    Interrupted,
    Offline,
    NotPaired,
    Busy(String),
    PageClosed(String),
    NotTaken(String),
    ListFull,
    DiskFull,
    Corrupt,
    SourceChanged(String),
    SourceRead(String),
    Write(String),
    BadPath(String),
    Nothing,
    NoText,
    TextTooLong,
    BadCode,
    NoCode,
    BadAddress,
    Protocol,
}

impl Error {
    pub fn text(&self, l: Lang) -> String {
        match self {
            Error::Cancelled => l.pick("Envoi annulé.", "Transfer cancelled.").into(),
            Error::PeerCancelled => l.pick("Transfert annulé depuis l'autre appareil.", "Transfer cancelled from the other device.").into(),
            Error::Disconnected => l.pick("Connexion perdue. Rien d'incomplet n'a été gardé.", "Connection lost. Nothing incomplete was kept.").into(),
            Error::DisconnectedAtEnd => l.pick("Connexion perdue juste à la fin. Vérifie sur l'autre appareil si le fichier est arrivé.", "Connection lost right at the end. Check on the other device whether the file arrived.").into(),
            Error::Interrupted => l.pick("Connexion perdue. Renvoie le même fichier dans les 24 h pour reprendre où il en était.", "Connection lost. Send the same file again within 24 hours to pick up where it left off.").into(),
            Error::Offline => l.pick("L'autre appareil est introuvable sur le réseau.", "The other device can't be found on the network.").into(),
            Error::NotPaired => l.pick("L'autre appareil ne reconnaît plus cette liaison. Il faut les relier à nouveau.", "The other device no longer recognizes this link. Link them again.").into(),
            Error::Busy(x) => l.pick(format!("Occupé avec {x}."), format!("Busy with {x}.")),
            Error::PageClosed(x) => l.pick(format!("Ouvre la page SkyDrop sur {x}, puis recommence."), format!("Open the SkyDrop page on {x}, then try again.")),
            Error::NotTaken(x) => l.pick(format!("Personne n'a enregistré le fichier sur {x}."), format!("Nobody saved the file on {x}.")),
            Error::ListFull => l.pick("La liste est pleine. Retire un appareil pour en ajouter un autre.", "The list is full. Remove a device to add another one.").into(),
            Error::DiskFull => l.pick("Pas assez d'espace sur le disque qui reçoit.", "Not enough space on the receiving disk.").into(),
            Error::Corrupt => l.pick("Un fichier est arrivé abîmé. Rien n'a été gardé.", "A file arrived damaged. Nothing was kept.").into(),
            Error::SourceChanged(x) => l.pick(format!("« {x} » a changé pendant l'envoi. Réessaie."), format!("“{x}” changed while being sent. Try again.")),
            Error::SourceRead(x) => l.pick(format!("Impossible de lire « {x} »."), format!("Can't read “{x}”.")),
            Error::Write(x) => l.pick(format!("Impossible d'écrire le fichier reçu ({x})."), format!("Can't write the received file ({x}).")),
            Error::BadPath(x) => l.pick(format!("Nom de fichier refusé : « {x} »."), format!("File name rejected: “{x}”.")),
            Error::Nothing => l.pick("Rien à envoyer.", "Nothing to send.").into(),
            Error::NoText => l.pick("Rien à coller. Copie d'abord un texte.", "Nothing to paste. Copy some text first.").into(),
            Error::TextTooLong => l.pick("Ce texte est trop long. Envoie-le dans un fichier.", "This text is too long. Send it as a file.").into(),
            Error::BadCode => l.pick("Code incorrect.", "Wrong code.").into(),
            Error::NoCode => l.pick("Aucun code actif sur l'autre ordinateur. Ouvre SkyDrop là-bas et affiche un nouveau code.", "No active code on the other computer. Open SkyDrop there and show a new code.").into(),
            Error::BadAddress => l.pick("Adresse invalide. Exemple : 192.168.1.20", "Invalid address. Example: 192.168.1.20").into(),
            Error::Protocol => l.pick("Les deux ordinateurs ne se comprennent pas. Installe la même version de SkyDrop des deux côtés.", "The two computers don't understand each other. Install the same version of SkyDrop on both.").into(),
        }
    }

    /// La même annulation, racontée depuis l'autre appareil.
    pub fn mirrored(self) -> Self {
        match self {
            Error::Cancelled => Error::PeerCancelled,
            Error::PeerCancelled => Error::Cancelled,
            other => other,
        }
    }

    /// Erreur d'écriture locale, en reconnaissant le disque plein.
    pub fn write(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Error::DiskFull,
            _ => Error::Write(e.to_string()),
        }
    }
}

/// Dans la langue de cet ordinateur.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text(Lang::current()))
    }
}

impl std::error::Error for Error {}

/// L'interface reçoit une phrase, pas un code.
pub fn spoken<S: Serializer>(e: &Option<Error>, s: S) -> std::result::Result<S::Ok, S::Error> {
    e.as_ref().map(Error::to_string).serialize(s)
}

pub type Result<T> = std::result::Result<T, Error>;
