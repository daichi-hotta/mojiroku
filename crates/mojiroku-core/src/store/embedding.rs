//! Numeric helpers for stored speaker embeddings.
//!
//! Encode vectors and compute dot products for cosine matching.

/// Encode f32 samples as a little-endian blob.
pub(super) fn f32_to_blob(v: &[f32]) -> Vec<u8> {
    let mut b = Vec::with_capacity(v.len() * 4);
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    b
}

/// Decode a little-endian blob to f32.
pub(super) fn blob_to_f32(b: &[u8]) -> Vec<f32> {
    // Ignore trailing bytes shorter than a complete f32.
    let (words, _rest) = b.as_chunks::<4>();
    words.iter().map(|w| f32::from_le_bytes(*w)).collect()
}

/// Dot product, equal to cosine for unit vectors.
pub(super) fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Normalize the mean person vector. Return empty on empty input.
pub(super) fn l2_mean(vecs: &[Vec<f32>]) -> Vec<f32> {
    let Some(first) = vecs.first() else {
        return Vec::new();
    };
    let dim = first.len();
    let mut acc = vec![0.0f32; dim];
    for v in vecs {
        for (a, x) in acc.iter_mut().zip(v) {
            *a += x;
        }
    }
    let norm = acc.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in acc.iter_mut() {
            *x /= norm;
        }
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_roundtrip_preserves_values() {
        // Include a fractional value without approximating a known constant.
        let v = vec![0.0f32, 1.0, -1.5, std::f32::consts::PI, f32::MIN_POSITIVE];
        let back = blob_to_f32(&f32_to_blob(&v));
        assert_eq!(v, back);
        // Empty vectors round-trip unchanged.
        assert!(blob_to_f32(&f32_to_blob(&[])).is_empty());
    }

    #[test]
    fn blob_to_f32_ignores_trailing_partial_chunk() {
        // Ignore incomplete trailing bytes.
        let mut bytes = f32_to_blob(&[2.0]);
        bytes.push(0xAB); // One extra byte
        assert_eq!(blob_to_f32(&bytes), vec![2.0]);
    }

    #[test]
    fn dot_computes_inner_product() {
        assert_eq!(dot(&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.0]), 32.0); // 4 + 10 + 18
                                                                   // Cosine between unit vectors.
        assert_eq!(dot(&[1.0, 0.0], &[1.0, 0.0]), 1.0);
        assert_eq!(dot(&[1.0, 0.0], &[0.0, 1.0]), 0.0);
    }

    #[test]
    fn dot_zips_to_shorter_on_dimension_mismatch() {
        // zip stops at the shorter vector. Storage checks dimensions first.
        assert_eq!(dot(&[1.0, 2.0, 99.0], &[3.0, 4.0]), 11.0); // 3 + 8
    }

    #[test]
    fn l2_mean_normalizes_centroid() {
        // Normalize the sum of [3,0] and [0,0].
        let c = l2_mean(&[vec![3.0, 0.0], vec![0.0, 0.0]]);
        assert_eq!(c, vec![1.0, 0.0]);
        // Normalize even a single vector.
        assert_eq!(l2_mean(&[vec![0.0, 4.0]]), vec![0.0, 1.0]);
    }

    #[test]
    fn l2_mean_edge_cases() {
        // Empty input stays empty.
        assert!(l2_mean(&[]).is_empty());
        // Leave zero vectors unchanged to avoid NaN.
        assert_eq!(l2_mean(&[vec![0.0, 0.0, 0.0]]), vec![0.0, 0.0, 0.0]);
    }
}
