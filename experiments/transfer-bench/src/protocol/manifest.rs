//! Existing SendNear v1 length-prefixed JSON manifest, with typed validation.
use crate::domain::manifest::{Manifest, ManifestEntry};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const MAX_FRAME: usize = 131_072;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WireEntry {
    name: String,
    size: u64,
    hash: String,
}

pub(crate) fn decode(bytes: &[u8]) -> crate::Result<Manifest> {
    if bytes.is_empty() || bytes.len() > MAX_FRAME {
        return Err("invalid manifest size".into());
    }
    let wire: Vec<WireEntry> =
        serde_json::from_slice(bytes).map_err(|_| "invalid manifest schema")?;
    crate::domain::manifest::validate_count(wire.len())?;
    let files = wire
        .into_iter()
        .map(|entry| {
            let hash = blake3::Hash::from_hex(&entry.hash).map_err(|_| "invalid file digest")?;
            Ok(ManifestEntry {
                name: entry.name,
                size: entry.size,
                hash: *hash.as_bytes(),
            })
        })
        .collect::<crate::Result<Vec<_>>>()?;
    Ok(Manifest::new(files)?)
}

pub(crate) fn encode(manifest: &Manifest) -> crate::Result<Vec<u8>> {
    let wire: Vec<WireEntry> = manifest
        .files()
        .iter()
        .map(|entry| WireEntry {
            name: entry.name.clone(),
            size: entry.size,
            hash: blake3::Hash::from_bytes(entry.hash).to_hex().to_string(),
        })
        .collect();
    let bytes = serde_json::to_vec(&wire)?;
    if bytes.len() > MAX_FRAME {
        return Err("manifest too large".into());
    }
    Ok(bytes)
}

pub(crate) async fn write<W: AsyncWrite + Unpin>(
    writer: &mut W,
    manifest: &Manifest,
) -> crate::Result<()> {
    let bytes = encode(manifest)?;
    writer.write_u32(bytes.len() as u32).await?;
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

pub(crate) async fn read<R: AsyncRead + Unpin>(reader: &mut R) -> crate::Result<Manifest> {
    let length = reader.read_u32().await? as usize;
    if !(1..=MAX_FRAME).contains(&length) {
        return Err("invalid manifest size".into());
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).await?;
    decode(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compatible_v1_roundtrip() {
        let old = json!([{"name":"folder/empty.txt","size":0,"hash":"00".repeat(32)}]);
        let manifest = decode(&serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(manifest.total(), 0);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&manifest).unwrap()).unwrap(),
            old
        );
    }

    #[test]
    fn rejects_malformed_or_ambiguous_fields() {
        let hash = "00".repeat(32);
        let invalid = [
            format!(r#"[{{"name":"x","size":0,"size":1,"hash":"{hash}"}}]"#),
            format!(r#"[{{"name":"x","size":-1,"hash":"{hash}"}}]"#),
            format!(r#"[{{"name":"x","size":"0","hash":"{hash}"}}]"#),
            format!(r#"[{{"name":"x","size":0,"hash":"{hash}","path":"elsewhere"}}]"#),
            r#"[{"name":"x","size":0,"hash":"bad"}]"#.into(),
            r#"[{"name":"x","size":0}]"#.into(),
            "null".into(),
            "[]".into(),
        ];
        for input in invalid {
            assert!(decode(input.as_bytes()).is_err(), "{input}");
        }
        assert!(decode(&vec![b' '; MAX_FRAME + 1]).is_err());
    }

    #[tokio::test]
    async fn rejects_oversized_and_truncated_frames() {
        let mut oversized = ((MAX_FRAME + 1) as u32).to_be_bytes().as_slice().to_vec();
        let mut reader = oversized.as_slice();
        assert!(read(&mut reader).await.is_err());
        oversized = vec![0, 0, 0, 5, b'['];
        let mut reader = oversized.as_slice();
        assert!(read(&mut reader).await.is_err());
    }

    #[test]
    fn larger_batch_roundtrip_and_count_ceiling() {
        let count = crate::domain::manifest::MAX_FILES;
        let files = (0..count).map(|i| ManifestEntry {
            name: format!("folder-{i:03}/file-{i:03}.bin"),
            size: 1024,
            hash: [7; 32],
        }).collect::<Vec<_>>();
        let manifest = Manifest::new(files.clone()).unwrap();
        assert_eq!(decode(&encode(&manifest).unwrap()).unwrap(), manifest);
        let mut too_many = files;
        too_many.push(ManifestEntry { name: "overflow.bin".into(), size: 0, hash: [0; 32] });
        assert!(Manifest::new(too_many).is_err());
    }

    #[tokio::test]
    async fn bounded_wire_roundtrip() {
        let manifest = Manifest::new(vec![ManifestEntry {
            name: "photo.jpg".into(),
            size: 123,
            hash: [7; 32],
        }])
        .unwrap();
        let (mut a, mut b) = tokio::io::duplex(1024);
        let (sent, received) = tokio::join!(write(&mut a, &manifest), read(&mut b));
        sent.unwrap();
        assert_eq!(received.unwrap(), manifest);
    }
}
