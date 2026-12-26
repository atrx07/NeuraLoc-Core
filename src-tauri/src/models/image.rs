use std::{collections::HashSet, fs::File, io::Read};

use safetensors::tensor::{Metadata, TensorInfo};
use serde::{
    de::{self, MapAccess, Visitor},
    Deserializer, Serialize,
};

use super::{path_grants::GrantedModelFile, VerificationState};
use crate::errors::{AppError, AppResult};

const MAX_HEADER: u64 = 4 * 1024 * 1024;
const MAX_TENSORS: usize = 16_384;
const INPUT: &str = "model.diffusion_model.input_blocks.0.0.weight";
const OUTPUT: &str = "model.diffusion_model.out.2.weight";
const VAE: &str = "first_stage_model.decoder.conv_out.weight";
const CLIP: &str = "cond_stage_model.transformer.text_model.embeddings.position_embedding.weight";
const XL_CLIP: &str =
    "conditioner.embedders.0.transformer.text_model.embeddings.position_embedding.weight";
const XL_OPEN_CLIP: &str = "conditioner.embedders.1.model.positional_embedding";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageCheckpoint {
    pub id: String,
    pub display_name: String,
    pub path: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub family: String,
    pub tensor_count: u32,
    pub verification_state: VerificationState,
    pub verification_error: Option<String>,
}

pub(super) struct Inspection {
    pub family: &'static str,
    pub tensor_count: u32,
    pub expanded_bytes: u64,
}

// Reject duplicate tensor names before the parser can collapse them into a map.
// Ignore untrusted descriptive metadata entirely; it never determines compatibility.
struct Header;
impl<'de> Visitor<'de> for Header {
    type Value = (Metadata, u32, u64);
    fn expecting(&self, fmt: &mut std::fmt::Formatter) -> std::fmt::Result {
        fmt.write_str("a safetensors header")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut names = HashSet::new();
        let mut tensors = Vec::new();
        let mut expanded_bytes = 0u64;
        while let Some(name) = map.next_key::<String>()? {
            if name.is_empty() || name.len() > 1024 || !names.insert(name.clone()) {
                return Err(de::Error::custom("invalid or duplicate tensor name"));
            }
            if name == "__metadata__" {
                map.next_value::<std::collections::HashMap<String, String>>()?;
                continue;
            }
            if tensors.len() >= MAX_TENSORS {
                return Err(de::Error::custom("too many tensors"));
            }
            let info = map.next_value::<TensorInfo>()?;
            if info.shape.len() > 8 || info.shape.contains(&0) {
                return Err(de::Error::custom("unsupported tensor shape"));
            }
            // Plan for a full float32 copy even when the stored weights are smaller.
            let bytes = info
                .shape
                .iter()
                .try_fold(4u64, |n, &d| n.checked_mul(d as u64));
            expanded_bytes = bytes
                .and_then(|n| expanded_bytes.checked_add(n))
                .ok_or_else(|| de::Error::custom("expanded tensor size overflow"))?;
            tensors.push((name, info));
        }
        tensors.sort_unstable_by_key(|(_, tensor)| tensor.data_offsets);
        let count = tensors.len() as u32;
        Ok((
            Metadata::new(None, tensors).map_err(de::Error::custom)?,
            count,
            expanded_bytes,
        ))
    }
}

pub(super) fn inspect(file: &GrantedModelFile) -> AppResult<Inspection> {
    let mut reader = File::open(&file.canonical_path)?;
    inspect_header(&mut reader, file.size_bytes)
}

pub(super) fn inspect_header(reader: &mut impl Read, size: u64) -> AppResult<Inspection> {
    let invalid = || {
        AppError::InvalidImage("Invalid or incomplete safetensors header or tensor layout.".into())
    };
    let mut prefix = [0; 8];
    reader.read_exact(&mut prefix).map_err(|_| invalid())?;
    let len = u64::from_le_bytes(prefix);
    if !(2..=MAX_HEADER).contains(&len) || len + 8 >= size {
        return Err(AppError::InvalidImage(
            "Expected a safetensors header of at most 4 MiB followed by tensor data.".into(),
        ));
    }
    let mut bytes = vec![0; len as usize];
    reader.read_exact(&mut bytes).map_err(|_| invalid())?;
    if bytes[0] != b'{' {
        return Err(invalid());
    }
    let mut json = serde_json::Deserializer::from_slice(&bytes);
    let (metadata, tensor_count, expanded_bytes) =
        json.deserialize_map(Header).map_err(|_| invalid())?;
    json.end().map_err(|_| invalid())?;
    if metadata.data_len() as u64 != size - 8 - len {
        return Err(invalid());
    }

    let shape = |name: &str| metadata.info(name).map(|tensor| tensor.shape.as_slice());
    if !matches!(shape(INPUT), Some([320, 4, 3, 3]))
        || !matches!(shape(OUTPUT), Some([4, 320, 3, 3]))
        || !matches!(shape(VAE), Some([3, 128, 3, 3]))
    {
        return Err(AppError::InvalidImage("Expected a single-file SD 1.x or SDXL base checkpoint with a denoiser and VAE. Adapters and standalone components are not supported.".into()));
    }
    let family = match (shape(CLIP), shape(XL_CLIP), shape(XL_OPEN_CLIP)) {
        (Some([77, 768]), None, None) => "SD 1.x",
        (None, Some([77, 768]), Some([77, 1280])) => "SDXL base",
        _ => {
            return Err(AppError::InvalidImage(
                "Missing or unsupported text encoders. Choose SD 1.x or SDXL base.".into(),
            ))
        }
    };
    Ok(Inspection {
        family,
        tensor_count,
        expanded_bytes,
    })
}

#[cfg(test)]
pub(super) fn fixture(xl: bool) -> (Vec<u8>, u64) {
    let mut shapes: Vec<(&str, &[usize])> = vec![
        (INPUT, &[320, 4, 3, 3]),
        (OUTPUT, &[4, 320, 3, 3]),
        (VAE, &[3, 128, 3, 3]),
        (if xl { XL_CLIP } else { CLIP }, &[77, 768]),
    ];
    if xl {
        shapes.push((XL_OPEN_CLIP, &[77, 1280]));
    }
    let mut end = 0u64;
    let mut header = serde_json::json!({"__metadata__":{"name":"untrusted"}});
    for (name, shape) in shapes {
        let start = end;
        end += shape.iter().product::<usize>() as u64 * 2;
        header[name] = serde_json::json!({"dtype":"F16","shape":shape,"data_offsets":[start,end]});
    }
    let bytes = serde_json::to_vec(&header).unwrap();
    let mut prefix = (bytes.len() as u64).to_le_bytes().to_vec();
    prefix.extend(bytes);
    let size = prefix.len() as u64 + end;
    (prefix, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_layout_without_reading_tensor_bytes() {
        for (xl, family) in [(false, "SD 1.x"), (true, "SDXL base")] {
            let (prefix, size) = fixture(xl);
            let model = inspect_header(&mut prefix.as_slice(), size).unwrap();
            assert_eq!(model.family, family);
            assert_eq!(model.expanded_bytes, (size - prefix.len() as u64) * 2);
            assert_eq!(model.tensor_count, if xl { 5 } else { 4 });
            for wrong in [size - 1, size + 1] {
                assert!(inspect_header(&mut prefix.as_slice(), wrong).is_err());
            }
        }
    }

    #[test]
    fn rejects_oversize_truncated_and_ambiguous_headers() {
        for len in [0, MAX_HEADER + 1, u64::MAX] {
            assert!(inspect_header(&mut len.to_le_bytes().as_slice(), u64::MAX).is_err());
        }
        let (prefix, size) = fixture(false);
        assert!(inspect_header(&mut &prefix[..32], size).is_err());
        let mut header = serde_json::from_slice::<serde_json::Value>(&prefix[8..]).unwrap();
        let duplicate = format!(
            r#"{{"{INPUT}":{},{}"#,
            header[INPUT],
            &header.to_string()[1..]
        );
        assert!(serde_json::Deserializer::from_str(&duplicate)
            .deserialize_map(Header)
            .is_err());
        header[INPUT]["data_offsets"] = serde_json::json!([1, 23041]);
        assert!(serde_json::Deserializer::from_str(&header.to_string())
            .deserialize_map(Header)
            .is_err());
    }

    #[test]
    fn rejects_components_and_missing_text_encoder() {
        for (xl, name) in [
            (false, INPUT),
            (false, VAE),
            (false, CLIP),
            (true, XL_OPEN_CLIP),
        ] {
            let (prefix, size) = fixture(xl);
            let header = String::from_utf8(prefix[8..].to_vec())
                .unwrap()
                .replace(name, &"x".repeat(name.len()));
            let mut edited = prefix[..8].to_vec();
            edited.extend(header.as_bytes());
            assert!(inspect_header(&mut edited.as_slice(), size).is_err());
        }
    }
}
