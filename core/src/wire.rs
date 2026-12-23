//! Format des échanges : [type : 1 octet][longueur : 4 octets][contenu].

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const CHUNK: usize = 256 * 1024;
pub const MAX_FRAME: usize = CHUNK + 1024;
/// Avant que l'autre côté soit reconnu, on n'accepte que de petits messages.
pub const MAX_HELLO: usize = 4096;
pub const MAX_TEXT: usize = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Kind {
    Json = 1,
    Entry = 2,
    Data = 3,
    FileEnd = 4,
    End = 5,
    Fault = 6,
    Beat = 7,
    Progress = 8,
}

impl Kind {
    fn from(b: u8) -> Result<Self> {
        use Kind::*;
        [Json, Entry, Data, FileEnd, End, Fault, Beat, Progress]
            .into_iter()
            .find(|k| *k as u8 == b)
            .ok_or(Error::Protocol)
    }
}

pub type Frame = (Kind, Vec<u8>);

#[derive(Serialize, Deserialize, Debug)]
pub enum Request {
    Pair { name: String, port: u16, message: Vec<u8> },
    Presence { name: String, port: u16 },
    Send(Offer),
    /// Un envoi interrompu ne reprendra pas : son début peut être effacé.
    Abandon { key: String },
    /// Un texte, suivi de son contenu en UTF-8.
    Text { bytes: u32 },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Offer {
    pub label: String,
    /// Nombre d'éléments déposés.
    pub items: u32,
    /// Nombre de fichiers et de dossiers, contenu des dossiers compris.
    pub entries: u64,
    pub bytes: u64,
    /// Empreinte de ce qui est envoyé, pour reconnaître un envoi interrompu.
    pub key: String,
    /// Reprise automatique après une coupure, et non un nouveau dépôt.
    pub resume: bool,
}

#[derive(Serialize, Deserialize, Debug)]
pub enum Reply {
    Welcome { name: String },
    PairMessage(Vec<u8>),
    PairConfirm { tag: Vec<u8>, name: String },
    /// `entries` éléments sont déjà là en entier, puis `offset` octets du suivant.
    Ready { known: bool, entries: u64, offset: u64 },
    Done,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Entry {
    /// Numéro de l'élément déposé dont dépend cette entrée.
    pub item: u32,
    /// Chemin, élément compris, un nom par niveau.
    pub path: Vec<String>,
    pub kind: EntryKind,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum EntryKind {
    Dir,
    /// `modified` : secondes depuis 1970.
    File { size: u64, modified: Option<u64> },
}

pub fn encode(kind: Kind, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(5 + payload.len());
    v.push(kind as u8);
    v.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    v.extend_from_slice(payload);
    v
}

pub fn encode_json<T: Serialize>(kind: Kind, value: &T) -> Vec<u8> {
    encode(kind, &serde_json::to_vec(value).expect("sérialisable"))
}

pub async fn write<W: AsyncWrite + Unpin>(w: &mut W, bytes: &[u8]) -> Result<()> {
    w.write_all(bytes).await.map_err(|_| Error::Disconnected)?;
    w.flush().await.map_err(|_| Error::Disconnected)
}

pub async fn send<W: AsyncWrite + Unpin, T: Serialize>(w: &mut W, value: &T) -> Result<()> {
    write(w, &encode_json(Kind::Json, value)).await
}

pub async fn read<R: AsyncRead + Unpin>(r: &mut R, max: usize) -> Result<Frame> {
    let mut head = [0; 5];
    r.read_exact(&mut head).await.map_err(|_| Error::Disconnected)?;
    let kind = Kind::from(head[0])?;
    let len = u32::from_be_bytes(head[1..].try_into().expect("4 octets")) as usize;
    if len > max {
        return Err(Error::Protocol);
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).await.map_err(|_| Error::Disconnected)?;
    Ok((kind, body))
}

pub fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|_| Error::Protocol)
}

/// Attend un message précis ; une erreur envoyée par l'autre côté est propagée.
pub async fn expect<R: AsyncRead + Unpin, T: DeserializeOwned>(r: &mut R, max: usize) -> Result<T> {
    match read(r, max).await? {
        (Kind::Json, body) => parse(&body),
        (Kind::Fault, body) => Err(remote_fault(&body)),
        _ => Err(Error::Protocol),
    }
}

/// Une annulation là-bas se raconte autrement qu'une annulation ici.
pub fn remote_fault(body: &[u8]) -> Error {
    match parse(body).unwrap_or(Error::Protocol) {
        Error::Cancelled => Error::PeerCancelled,
        e => e,
    }
}
