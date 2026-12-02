use crate::core::fs_ops::{backup_zip, copy_dir_recursive, dir_size_bytes};
use crate::models::WorldInfo;
use base64::Engine;
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::Path;

#[derive(Debug, Clone)]
pub enum NbtVal {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<NbtVal>),
    Compound(HashMap<String, NbtVal>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

struct NbtReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> NbtReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn u8(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }
    fn i16(&mut self) -> Option<i16> {
        let s = self.data.get(self.pos..self.pos + 2)?;
        self.pos += 2;
        Some(i16::from_be_bytes([s[0], s[1]]))
    }
    fn i32(&mut self) -> Option<i32> {
        let s = self.data.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(i32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn i64(&mut self) -> Option<i64> {
        let s = self.data.get(self.pos..self.pos + 8)?;
        self.pos += 8;
        Some(i64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.i32()? as u32))
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_bits(self.i64()? as u64))
    }
    fn str(&mut self) -> Option<String> {
        let len = self.i16()? as u16 as usize;
        let s = self.data.get(self.pos..self.pos + len)?;
        self.pos += len;
        Some(String::from_utf8_lossy(s).into_owned())
    }
    fn read_tag(&mut self, tag: u8) -> Option<NbtVal> {
        match tag {
            1 => Some(NbtVal::Byte(self.u8()? as i8)),
            2 => Some(NbtVal::Short(self.i16()?)),
            3 => Some(NbtVal::Int(self.i32()?)),
            4 => Some(NbtVal::Long(self.i64()?)),
            5 => Some(NbtVal::Float(self.f32()?)),
            6 => Some(NbtVal::Double(self.f64()?)),
            7 => {
                let len = self.i32()?.max(0) as usize;
                let s = self.data.get(self.pos..self.pos + len)?;
                self.pos += len;
                Some(NbtVal::ByteArray(s.to_vec()))
            }
            8 => Some(NbtVal::String(self.str()?)),
            9 => {
                let elem = self.u8()?;
                let len = self.i32()?.max(0) as usize;
                let mut list = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    list.push(self.read_tag(elem)?);
                }
                Some(NbtVal::List(list))
            }
            10 => {
                let mut map = HashMap::new();
                loop {
                    let t = self.u8()?;
                    if t == 0 {
                        break;
                    }
                    let name = self.str()?;
                    let val = self.read_tag(t)?;
                    map.insert(name, val);
                }
                Some(NbtVal::Compound(map))
            }
            11 => {
                let len = self.i32()?.max(0) as usize;
                let mut arr = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    arr.push(self.i32()?);
                }
                Some(NbtVal::IntArray(arr))
            }
            12 => {
                let len = self.i32()?.max(0) as usize;
                let mut arr = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    arr.push(self.i64()?);
                }
                Some(NbtVal::LongArray(arr))
            }
            _ => None,
        }
    }
}

pub fn parse_level_dat(bytes: &[u8]) -> Option<HashMap<String, NbtVal>> {
    let mut raw = Vec::new();
    if bytes.starts_with(&[0x1F, 0x8B]) {
        let mut gz = GzDecoder::new(Cursor::new(bytes));
        gz.read_to_end(&mut raw).ok()?;
    } else {
        raw.extend_from_slice(bytes);
    }
    let mut r = NbtReader::new(&raw);
    let root_tag = r.u8()?;
    if root_tag != 10 {
        return None;
    }
    let _root_name = r.str()?;
    match r.read_tag(10)? {
        NbtVal::Compound(mut m) => match m.remove("Data") {
            Some(NbtVal::Compound(data)) => Some(data),
            _ => Some(m),
        },
        _ => None,
    }
}

fn game_mode_name(code: i32) -> &'static str {
    match code {
        0 => "Выживание",
        1 => "Творчество",
        2 => "Приключение",
        3 => "Наблюдатель",
        _ => "Неизвестно",
    }
}

pub fn list_worlds(mc_dir: &Path) -> Vec<WorldInfo> {
    let saves = mc_dir.join("saves");
    let Ok(rd) = fs::read_dir(&saves) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let wp = ent.path();
        if !wp.is_dir() {
            continue;
        }
        let dat_path = wp.join("level.dat");
        if !dat_path.is_file() {
            continue;
        }
        let folder = ent.file_name().to_string_lossy().into_owned();
        let mut name = folder.clone();
        let mut game_mode = "Выживание".to_owned();
        let mut hardcore = false;
        let mut version_name = None;
        let mut seed = None;
        let mut last_played = None;

        if let Ok(bytes) = fs::read(&dat_path) {
            if let Some(data) = parse_level_dat(&bytes) {
                if let Some(NbtVal::String(s)) = data.get("LevelName") {
                    if !s.trim().is_empty() {
                        name = s.clone();
                    }
                }
                if let Some(NbtVal::Int(gt)) = data.get("GameType") {
                    game_mode = game_mode_name(*gt).to_owned();
                }
                if let Some(NbtVal::Byte(hc)) = data.get("hardcore") {
                    hardcore = *hc != 0;
                }
                if let Some(NbtVal::Long(lp)) = data.get("LastPlayed") {
                    last_played = Some(*lp);
                }
                if let Some(NbtVal::Compound(ver)) = data.get("Version") {
                    if let Some(NbtVal::String(vn)) = ver.get("Name") {
                        version_name = Some(vn.clone());
                    }
                }
                if let Some(NbtVal::Compound(wgs)) = data.get("WorldGenSettings") {
                    if let Some(NbtVal::Long(sd)) = wgs.get("seed") {
                        seed = Some(*sd);
                    }
                } else if let Some(NbtVal::Long(sd)) = data.get("RandomSeed") {
                    seed = Some(*sd);
                }
            }
        }

        let icon_base64 = fs::read(wp.join("icon.png"))
            .ok()
            .map(|b| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)));
        let size_mb = dir_size_bytes(&wp) as f64 / (1024.0 * 1024.0);

        out.push(WorldInfo {
            folder,
            name,
            game_mode,
            hardcore,
            version_name,
            seed,
            last_played,
            size_mb: (size_mb * 10.0).round() / 10.0,
            icon_base64,
        });
    }
    out.sort_by(|a, b| b.last_played.cmp(&a.last_played));
    out
}

pub fn backup_world(mc_dir: &Path, world_folder: &str, out_dir: &Path) -> Result<String, String> {
    let src = mc_dir.join("saves").join(world_folder);
    if !src.is_dir() {
        return Err("Мир не найден".to_owned());
    }
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let stamp = now_stamp();
    let dst = out_dir.join(format!("world-{world_folder}-{stamp}.zip"));
    let _ = backup_zip(&src, None, &dst)?;
    Ok(dst.to_string_lossy().into_owned())
}

pub fn transfer_world_to_server(
    mc_dir: &Path,
    world_folder: &str,
    server_dir: &Path,
) -> Result<(), String> {
    let src = mc_dir.join("saves").join(world_folder);
    if !src.is_dir() {
        return Err("Папка мира не найдена".to_owned());
    }
    let dst = server_dir.join("world");
    if dst.exists() {
        let old = server_dir.join(format!("world-old-{}", now_stamp()));
        fs::rename(&dst, &old).map_err(|e| format!("Не переименовать старый world/: {e}"))?;
    }
    copy_dir_recursive(&src, &dst)?;
    // Remove singleplayer session.lock so dedicated server can open the world cleanly
    let _ = fs::remove_file(dst.join("session.lock"));
    // Remove playerdata from singleplayer? Keep it (or let server load level.dat cleanly).
    let _ = File::open(dst.join("level.dat"));
    Ok(())
}

fn now_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_owned())
}
