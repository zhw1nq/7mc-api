const CS2_ALNUM: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const DEFAULT_STEAM_ID: u64 = 0x0110_0001_0000_0000;

fn r_alnum(ch: u8) -> Option<u128> {
    CS2_ALNUM
        .iter()
        .position(|item| *item == ch)
        .map(|idx| idx as u128)
}

const MD5_K: [u32; 64] = [
    0xd76a_a478,
    0xe8c7_b756,
    0x2420_70db,
    0xc1bd_ceee,
    0xf57c_0faf,
    0x4787_c62a,
    0xa830_4613,
    0xfd46_9501,
    0x6980_98d8,
    0x8b44_f7af,
    0xffff_5bb1,
    0x895c_d7be,
    0x6b90_1122,
    0xfd98_7193,
    0xa679_438e,
    0x49b4_0821,
    0xf61e_2562,
    0xc040_b340,
    0x265e_5a51,
    0xe9b6_c7aa,
    0xd62f_105d,
    0x0244_1453,
    0xd8a1_e681,
    0xe7d3_fbc8,
    0x21e1_cde6,
    0xc337_07d6,
    0xf4d5_0d87,
    0x455a_14ed,
    0xa9e3_e905,
    0xfcef_a3f8,
    0x676f_02d9,
    0x8d2a_4c8a,
    0xfffa_3942,
    0x8771_f681,
    0x6d9d_6122,
    0xfde5_380c,
    0xa4be_ea44,
    0x4bde_cfa9,
    0xf6bb_4b60,
    0xbebf_bc70,
    0x289b_7ec6,
    0xeaa1_27fa,
    0xd4ef_3085,
    0x0488_1d05,
    0xd9d4_d039,
    0xe6db_99e5,
    0x1fa2_7cf8,
    0xc4ac_5665,
    0xf429_2244,
    0x432a_ff97,
    0xab94_23a7,
    0xfc93_a039,
    0x655b_59c3,
    0x8f0c_cc92,
    0xffef_f47d,
    0x8584_5dd1,
    0x6fa8_7e4f,
    0xfe2c_e6e0,
    0xa301_4314,
    0x4e08_11a1,
    0xf753_7e82,
    0xbd3a_f235,
    0x2ad7_d2bb,
    0xeb86_d391,
];

const MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

fn md5_prefix_4bytes(input: [u8; 8]) -> [u8; 4] {
    let mut words = [0u32; 16];
    words[0] = u32::from_le_bytes([input[0], input[1], input[2], input[3]]);
    words[1] = u32::from_le_bytes([input[4], input[5], input[6], input[7]]);
    words[2] = 0x80;
    words[14] = 64;

    let mut reg_a: u32 = 0x6745_2301;
    let mut reg_b: u32 = 0xefcd_ab89;
    let mut reg_c: u32 = 0x98ba_dcfe;
    let mut reg_d: u32 = 0x1032_5476;

    for round in 0..64 {
        let (mixed, word_idx) = if round < 16 {
            ((reg_b & reg_c) | (!reg_b & reg_d), round)
        } else if round < 32 {
            ((reg_d & reg_b) | (!reg_d & reg_c), (5 * round + 1) % 16)
        } else if round < 48 {
            (reg_b ^ reg_c ^ reg_d, (3 * round + 5) % 16)
        } else {
            (reg_c ^ (reg_b | !reg_d), (7 * round) % 16)
        };

        let temp = reg_d;
        reg_d = reg_c;
        reg_c = reg_b;
        let sum = reg_a
            .wrapping_add(mixed)
            .wrapping_add(MD5_K[round])
            .wrapping_add(words[word_idx]);
        reg_b = reg_b.wrapping_add(sum.rotate_left(MD5_S[round]));
        reg_a = temp;
    }

    reg_a.wrapping_add(0x6745_2301).to_le_bytes()
}

fn swap_u64_bytes(value: u128) -> u128 {
    let low64 = u64::try_from(value & u128::from(u64::MAX)).unwrap_or(0);
    u128::from(low64.swap_bytes())
}

fn b32_cs2(input: u128) -> String {
    let mut remaining = swap_u64_bytes(input);
    let mut out = String::with_capacity(15);
    for i in 0..13 {
        if i == 4 || i == 9 {
            out.push('-');
        }
        let idx = usize::try_from(remaining & 0x1f).unwrap_or(0);
        out.push(char::from(CS2_ALNUM[idx]));
        remaining >>= 5;
    }
    out
}

fn rb32_cs2(input: &str) -> u128 {
    let mut decoded = 0u128;
    let mut chars = input.as_bytes();
    for i in 0..13 {
        if i == 4 || i == 9 {
            if chars.is_empty() {
                return 0;
            }
            chars = &chars[1..];
        }
        let Some(&first) = chars.first() else {
            return 0;
        };
        let Some(val) = r_alnum(first) else {
            return 0;
        };
        decoded |= val << (5 * i);
        chars = &chars[1..];
    }
    swap_u64_bytes(decoded)
}

fn hash_steam_id_cs2(steam_id: u128) -> u128 {
    let account_id = u64::try_from(steam_id & 0xffff_ffff).unwrap_or(0);
    let strange = account_id | 0x4353_474f_0000_0000;
    let prefix = md5_prefix_4bytes(strange.to_le_bytes());
    u128::from(u32::from_le_bytes(prefix))
}

fn encode_packed(steam_id: u128) -> u128 {
    let mut remaining = steam_id;
    let checksum = hash_steam_id_cs2(remaining);
    let mut packed = 0u128;

    for i in 0..8u32 {
        let id_nibble = remaining & 0xf;
        remaining >>= 4;

        let hash_nibble = (checksum >> i) & 1;
        let shifted_nibble = (packed << 4) | id_nibble;

        packed = ((packed >> 28) << 32) | shifted_nibble;
        packed = ((packed >> 31) << 32) | ((shifted_nibble << 1) | hash_nibble);
    }

    packed
}

pub fn compute_cs2_friend_code(steam_id64: &str) -> String {
    let Ok(steam_id) = steam_id64.trim().parse::<u128>() else {
        return String::new();
    };

    let code = b32_cs2(encode_packed(steam_id));
    if let Some(stripped) = code.strip_prefix("AAAA-") {
        stripped.to_owned()
    } else {
        code
    }
}

pub fn resolve_cs2_friend_code(friend_code: &str) -> Option<String> {
    let normalized = friend_code.trim().to_ascii_uppercase();
    if normalized.len() != 9 && normalized.len() != 10 {
        return None;
    }

    let full_code = if normalized.starts_with("AAAA-") {
        normalized
    } else {
        format!("AAAA-{normalized}")
    };

    let mut packed = rb32_cs2(&full_code);
    let mut steam_id = 0u128;

    for _ in 0..8 {
        packed >>= 1;
        let id_nibble = packed & 0xf;
        packed >>= 4;
        steam_id = (steam_id << 4) | id_nibble;
    }

    let reencoded = b32_cs2(encode_packed(steam_id));
    if reencoded != full_code {
        return None;
    }

    let low = u64::try_from(steam_id).ok()?;
    Some((low | DEFAULT_STEAM_ID).to_string())
}

#[cfg(test)]
mod tests {
    use super::{compute_cs2_friend_code, resolve_cs2_friend_code};

    #[test]
    fn encodes_and_decodes_cs2_friend_code() {
        let steam_id64 = "76561198028175941";
        let code = compute_cs2_friend_code(steam_id64);
        assert_ne!(code, "");
        assert_eq!(code.len(), 10);
        assert_eq!(resolve_cs2_friend_code(&code).as_deref(), Some(steam_id64));
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert_eq!(compute_cs2_friend_code("not-a-number"), "");
        assert_eq!(resolve_cs2_friend_code("INVALID-CODE"), None);
        assert_eq!(resolve_cs2_friend_code(""), None);
        assert_eq!(resolve_cs2_friend_code("123"), None);
    }
}
