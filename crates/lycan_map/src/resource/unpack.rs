//! Unpacks what the game has packed with LZ4.

use lz4_flex::block::decompress_into;

use crate::error::Error;

/// Is the most by which LZ4 can shrink something, so a larger size can only be wrong.
const MOST_PACKED: usize = 255;

/// Unpacks LZ4 to a known size.
pub(crate) fn unpack(packed: &[u8], size: usize) -> Result<Vec<u8>, Error> {
    if size > packed.len().saturating_mul(MOST_PACKED) {
        return Err(Error::Unknown("packed part"));
    }
    let mut unpacked = vec![0; size];
    match decompress_into(packed, &mut unpacked) {
        Ok(length) if length == size => Ok(unpacked),
        _ => Err(Error::Unknown("packed part")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_only_to_the_right_size() {
        let packed = lz4_flex::block::compress(&[7; 100]);
        assert_eq!(unpack(&packed, 100).unwrap(), [7; 100]);
        assert!(unpack(&packed, 101).is_err());
        assert!(unpack(&packed, usize::MAX).is_err());
    }
}
