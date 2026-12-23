use serde::{Deserialize, Serialize};

/// Toutes les erreurs, avec un message prêt à afficher. Elles voyagent aussi
/// sur le réseau, pour que chaque côté explique ce qui s'est passé.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
pub enum Error {
    #[error("Envoi annulé.")]
    Cancelled,
    #[error("Transfert annulé depuis l'autre appareil.")]
    PeerCancelled,
    #[error("Connexion perdue. Rien d'incomplet n'a été gardé.")]
    Disconnected,
    #[error("Connexion perdue juste à la fin. Vérifie sur l'autre appareil si le fichier est arrivé.")]
    DisconnectedAtEnd,
    #[error("Connexion perdue. Renvoie le même fichier dans les 24 h pour reprendre où il en était.")]
    Interrupted,
    #[error("L'autre appareil est introuvable sur le réseau.")]
    Offline,
    #[error("L'autre appareil ne reconnaît plus cette liaison. Il faut les relier à nouveau.")]
    NotPaired,
    #[error("Occupé avec {0}.")]
    Busy(String),
    #[error("Ouvre la page SkyDrop sur {0}, puis recommence.")]
    PageClosed(String),
    #[error("Personne n'a enregistré le fichier sur {0}.")]
    NotTaken(String),
    #[error("La liste est pleine. Retire un appareil pour en ajouter un autre.")]
    ListFull,
    #[error("Pas assez d'espace sur le disque qui reçoit.")]
    DiskFull,
    #[error("Un fichier est arrivé abîmé. Rien n'a été gardé.")]
    Corrupt,
    #[error("« {0} » a changé pendant l'envoi. Réessaie.")]
    SourceChanged(String),
    #[error("Impossible de lire « {0} ».")]
    SourceRead(String),
    #[error("Impossible d'écrire le fichier reçu ({0}).")]
    Write(String),
    #[error("Nom de fichier refusé : « {0} ».")]
    BadPath(String),
    #[error("Rien à envoyer.")]
    Nothing,
    #[error("Rien à coller. Copie d'abord un texte.")]
    NoText,
    #[error("Ce texte est trop long. Envoie-le dans un fichier.")]
    TextTooLong,
    #[error("Code incorrect.")]
    BadCode,
    #[error("Aucun code actif sur l'autre ordinateur. Ouvre SkyDrop là-bas et affiche un nouveau code.")]
    NoCode,
    #[error("Adresse invalide. Exemple : 192.168.1.20")]
    BadAddress,
    #[error("Les deux ordinateurs ne se comprennent pas. Installe la même version de SkyDrop des deux côtés.")]
    Protocol,
}

impl Error {
    /// Erreur d'écriture locale, en reconnaissant le disque plein.
    pub fn write(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Error::DiskFull,
            _ => Error::Write(e.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
