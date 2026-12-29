//! Delta + variable-byte coding: 7 data bits per byte, low group first, high bit = more follows.

use crate::model::DocId;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    #[error("values are not sorted at index {0}")]
    NotSorted(usize),
    #[error("truncated input at byte {0}")]
    Truncated(usize),
    #[error("value overflows u32")]
    Overflow,
    #[error("count does not fit the data")]
    BadCount,
    #[error("term frequency does not match positions for doc {0}")]
    TfMismatch(DocId),
}

/// The input must be non-decreasing; the first delta is from 0.
pub fn encode_sorted(sorted: &[u32]) -> Result<Vec<u8>, CodecError> {
    let mut out = Vec::with_capacity(sorted.len());
    encode_into(&mut out, sorted)?;
    Ok(out)
}

pub fn decode_sorted(data: &[u8], count: usize) -> Result<Vec<u32>, CodecError> {
    // Every value takes at least one byte, so check before allocating.
    if count > data.len() {
        return Err(CodecError::BadCount);
    }
    decode_from(data, &mut 0, count)
}

/// Like `encode_sorted`, but the delta base restarts at 0 for every segment.
pub fn encode_segments<S: AsRef<[u32]>>(segments: &[S]) -> Result<Vec<u8>, CodecError> {
    let mut out = Vec::new();
    for segment in segments {
        encode_into(&mut out, segment.as_ref())?;
    }
    Ok(out)
}

pub fn decode_segments(data: &[u8], counts: &[usize]) -> Result<Vec<Vec<u32>>, CodecError> {
    let total = counts.iter().try_fold(0usize, |sum, &c| sum.checked_add(c));
    if total.is_none_or(|t| t > data.len()) {
        return Err(CodecError::BadCount);
    }
    let mut position = 0;
    counts
        .iter()
        .map(|&count| decode_from(data, &mut position, count))
        .collect()
}

pub fn encoded_size(value: u32) -> usize {
    (32 - (value | 1).leading_zeros()).div_ceil(7) as usize
}

fn encode_into(out: &mut Vec<u8>, sorted: &[u32]) -> Result<(), CodecError> {
    let mut previous = 0;
    for (i, &value) in sorted.iter().enumerate() {
        let mut delta = value.checked_sub(previous).ok_or(CodecError::NotSorted(i))?;
        while delta >= 0x80 {
            out.push(delta as u8 | 0x80);
            delta >>= 7;
        }
        out.push(delta as u8);
        previous = value;
    }
    Ok(())
}

fn decode_from(data: &[u8], position: &mut usize, count: usize) -> Result<Vec<u32>, CodecError> {
    let mut values = Vec::with_capacity(count);
    let mut sum = 0u32;
    for _ in 0..count {
        sum = sum
            .checked_add(read_vint(data, position)?)
            .ok_or(CodecError::Overflow)?;
        values.push(sum);
    }
    Ok(values)
}

fn read_vint(data: &[u8], position: &mut usize) -> Result<u32, CodecError> {
    let mut value = 0u32;
    for shift in (0..=28).step_by(7) {
        let &byte = data.get(*position).ok_or(CodecError::Truncated(*position))?;
        *position += 1;
        if shift == 28 && byte & 0x7F > 0x0F {
            return Err(CodecError::Overflow);
        }
        value |= u32::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(CodecError::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::java_random::JavaRandom;

    fn round_trip(values: &[u32]) -> Vec<u8> {
        let data = encode_sorted(values).unwrap();
        assert_eq!(decode_sorted(&data, values.len()).unwrap(), values);
        data
    }

    #[test]
    fn empty_and_round_trip() {
        assert!(round_trip(&[]).is_empty());
        round_trip(&[0, 3, 17, 19, 40, 1041, 5010]);
        round_trip(&[5, 5, 5]);
        assert_eq!(round_trip(&[0, 1, 2, 3, 4, 5]).len(), 6);
        round_trip(&[
            0,
            127,
            128,
            16_383,
            16_384,
            2_097_151,
            2_097_152,
            i32::MAX as u32,
            u32::MAX,
        ]);
        let ids: Vec<u32> = (0..1639).map(|i| i * 3 + i % 2).collect();
        assert!(round_trip(&ids).len() < ids.len() * 4 / 3);
    }

    #[test]
    fn random_lists_and_segments() {
        let mut random = JavaRandom::new(42);
        for _ in 0..50 {
            let mut current = 0;
            let values: Vec<u32> = (0..200)
                .map(|_| {
                    current += random.next_int(1000) as u32;
                    current
                })
                .collect();
            round_trip(&values);
        }
        let segments: Vec<Vec<u32>> = (0..200)
            .map(|_| {
                let length = random.next_int(6);
                let mut value = random.next_int(10) as u32;
                (0..length)
                    .map(|_| {
                        value += random.next_int(50) as u32;
                        value
                    })
                    .collect()
            })
            .collect();
        let counts: Vec<usize> = segments.iter().map(Vec::len).collect();
        assert_eq!(
            decode_segments(&encode_segments(&segments).unwrap(), &counts).unwrap(),
            segments
        );
    }

    #[test]
    fn segments_reset_the_delta_base() {
        let segments: [&[u32]; 4] = [&[0, 5, 9], &[100], &[], &[1, 2, 3, 400]];
        let data = encode_segments(&segments).unwrap();
        assert_eq!(decode_segments(&data, &[3, 1, 0, 4]).unwrap(), segments);
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(encode_sorted(&[5, 3]), Err(CodecError::NotSorted(1)));
        assert_eq!(encode_segments(&[[5, 3]]), Err(CodecError::NotSorted(1)));
        assert_eq!(decode_sorted(&[0x80], 1), Err(CodecError::Truncated(1)));
        assert_eq!(decode_sorted(&[1], 2), Err(CodecError::BadCount));
        assert_eq!(decode_segments(&[1], &[usize::MAX, 2]), Err(CodecError::BadCount));
        assert_eq!(decode_sorted(&[0x80; 6], 1), Err(CodecError::Overflow));
        assert_eq!(
            decode_sorted(&[0xFF, 0xFF, 0xFF, 0xFF, 0x1F], 1),
            Err(CodecError::Overflow)
        );
        assert_eq!(
            decode_sorted(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 1], 2),
            Err(CodecError::Overflow)
        );
    }

    #[test]
    fn encoded_size_edges() {
        for (value, size) in [(0, 1), (127, 1), (128, 2), (16_383, 2), (16_384, 3), (u32::MAX, 5)] {
            assert_eq!(encoded_size(value), size);
            assert_eq!(encode_sorted(&[value]).unwrap().len(), size);
        }
    }
}
