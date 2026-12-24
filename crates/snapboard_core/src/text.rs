//! Chuan hoa chu de tim kiem khong dau, va ham bam noi dung.

use sha2::{Digest, Sha256};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Chu thuong, bo dau tieng Viet: "Đặng Ước" -> "dang uoc".
pub fn fold(value: &str) -> String {
    value
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'đ' { 'd' } else { c })
        .collect()
}

pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Ten mac dinh cho cum ghim: dong dau co chu, cat o 40 ky tu.
pub fn title_from(content: &str) -> String {
    let line = content.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.chars().count() <= 40 {
        return line.to_owned();
    }
    let cut: String = line.chars().take(39).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bo_dau_tieng_viet() {
        assert_eq!(fold("Đường Nguyễn Huệ, Ở ĐÂY"), "duong nguyen hue, o day");
    }

    #[test]
    fn ten_cum_lay_dong_dau_co_chu() {
        assert_eq!(title_from("\n  Kính gửi anh  \nnoi dung"), "Kính gửi anh");
        assert_eq!(title_from(&"ă".repeat(60)).chars().count(), 40);
        assert_eq!(title_from("   "), "");
    }
}
