//! On-disk posting list: delta/VByte arrays. Term frequencies are not stored.

use serde::{Deserialize, Serialize};

use super::posting::Posting;
use super::vbyte::{self, CodecError};

/// Byte arrays as padded base64, like Jackson's `byte[]`.
pub(super) mod b64 {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        STANDARD.decode(String::deserialize(d)?).map_err(D::Error::custom)
    }
}

/// On-disk posting list. Serialize as camelCase with base64 byte arrays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressedPostings {
    pub count: usize,
    #[serde(with = "b64")]
    pub doc_ids: Vec<u8>,
    #[serde(with = "b64")]
    pub offsets: Vec<u8>,
    #[serde(with = "b64")]
    pub positions: Vec<u8>,
}

impl CompressedPostings {
    pub fn of(postings: &[Posting]) -> Result<Self, CodecError> {
        if postings.is_empty() {
            return Ok(Self::default());
        }
        let mut doc_ids = Vec::with_capacity(postings.len());
        let mut offsets = Vec::with_capacity(postings.len() + 1);
        let mut running = 0u32;
        offsets.push(0);
        for posting in postings {
            if posting.term_frequency as usize != posting.positions.len() {
                return Err(CodecError::TfMismatch(posting.doc_id));
            }
            doc_ids.push(posting.doc_id);
            running = running
                .checked_add(posting.term_frequency)
                .ok_or(CodecError::Overflow)?;
            offsets.push(running);
        }
        let segments: Vec<&[u32]> = postings.iter().map(|p| p.positions.as_slice()).collect();
        Ok(Self {
            count: postings.len(),
            doc_ids: vbyte::encode_sorted(&doc_ids)?,
            offsets: vbyte::encode_sorted(&offsets)?,
            positions: vbyte::encode_segments(&segments)?,
        })
    }

    pub fn to_postings(&self) -> Result<Vec<Posting>, CodecError> {
        if self.count == 0 {
            return Ok(Vec::new());
        }
        // Rejects an absurd `count` before `count + 1` is computed.
        let ids = vbyte::decode_sorted(&self.doc_ids, self.count)?;
        let offsets = vbyte::decode_sorted(&self.offsets, self.count + 1)?;
        let sizes: Vec<usize> = offsets.windows(2).map(|w| (w[1] - w[0]) as usize).collect();
        let segments = vbyte::decode_segments(&self.positions, &sizes)?;
        Ok(ids
            .into_iter()
            .zip(segments)
            .map(|(id, positions)| Posting::new(id, positions))
            .collect())
    }

    pub fn total_bytes(&self) -> usize {
        self.doc_ids.len() + self.offsets.len() + self.positions.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::java_random::JavaRandom;

    fn posting(doc_id: u32, positions: &[u32]) -> Posting {
        Posting::new(doc_id, positions.to_vec())
    }

    fn round_trip(postings: &[Posting]) -> CompressedPostings {
        let compressed = CompressedPostings::of(postings).unwrap();
        assert_eq!(compressed.to_postings().unwrap(), postings);
        compressed
    }

    #[test]
    fn hand_worked_example_and_json() {
        let c = round_trip(&[posting(3, &[5, 9]), posting(17, &[0]), posting(19, &[2, 7, 40])]);
        assert_eq!((c.doc_ids.len(), c.offsets.len(), c.positions.len()), (3, 4, 6));
        assert_eq!(c.total_bytes(), 13);
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.starts_with(r#"{"count":3,"docIds":"Aw4C","offsets":"#), "{json}");
        assert_eq!(serde_json::from_str::<CompressedPostings>(&json).unwrap(), c);
    }

    #[test]
    fn edge_cases() {
        assert_eq!(round_trip(&[]).total_bytes(), 0);
        round_trip(&[posting(0, &[]), posting(5, &[]), posting(9, &[1])]);
        round_trip(&[posting(0, &[100]), posting(1, &[1])]);
        let far = [
            posting(0, &[0]),
            posting(1_000_000, &[999_999]),
            posting(2_000_000_000, &[3]),
        ];
        assert!(round_trip(&far).doc_ids.len() > 3);
    }

    #[test]
    fn term_frequency_mismatch_names_the_doc() {
        let broken = [Posting {
            doc_id: 7,
            term_frequency: 99,
            positions: vec![1, 2],
        }];
        let error = CompressedPostings::of(&broken).unwrap_err();
        assert!(error.to_string().contains('7'));
    }

    #[test]
    fn corrupt_count_is_an_error() {
        let mut c = round_trip(&[posting(1, &[1])]);
        c.count = usize::MAX;
        assert_eq!(c.to_postings(), Err(CodecError::BadCount));
    }

    #[test]
    fn random_lists() {
        let mut random = JavaRandom::new(20260731);
        for _ in 0..200 {
            let count = random.next_int(40);
            let mut doc_id = random.next_int(5) as u32;
            let postings: Vec<Posting> = (0..count)
                .map(|_| {
                    let frequency = random.next_int(6);
                    let mut position = random.next_int(3) as u32;
                    let positions = (0..frequency)
                        .map(|_| {
                            let current = position;
                            position += 1 + random.next_int(500) as u32;
                            current
                        })
                        .collect();
                    let result = Posting::new(doc_id, positions);
                    doc_id += 1 + random.next_int(1000) as u32;
                    result
                })
                .collect();
            round_trip(&postings);
        }
    }
}
