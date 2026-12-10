mod dimensions;
#[cfg(test)]
mod tests;
mod transfer;

pub use transfer::{
    preview_world_transfer, transfer_world_to_server, TransferPreview, TransferResult, TransferTarget,
};

use crate::core::fs_ops::{backup_zip, backup_zip_except, dir_size_bytes};
use crate::models::{DimensionKind, ServerWorldDimension, WorldInfo};
use dimensions::{layouts, world_root, Part};
use base64::Engine;
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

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
    } else if bytes.len() >= 2 && bytes[0] == 0x78 {
        let mut zl = flate2::read::ZlibDecoder::new(Cursor::new(bytes));
        zl.read_to_end(&mut raw).ok()?;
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

fn safe_world_folder(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
        || trimmed.contains('\0')
    {
        return Err("Некорректное имя папки мира".to_owned());
    }
    Ok(trimmed)
}

fn size_mb(bytes: u64) -> f64 {
    (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0
}

fn is_world_dir(path: &Path) -> bool {
    path.is_dir()
        && (path.join("level.dat").is_file()
            || path.join("level.dat_old").is_file()
            || ["region", "DIM-1", "DIM1"]
                .iter()
                .any(|dir| path.join(dir).is_dir()))
}

fn inspect_world_dir(
    wp: Option<&Path>,
    folder: String,
    source_kind: &str,
    source_id: &str,
    source_name: &str,
    bytes: u64,
    dimensions: Vec<ServerWorldDimension>,
) -> WorldInfo {
    let mut name = folder.clone();
    let mut game_mode = if wp.is_some() {
        "Выживание"
    } else {
        "Режим неизвестен"
    }
    .to_owned();
    let mut hardcore = false;
    let mut version_name = None;
    let mut seed = None;
    let mut last_played = None;

    let nbt_bytes = wp.and_then(|root| {
        fs::read(root.join("level.dat"))
            .or_else(|_| fs::read(root.join("level.dat_old")))
            .ok()
    });
    if let Some(bytes) = nbt_bytes {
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
                if *lp > 0 {
                    last_played = Some(*lp);
                }
            }
            if let Some(NbtVal::Compound(ver)) = data.get("Version") {
                if let Some(NbtVal::String(vn)) = ver.get("Name") {
                    version_name = Some(vn.clone());
                }
            }
            if let Some(NbtVal::Compound(wgs)) = data.get("WorldGenSettings") {
                if let Some(NbtVal::Long(sd)) = wgs.get("seed") {
                    seed = Some(sd.to_string());
                }
            } else if let Some(NbtVal::Long(sd)) = data.get("RandomSeed") {
                seed = Some(sd.to_string());
            }
        }
    }

    if let Some(root) = wp.filter(|_| last_played.is_none()) {
        last_played = fs::metadata(root.join("level.dat"))
            .or_else(|_| fs::metadata(root))
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64);
    }

    let icon_base64 = wp
        .and_then(|root| fs::read(root.join("icon.png")).ok())
        .map(|b| base64::engine::general_purpose::STANDARD.encode(b));

    WorldInfo {
        folder,
        name,
        game_mode,
        hardcore,
        version_name,
        seed,
        last_played,
        size_mb: size_mb(bytes),
        dimensions,
        icon_base64,
        custom_icon: false,
        path: wp.map(|p| p.to_string_lossy().into_owned()),
        source_kind: source_kind.to_owned(),
        source_id: source_id.to_owned(),
        source_name: source_name.to_owned(),
    }
}

pub fn list_worlds(mc_dir: &Path) -> Vec<WorldInfo> {
    list_instance_worlds(mc_dir, "", "")
}

pub fn list_instance_worlds(mc_dir: &Path, inst_id: &str, inst_name: &str) -> Vec<WorldInfo> {
    let saves = mc_dir.join("saves");
    let Ok(rd) = fs::read_dir(&saves) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let wp = ent.path();
        let folder = ent.file_name().to_string_lossy().into_owned();
        if is_world_dir(&wp) {
            out.push(inspect_world_dir(
                Some(&wp),
                folder,
                "instance",
                inst_id,
                inst_name,
                dir_size_bytes(&wp),
                vec![],
            ));
        }
    }
    out.sort_by(|a, b| b.last_played.cmp(&a.last_played));
    out
}

pub fn list_server_worlds(server_dir: &Path, server_id: u32, server_name: &str) -> Vec<WorldInfo> {
    let sid_str = server_id.to_string();
    let configured = configured_server_level_name(server_dir);
    let mut out = Vec::new();
    for (folder, parts) in layouts(server_dir, &configured) {
        let root = world_root(&folder, &parts);
        let mut total = 0;
        let dimensions = parts
            .iter()
            .map(|part| {
                let (info, bytes) = part.describe(server_dir);
                total += bytes;
                info
            })
            .collect();
        out.push(inspect_world_dir(
            root,
            folder,
            "server",
            &sid_str,
            server_name,
            total,
            dimensions,
        ));
    }
    out.sort_by(|a, b| {
        (b.folder == configured)
            .cmp(&(a.folder == configured))
            .then_with(|| b.last_played.cmp(&a.last_played))
            .then_with(|| a.folder.cmp(&b.folder))
    });
    out
}

pub fn backup_world(mc_dir: &Path, world_folder: &str, out_dir: &Path) -> Result<String, String> {
    let clean = safe_world_folder(world_folder)?;
    let src = mc_dir.join("saves").join(clean);
    if !src.is_dir() {
        return Err("Мир не найден".to_owned());
    }
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let stamp = now_stamp();
    let dst = out_dir.join(format!("world-{clean}-{stamp}.zip"));
    let _ = backup_zip(&src, None, &dst)?;
    Ok(dst.to_string_lossy().into_owned())
}

fn selected_part(
    server_dir: &Path,
    world_folder: &str,
    dimension_folder: Option<&str>,
) -> Result<(Part, Option<PathBuf>), String> {
    let clean = safe_world_folder(world_folder)?;
    let parts = layouts(server_dir, &configured_server_level_name(server_dir))
        .remove(world_folder)
        .unwrap_or_default();
    let metadata = world_root(world_folder, &parts).map(Path::to_owned);
    if let Some(id) = dimension_folder {
        // Match the exact advertised folder within this world. If the server
        // changed layouts meanwhile, don't fall back to a different directory.
        let part = parts
            .into_iter()
            .find(|p| p.id(server_dir) == id)
            .ok_or("Папка измерения не найдена. Обновите список миров.")?;
        return Ok((part, metadata));
    }
    // Old IPC callers asked for ONE physical, top-level folder, not a group.
    if !parts.is_empty() && metadata.is_none() {
        return Err("У этого мира нет общей папки. Выберите измерение.".into());
    }
    let root = metadata.unwrap_or_else(|| server_dir.join(clean));
    if !dimensions::real_dir(&root) || !is_world_dir(&root) {
        return Err("Папка мира не найдена".into());
    }
    Ok((Part::folder(DimensionKind::Overworld, root), None))
}

pub fn backup_server_world(
    server_dir: &Path,
    world_folder: &str,
    dimension_folder: Option<&str>,
    out_dir: &Path,
) -> Result<String, String> {
    let (part, _) = selected_part(server_dir, world_folder, dimension_folder)?;
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    // Two servers can have identically named folders backed up in the same second.
    let archive = tempfile::Builder::new()
        .prefix(&format!("srv-world-{}-{}-", part.save_name(), now_stamp()))
        .suffix(".zip")
        .tempfile_in(out_dir)
        .map_err(|e| e.to_string())?
        .into_temp_path();
    backup_zip_except(&part.path(), &part.exclusions(), &archive)?;
    Ok(archive
        .keep()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .into_owned())
}

fn configured_server_level_name(server_dir: &Path) -> String {
    read_level_name(server_dir).unwrap_or_default()
}

// A read-only scan can still list independent maps without a configured level.
// A write must fail, not quietly fall back to replacing `world` on a bad setting.
fn read_level_name(server_dir: &Path) -> Result<String, String> {
    let raw = match fs::read_to_string(server_dir.join("server.properties")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok("world".into()),
        Err(e) => return Err(format!("Не удалось прочитать server.properties: {e}")),
    };
    let mut value = "world";
    for line in raw.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("level-name") {
            if rest.is_empty() || rest.starts_with(['=', ':']) || rest.starts_with(char::is_whitespace)
            {
                let rest = rest.trim_start();
                value = rest.strip_prefix(['=', ':']).unwrap_or(rest).trim();
            }
        }
    }
    safe_world_folder(value)
        .map(str::to_owned)
        .map_err(|_| "Неподдерживаемая папка level-name в server.properties".into())
}

// Only the timestamped names made by earlier transfers of *this* active level.
// Never hide arbitrary maps with “old” in their name or remove anything on scan.
fn legacy_transfer_copy(folder: &str, level: &str) -> bool {
    !level.is_empty()
        && folder
            .strip_prefix(level)
            .and_then(|rest| rest.strip_prefix("-old-"))
            .is_some_and(|stamp| {
                stamp.len() == 10
                    && !stamp.starts_with('0')
                    && stamp.bytes().all(|b| b.is_ascii_digit())
            })
}

pub fn transfer_server_world_to_instance(
    server_dir: &Path,
    world_folder: &str,
    dimension_folder: Option<&str>,
    mc_dir: &Path,
) -> Result<String, String> {
    let (part, metadata) = selected_part(server_dir, world_folder, dimension_folder)?;
    let saves = mc_dir.join("saves");
    fs::create_dir_all(&saves).map_err(|e| e.to_string())?;
    let dst = reserve_save_dir(&saves, &part.save_name())?;
    if let Err(err) = part.copy_to_save(metadata.as_deref(), &dst) {
        let _ = fs::remove_dir_all(&dst); // only the directory reserved by this request
        return Err(err);
    }
    Ok(dst
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

fn reserve_save_dir(saves: &Path, name: &str) -> Result<PathBuf, String> {
    for n in 0.. {
        let dst = if n == 0 {
            saves.join(name)
        } else {
            saves.join(format!("{name}-srv-{n}"))
        };
        match fs::create_dir(&dst) {
            Ok(()) => return Ok(dst),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    unreachable!()
}

fn now_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_owned())
}
