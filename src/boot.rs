use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
const IMAGE: &[u8] = include_bytes!("../v7.uf2");

fn rp2040(p: &Path) -> bool {
    fs::read_to_string(p.join("INFO_UF2.TXT"))
        .is_ok_and(|s| s.lines().any(|l| l.trim() == "Board-ID: RPI-RP2"))
}
pub fn drives() -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    let paths = fs::read_to_string("/proc/self/mountinfo")
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains(" - vfat ") || l.contains(" - msdos "))
        .filter_map(|l| l.split_whitespace().nth(4))
        .map(|s| PathBuf::from(s.replace("\\040", " ").replace("\\134", "\\")))
        .collect::<Vec<_>>();
    #[cfg(target_os = "macos")]
    let paths = fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path());
    #[cfg(windows)]
    let paths = (b'D'..=b'Z').map(|c| PathBuf::from(format!("{}:/", c as char)));
    paths.into_iter().filter(|p| rp2040(p)).collect()
}
pub fn install(p: &Path) -> io::Result<()> {
    if !rp2040(p) {
        return Err(io::Error::other("Boot drive changed"));
    }
    let mut file = fs::File::create_new(p.join("SIMP7.UF2"))?;
    file.write_all(IMAGE)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image() {
        assert!(IMAGE.len().is_multiple_of(512));
        for (i, b) in IMAGE.as_chunks::<512>().0.iter().enumerate() {
            let word = |n: usize| u32::from_le_bytes(b[n * 4..n * 4 + 4].try_into().unwrap());
            assert_eq!(
                [
                    word(0),
                    word(1),
                    word(2),
                    word(3),
                    word(4),
                    word(5),
                    word(6),
                    word(7),
                    word(127)
                ],
                [
                    0x0a324655,
                    0x9e5d5157,
                    0x2000,
                    0x10000000 + 256 * i as u32,
                    256,
                    i as u32,
                    (IMAGE.len() / 512) as u32,
                    0xe48bff56,
                    0x0ab16f30
                ]
            );
        }
    }
    #[test]
    fn mock_drive() {
        let p = std::env::temp_dir().join(format!("simpsdr-test-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        fs::write(p.join("INFO_UF2.TXT"), "Board-ID: RPI-RP2350").unwrap();
        assert!(install(&p).is_err());
        fs::write(p.join("INFO_UF2.TXT"), "Board-ID: RPI-RP2\r\n").unwrap();
        install(&p).unwrap();
        assert_eq!(fs::read(p.join("SIMP7.UF2")).unwrap(), IMAGE);
        assert!(install(&p).is_err());
        fs::remove_dir_all(p).unwrap();
    }
}
