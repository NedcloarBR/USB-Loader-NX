use aes::Aes128;
use aes::cipher::{BlockDecrypt, KeyInit, KeyIvInit, StreamCipher, StreamCipherSeek};
use xts_mode::Xts128;

pub fn ecb_decrypt(key: &[u8; 16], data: &mut [u8]) {
    let cipher = Aes128::new(key.into());
    for block in data.as_chunks_mut::<16>().0 {
        cipher.decrypt_block(block.as_mut_slice().into());
    }
}

/// AES-128-XTS with the Nintendo tweak: the sector number as a big-endian 128-bit value.
pub fn xts_decrypt(key: &[u8; 32], data: &mut [u8], sector_size: usize, first_sector: u128) {
    let xts = Xts128::new(Aes128::new(key[..16].into()), Aes128::new(key[16..].into()));
    xts.decrypt_area(data, sector_size, first_sector, u128::to_be_bytes);
}

/// AES-128-CTR as NCA sections use it: the counter's high half from the section, the low half the offset / 16.
/// `offset` is where `data` starts in the NCA.
pub fn ctr_apply(key: &[u8; 16], counter_high: &[u8; 8], offset: u64, data: &mut [u8]) {
    let mut iv = [0u8; 16];
    iv[..8].copy_from_slice(counter_high);
    iv[8..].copy_from_slice(&(offset >> 4).to_be_bytes());
    let mut cipher = ctr::Ctr128BE::<Aes128>::new(key.into(), &iv.into());
    cipher.seek(offset & 0xF);
    cipher.apply_keystream(data);
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::BlockEncrypt;

    #[test]
    fn ctr_from_any_offset_matches_a_full_pass() {
        let key = [7u8; 16];
        let high = [1, 2, 3, 4, 5, 6, 7, 8];
        let plain: Vec<u8> = (0..200u8).collect();

        let mut whole = plain.clone();
        ctr_apply(&key, &high, 0x1000, &mut whole);
        let mut part = plain[37..150].to_vec();
        ctr_apply(&key, &high, 0x1000 + 37, &mut part);
        assert_eq!(part, whole[37..150]);

        ctr_apply(&key, &high, 0x1000, &mut whole);
        assert_eq!(whole, plain);
    }

    #[test]
    fn xts_uses_a_big_endian_tweak() {
        let key: [u8; 32] = std::array::from_fn(|i| i as u8);
        let plain = [0x5Au8; 0x400];
        let mut data = plain;
        let xts = Xts128::new(Aes128::new(key[..16].into()), Aes128::new(key[16..].into()));
        xts.encrypt_area(&mut data, 0x200, 2, u128::to_be_bytes);
        xts_decrypt(&key, &mut data, 0x200, 2);
        assert_eq!(data, plain);

        let mut ecb = [0u8; 16];
        ecb.copy_from_slice(&plain[..16]);
        Aes128::new((&key[..16]).into()).encrypt_block((&mut ecb).into());
        ecb_decrypt(key[..16].try_into().unwrap(), &mut ecb);
        assert_eq!(ecb, plain[..16]);
    }
}
