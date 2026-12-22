//! Minimal pure-Rust ISO/IEC 18004 QR Code encoder (Version 3-L / 4-L, Byte mode).
//! Zero external crates; generates scannable QR matrices for `twitch.tv/activate` URLs.

/// Encoded QR code matrix (`size x size`, row-major, `true` = dark module).
#[derive(Debug, Clone)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }
}

/// Encodes an ASCII/UTF-8 URL (up to 78 bytes) into a scannable QR Code (Level L).
pub fn encode_qr(text: &str) -> QrMatrix {
    let bytes = text.as_bytes();
    // Version 3-L: size 29, 55 data codewords (max 53 bytes), 15 EC codewords
    // Version 4-L: size 33, 80 data codewords (max 78 bytes), 20 EC codewords
    let (ver, size, data_cw, ec_cw, align_pos): (usize, usize, usize, usize, usize) =
        if bytes.len() <= 53 {
            (3, 29, 55, 15, 22)
        } else {
            (4, 33, 80, 20, 26)
        };
    let _ = ver;

    // 1. Build bit stream: Mode 0100 (Byte), 8-bit length, payload, terminator, pad bytes
    let mut bits: Vec<bool> = Vec::with_capacity(data_cw * 8);
    push_bits(&mut bits, 0b0100, 4);
    let payload_len = bytes.len().min(data_cw - 2);
    push_bits(&mut bits, payload_len as u32, 8);
    for &b in &bytes[..payload_len] {
        push_bits(&mut bits, b as u32, 8);
    }
    let rem = (data_cw * 8).saturating_sub(bits.len());
    push_bits(&mut bits, 0, rem.min(4));
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut codewords = Vec::with_capacity(data_cw + ec_cw);
    for chunk in bits.chunks(8) {
        let mut b = 0u8;
        for &bit in chunk {
            b = (b << 1) | u8::from(bit);
        }
        codewords.push(b);
    }
    let pads = [0xECu8, 0x11u8];
    let mut pi = 0usize;
    while codewords.len() < data_cw {
        codewords.push(pads[pi & 1]);
        pi += 1;
    }

    // 2. Reed-Solomon ECC over GF(256) with primitive polynomial 0x11D
    let ecc = rs_remainder(&codewords, ec_cw);
    codewords.extend_from_slice(&ecc);

    // 3. Place function patterns
    let mut modules = vec![false; size * size];
    let mut is_fn = vec![false; size * size];

    place_finder(&mut modules, &mut is_fn, size, 0, 0);
    place_finder(&mut modules, &mut is_fn, size, size - 7, 0);
    place_finder(&mut modules, &mut is_fn, size, 0, size - 7);
    place_alignment(&mut modules, &mut is_fn, size, align_pos, align_pos);

    // Timing patterns
    for i in 8..(size - 8) {
        let dark = (i % 2) == 0;
        set_fn(&mut modules, &mut is_fn, size, i, 6, dark);
        set_fn(&mut modules, &mut is_fn, size, 6, i, dark);
    }
    // Dark module
    set_fn(&mut modules, &mut is_fn, size, 8, size - 8, true);

    // Reserve format info areas
    for i in 0..9 {
        if i != 6 {
            is_fn[8 * size + i] = true;
            is_fn[i * size + 8] = true;
        }
    }
    for i in 0..8 {
        is_fn[8 * size + (size - 1 - i)] = true;
    }
    for i in 0..7 {
        is_fn[(size - 1 - i) * size + 8] = true;
    }

    // 4. Place data + ECC bits in standard upward/downward zigzag
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut col = size as isize - 1;
    let mut upward = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..size {
            let row = if upward { size - 1 - step } else { step };
            for dx in 0..2 {
                let x = (col - dx) as usize;
                let idx = row * size + x;
                if !is_fn[idx] {
                    let bit = if bit_idx < total_bits {
                        ((codewords[bit_idx >> 3] >> (7 - (bit_idx & 7))) & 1) != 0
                    } else {
                        false
                    };
                    bit_idx += 1;
                    // Mask pattern 0: (row + x) % 2 == 0
                    let masked = bit ^ (((row + x) & 1) == 0);
                    modules[idx] = masked;
                }
            }
        }
        upward = !upward;
        col -= 2;
    }

    // 5. Write format info for ECC Level L (01) + Mask 0 (000) -> 15-bit BCH + XOR 0x5412 = 0x77C4
    let fmt: u16 = 0x77C4;
    for i in 0..6 {
        let b = ((fmt >> (14 - i)) & 1) != 0;
        modules[8 * size + i] = b;
        modules[(size - 1 - i) * size + 8] = b;
    }
    modules[8 * size + 7] = ((fmt >> 8) & 1) != 0;
    modules[8 * size + 8] = ((fmt >> 7) & 1) != 0;
    modules[7 * size + 8] = ((fmt >> 6) & 1) != 0;
    for i in 0..6 {
        let b = ((fmt >> (5 - i)) & 1) != 0;
        modules[(5 - i) * size + 8] = b;
    }
    for i in 0..8 {
        let b = ((fmt >> (7 - i)) & 1) != 0;
        modules[8 * size + (size - 8 + i)] = b;
    }
    modules[(size - 7) * size + 8] = ((fmt >> 8) & 1) != 0;

    QrMatrix { size, modules }
}

fn push_bits(out: &mut Vec<bool>, val: u32, count: usize) {
    for i in (0..count).rev() {
        out.push(((val >> i) & 1) != 0);
    }
}

fn set_fn(modules: &mut [bool], is_fn: &mut [bool], size: usize, x: usize, y: usize, dark: bool) {
    modules[y * size + x] = dark;
    is_fn[y * size + x] = true;
}

fn place_finder(modules: &mut [bool], is_fn: &mut [bool], size: usize, x0: usize, y0: usize) {
    for dy in -1isize..=7 {
        for dx in -1isize..=7 {
            let x = x0 as isize + dx;
            let y = y0 as isize + dy;
            if x < 0 || y < 0 || x >= size as isize || y >= size as isize {
                continue;
            }
            let dark = (0..=6).contains(&dx)
                && (0..=6).contains(&dy)
                && (dx == 0 || dx == 6 || dy == 0 || dy == 6 || ((2..=4).contains(&dx) && (2..=4).contains(&dy)));
            set_fn(modules, is_fn, size, x as usize, y as usize, dark);
        }
    }
}

fn place_alignment(modules: &mut [bool], is_fn: &mut [bool], size: usize, cx: usize, cy: usize) {
    for dy in -2isize..=2 {
        for dx in -2isize..=2 {
            let x = (cx as isize + dx) as usize;
            let y = (cy as isize + dy) as usize;
            let dark = dx.abs().max(dy.abs()) != 1;
            set_fn(modules, is_fn, size, x, y, dark);
        }
    }
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            r ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    r
}

fn rs_remainder(data: &[u8], ec_len: usize) -> Vec<u8> {
    let mut gen = vec![0u8; ec_len + 1];
    gen[0] = 1;
    let mut root = 1u8;
    for i in 0..ec_len {
        for j in (1..=i + 1).rev() {
            gen[j] = gen[j - 1] ^ gf_mul(gen[j], root);
        }
        gen[0] = gf_mul(gen[0], root);
        root = gf_mul(root, 2);
    }
    // Reverse generator coefficients so gen[0] is highest degree x^ec_len
    gen.reverse();
    let mut rem = vec![0u8; ec_len];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        rem[ec_len - 1] = 0;
        for j in 0..ec_len {
            rem[j] ^= gf_mul(gen[j + 1], factor);
        }
    }
    rem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_twitch_activate_qr() {
        let qr = encode_qr("https://www.twitch.tv/activate");
        assert_eq!(qr.size, 29);
        assert!(qr.get(0, 0));
        assert!(qr.get(3, 3));
        assert!(!qr.get(1, 1));
        assert!(qr.get(8, qr.size - 8));
    }
}
