use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SAMPLES_PER_CHUNK: usize = 32;
const MIN_CLIP_BYTES: u64 = 16 * 1024;
const MAX_SAMPLE_BYTES: u32 = 64 * 1024 * 1024;
// perf_clips.rs gives up on a file after one failed attempt, so the settle wait must be generous.
const SETTLE_MAX_WAIT_MS: u64 = 20_000;

static TARGET_CLIP_SECONDS: AtomicU32 = AtomicU32::new(30);

pub fn set_target_clip_seconds(sec: u32) {
  TARGET_CLIP_SECONDS.store(sec, Ordering::Relaxed);
}

pub fn get_target_clip_seconds() -> u32 {
  TARGET_CLIP_SECONDS.load(Ordering::Relaxed)
}

// FIX #106: only remember the clip length in memory. Never edit the registry or NVIDIA/Game Bar settings files.
pub fn sync_driver_recorder_prefs_sync(_backend: &str, duration_sec: u32, _custom_folder: &str) {
  set_target_clip_seconds(duration_sec);
}

fn be_u32(b: &[u8], off: usize) -> u32 {
  if off + 4 > b.len() { return 0; }
  u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn be_u64(b: &[u8], off: usize) -> u64 {
  if off + 8 > b.len() { return 0; }
  u64::from_be_bytes([
    b[off], b[off + 1], b[off + 2], b[off + 3],
    b[off + 4], b[off + 5], b[off + 6], b[off + 7],
  ])
}

fn make_box(fcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
  let total = (8 + payload.len()) as u32;
  let mut out = Vec::with_capacity(8 + payload.len());
  out.extend_from_slice(&total.to_be_bytes());
  out.extend_from_slice(fcc);
  out.extend_from_slice(payload);
  out
}

struct BoxSlice {
  fcc: [u8; 4],
  box_start: usize,
  pay_start: usize,
  box_end: usize,
}

fn iter_boxes(buf: &[u8], start: usize, end: usize) -> Vec<BoxSlice> {
  let mut res = Vec::new();
  let mut pos = start;
  let lim = end.min(buf.len());
  while pos + 8 <= lim {
    let sz32 = be_u32(buf, pos) as usize;
    let fcc = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
    let (sz, hdr) = if sz32 == 1 {
      if pos + 16 > lim { break; }
      (be_u64(buf, pos + 8) as usize, 16usize)
    } else if sz32 == 0 {
      (lim - pos, 8usize)
    } else {
      (sz32, 8usize)
    };
    // FIX #107: compare against the remaining space so a malformed size cannot overflow
    if sz < hdr || sz > lim - pos { break; }
    res.push(BoxSlice { fcc, box_start: pos, pay_start: pos + hdr, box_end: pos + sz });
    pos += sz;
  }
  res
}

#[derive(Clone)]
struct SampleRef {
  offset: u64,
  size: u32,
  delta: u32,
  cts: u32,
  sync: bool,
}

struct TrackMeta {
  handler: [u8; 4],
  mdhd_ts: u32,
  stsd_raw: Vec<u8>,
  has_ctts: bool,
  ctts_ver: u8,
  has_stss: bool,
  samples: Vec<SampleRef>,
  dur_sec: f64,
}

struct Mp4Meta {
  ftyp: Vec<u8>,
  moov: Vec<u8>,
  mvhd_ts: u32,
  tracks: Vec<TrackMeta>,
  video_dur_sec: f64,
}

fn read_ftyp_and_moov(path: &Path) -> Result<(Vec<u8>, Vec<u8>), String> {
  let mut f = File::open(path).map_err(|e| e.to_string())?;
  let fsize = f.metadata().map_err(|e| e.to_string())?.len();
  let mut pos: u64 = 0;
  let mut ftyp = None;
  let mut moov = None;
  let mut hdr_buf = [0u8; 16];

  while pos + 8 <= fsize {
    f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
    let n = f.read(&mut hdr_buf).map_err(|e| e.to_string())?;
    if n < 8 { break; }
    let sz32 = be_u32(&hdr_buf, 0) as u64;
    let fcc = [hdr_buf[4], hdr_buf[5], hdr_buf[6], hdr_buf[7]];
    let (sz, hdr) = if sz32 == 1 {
      if n < 16 { break; }
      (be_u64(&hdr_buf, 8), 16u64)
    } else if sz32 == 0 {
      (fsize - pos, 8u64)
    } else {
      (sz32, 8u64)
    };
    // FIX #107: overflow-safe size check
    if sz < hdr || sz > fsize - pos { break; }

    if &fcc == b"ftyp" && sz <= 4096 {
      f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
      let mut b = vec![0u8; sz as usize];
      f.read_exact(&mut b).map_err(|e| e.to_string())?;
      ftyp = Some(b);
    } else if &fcc == b"moov" && sz <= 64 * 1024 * 1024 {
      f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
      let mut b = vec![0u8; sz as usize];
      f.read_exact(&mut b).map_err(|e| e.to_string())?;
      moov = Some(b);
    }
    if ftyp.is_some() && moov.is_some() { break; }
    pos += sz;
  }

  match (ftyp, moov) {
    (Some(ft), Some(mv)) => Ok((ft, mv)),
    _ => Err("MP4 missing ftyp or moov box".into()),
  }
}

fn duration_from_moov(moov: &[u8]) -> Option<f64> {
  for b in iter_boxes(moov, 8, moov.len()) {
    if &b.fcc == b"mvhd" && b.pay_start + 20 <= b.box_end {
      let ver = moov[b.pay_start];
      if ver == 1 && b.pay_start + 32 <= b.box_end {
        let ts = be_u32(moov, b.pay_start + 20).max(1) as f64;
        let dur = be_u64(moov, b.pay_start + 24) as f64;
        if dur > 0.0 { return Some(dur / ts); }
      } else {
        let ts = be_u32(moov, b.pay_start + 12).max(1) as f64;
        let dur = be_u32(moov, b.pay_start + 16) as f64;
        if dur > 0.0 { return Some(dur / ts); }
      }
    }
  }
  None
}

pub fn read_mp4_duration_sec_fast(path: &Path) -> Option<f64> {
  let (_, moov) = read_ftyp_and_moov(path).ok()?;
  duration_from_moov(&moov)
}

// FIX #103/#110: a finished MP4 has a parseable moov. Fragmented MP4s report no duration but carry an mvex box.
fn mp4_header_is_complete(path: &Path) -> bool {
  match read_ftyp_and_moov(path) {
    Ok((_, moov)) => {
      duration_from_moov(&moov).is_some()
        || iter_boxes(&moov, 8, moov.len()).iter().any(|b| &b.fcc == b"mvex")
    }
    Err(_) => false,
  }
}

fn parse_trak_box(buf: &[u8], b_trak: &BoxSlice) -> TrackMeta {
  let mut mdhd_ts: u32 = 1000;
  let mut handler = [0u8; 4];
  let mut stsd_raw = Vec::new();
  let mut stts_entries: Vec<(u32, u32)> = Vec::new();
  let mut ctts_entries: Vec<(u32, u32)> = Vec::new();
  let mut has_ctts = false;
  let mut ctts_ver: u8 = 0;
  let mut stss_set: Option<HashSet<usize>> = None;
  let mut sample_sizes: Vec<u32> = Vec::new();
  let mut stsc_entries: Vec<(u32, u32)> = Vec::new();
  let mut chunk_offsets: Vec<u64> = Vec::new();

  for tb in iter_boxes(buf, b_trak.pay_start, b_trak.box_end) {
    if &tb.fcc != b"mdia" { continue; }
    for mb in iter_boxes(buf, tb.pay_start, tb.box_end) {
      if &mb.fcc == b"mdhd" && mb.pay_start + 16 <= mb.box_end {
        let ver = buf[mb.pay_start];
        let raw_ts = if ver == 1 { be_u32(buf, mb.pay_start + 20) } else { be_u32(buf, mb.pay_start + 12) };
        mdhd_ts = raw_ts.max(1);
      } else if &mb.fcc == b"hdlr" && mb.pay_start + 12 <= mb.box_end {
        handler = [buf[mb.pay_start + 8], buf[mb.pay_start + 9], buf[mb.pay_start + 10], buf[mb.pay_start + 11]];
      } else if &mb.fcc == b"minf" {
        for nb in iter_boxes(buf, mb.pay_start, mb.box_end) {
          if &nb.fcc != b"stbl" { continue; }
          for sb in iter_boxes(buf, nb.pay_start, nb.box_end) {
            let ps = sb.pay_start;
            let be = sb.box_end;
            if &sb.fcc == b"stsd" {
              stsd_raw = buf[sb.box_start..sb.box_end].to_vec();
            } else if &sb.fcc == b"stts" && ps + 8 <= be {
              let cnt = be_u32(buf, ps + 4) as usize;
              let mut off = ps + 8;
              for _ in 0..cnt {
                if off + 8 > be { break; }
                stts_entries.push((be_u32(buf, off), be_u32(buf, off + 4)));
                off += 8;
              }
            } else if &sb.fcc == b"ctts" && ps + 8 <= be {
              has_ctts = true;
              ctts_ver = buf[ps];
              let cnt = be_u32(buf, ps + 4) as usize;
              let mut off = ps + 8;
              for _ in 0..cnt {
                if off + 8 > be { break; }
                ctts_entries.push((be_u32(buf, off), be_u32(buf, off + 4)));
                off += 8;
              }
            } else if &sb.fcc == b"stss" && ps + 8 <= be {
              let cnt = be_u32(buf, ps + 4) as usize;
              let mut set = HashSet::new();
              let mut off = ps + 8;
              for _ in 0..cnt {
                if off + 4 > be { break; }
                let sn = be_u32(buf, off) as usize;
                if sn > 0 { set.insert(sn - 1); }
                off += 4;
              }
              stss_set = Some(set);
            } else if &sb.fcc == b"stsz" && ps + 12 <= be {
              let def_sz = be_u32(buf, ps + 4);
              let cnt = be_u32(buf, ps + 8) as usize;
              if def_sz != 0 {
                sample_sizes = vec![def_sz; cnt];
              } else {
                let mut off = ps + 12;
                for _ in 0..cnt {
                  if off + 4 > be { break; }
                  sample_sizes.push(be_u32(buf, off));
                  off += 4;
                }
              }
            } else if &sb.fcc == b"stsc" && ps + 8 <= be {
              let cnt = be_u32(buf, ps + 4) as usize;
              let mut off = ps + 8;
              for _ in 0..cnt {
                if off + 12 > be { break; }
                stsc_entries.push((be_u32(buf, off), be_u32(buf, off + 4)));
                off += 12;
              }
            } else if &sb.fcc == b"stco" && ps + 8 <= be {
              let cnt = be_u32(buf, ps + 4) as usize;
              let mut off = ps + 8;
              for _ in 0..cnt {
                if off + 4 > be { break; }
                chunk_offsets.push(be_u32(buf, off) as u64);
                off += 4;
              }
            } else if &sb.fcc == b"co64" && ps + 8 <= be {
              let cnt = be_u32(buf, ps + 4) as usize;
              let mut off = ps + 8;
              for _ in 0..cnt {
                if off + 8 > be { break; }
                chunk_offsets.push(be_u64(buf, off));
                off += 8;
              }
            }
          }
        }
      }
    }
  }

  let n = sample_sizes.len();
  let mut deltas: Vec<u32> = Vec::with_capacity(n);
  for (sc, sd) in stts_entries {
    let take = (sc as usize).min(n.saturating_sub(deltas.len()));
    deltas.extend(std::iter::repeat(sd).take(take));
  }
  let last_d = deltas.last().copied().unwrap_or(1);
  if deltas.len() < n { deltas.resize(n, last_d); }

  let mut cts_offs: Vec<u32> = Vec::with_capacity(n);
  for (sc, so) in ctts_entries {
    let take = (sc as usize).min(n.saturating_sub(cts_offs.len()));
    cts_offs.extend(std::iter::repeat(so).take(take));
  }
  if cts_offs.len() < n { cts_offs.resize(n, 0); }

  let mut samples = Vec::with_capacity(n);
  let mut s_idx = 0usize;
  let mut stsc_pos = 0usize;
  for (ch_idx, &ch_off) in chunk_offsets.iter().enumerate() {
    let ch_1 = (ch_idx + 1) as u32;
    while stsc_pos + 1 < stsc_entries.len() && stsc_entries[stsc_pos + 1].0 <= ch_1 {
      stsc_pos += 1;
    }
    let spc = stsc_entries.get(stsc_pos).map(|e| e.1).unwrap_or(1);
    let mut cur_off = ch_off;
    for _ in 0..spc {
      if s_idx >= n { break; }
      let sz = sample_sizes[s_idx];
      let sync = match &stss_set {
        Some(set) => set.contains(&s_idx),
        None => true,
      };
      samples.push(SampleRef {
        offset: cur_off, size: sz,
        delta: deltas[s_idx], cts: cts_offs[s_idx], sync,
      });
      cur_off = cur_off.saturating_add(sz as u64);
      s_idx += 1;
    }
  }

  let dur_ticks: u64 = samples.iter().map(|s| s.delta as u64).sum();
  let dur_sec = (dur_ticks as f64) / (mdhd_ts.max(1) as f64);

  TrackMeta {
    handler, mdhd_ts, stsd_raw, has_ctts, ctts_ver,
    has_stss: stss_set.is_some(), samples, dur_sec,
  }
}

fn parse_mp4_meta(path: &Path) -> Result<Mp4Meta, String> {
  let (ftyp, moov) = read_ftyp_and_moov(path)?;
  let mut mvhd_ts: u32 = 1000;
  let mut tracks = Vec::new();

  for b in iter_boxes(&moov, 8, moov.len()) {
    if &b.fcc == b"mvhd" && b.pay_start + 16 <= b.box_end {
      let ver = moov[b.pay_start];
      let raw_ts = if ver == 1 { be_u32(&moov, b.pay_start + 20) } else { be_u32(&moov, b.pay_start + 12) };
      mvhd_ts = raw_ts.max(1);
    } else if &b.fcc == b"trak" {
      tracks.push(parse_trak_box(&moov, &b));
    }
  }

  let video_dur_sec = tracks
    .iter()
    .find(|t| &t.handler == b"vide")
    .map(|t| t.dur_sec)
    .or_else(|| tracks.first().map(|t| t.dur_sec))
    .unwrap_or(0.0);

  if video_dur_sec <= 0.1 || tracks.is_empty() {
    return Err("MP4 has no valid media tracks".into());
  }
  Ok(Mp4Meta { ftyp, moov, mvhd_ts, tracks, video_dur_sec })
}

fn slice_meta_tail(meta: &Mp4Meta, keep_sec: f64) -> Vec<Vec<SampleRef>> {
  let mut vid_cut_sec = (meta.video_dur_sec - keep_sec).max(0.0);
  let mut best_vid_idx = 0usize;

  if let Some(vtr) = meta.tracks.iter().find(|t| &t.handler == b"vide") {
    let ts = vtr.mdhd_ts.max(1) as f64;
    let total_ticks: u64 = vtr.samples.iter().map(|s| s.delta as u64).sum();
    let keep_ticks = (keep_sec * ts).round() as u64;
    if total_ticks > keep_ticks {
      let target_start = total_ticks - keep_ticks;
      let mut acc = 0u64;
      let mut best_ticks = 0u64;
      let mut best_dist = u64::MAX;
      for (idx, s) in vtr.samples.iter().enumerate() {
        if s.sync {
          let mut dist = acc.abs_diff(target_start);
          if acc > target_start + ((0.75 * ts) as u64) {
            dist = dist.saturating_add((2.5 * ts) as u64);
          }
          if dist < best_dist {
            best_dist = dist;
            best_ticks = acc;
            best_vid_idx = idx;
          }
        }
        acc += s.delta as u64;
      }
      vid_cut_sec = (best_ticks as f64) / ts;
    } else {
      vid_cut_sec = 0.0;
    }
  }

  let mut out: Vec<Vec<SampleRef>> = Vec::with_capacity(meta.tracks.len());
  for tr in &meta.tracks {
    if tr.samples.is_empty() {
      out.push(Vec::new());
      continue;
    }
    if &tr.handler == b"vide" {
      out.push(tr.samples[best_vid_idx.min(tr.samples.len())..].to_vec());
    } else {
      let ts = tr.mdhd_ts.max(1) as f64;
      let cut_ticks = (vid_cut_sec * ts).round() as u64;
      let mut acc = 0u64;
      let mut start_idx = tr.samples.len();
      for (i, s) in tr.samples.iter().enumerate() {
        if acc + (s.delta as u64) > cut_ticks {
          start_idx = i;
          break;
        }
        acc += s.delta as u64;
      }
      out.push(tr.samples[start_idx..].to_vec());
    }
  }
  out
}

fn sliced_video_sec(meta: &Mp4Meta, sliced: &[Vec<SampleRef>]) -> f64 {
  let idx = meta.tracks.iter().position(|t| &t.handler == b"vide").unwrap_or(0);
  match (meta.tracks.get(idx), sliced.get(idx)) {
    (Some(tr), Some(samps)) => {
      let ticks: u64 = samps.iter().map(|s| s.delta as u64).sum();
      (ticks as f64) / (tr.mdhd_ts.max(1) as f64)
    }
    _ => 0.0,
  }
}

fn build_stbl_box(tr: &TrackMeta, chosen: &[SampleRef], chunk_offsets: &[u64]) -> Vec<u8> {
  let mut out = Vec::with_capacity(tr.stsd_raw.len() + chosen.len() * 8 + 256);
  out.extend_from_slice(&tr.stsd_raw);

  let mut rle_stts: Vec<(u32, u32)> = Vec::new();
  for s in chosen {
    if let Some(last) = rle_stts.last_mut() {
      if last.1 == s.delta { last.0 += 1; continue; }
    }
    rle_stts.push((1, s.delta));
  }
  let mut stts_p = Vec::with_capacity(8 + rle_stts.len() * 8);
  stts_p.extend_from_slice(&0u32.to_be_bytes());
  stts_p.extend_from_slice(&(rle_stts.len() as u32).to_be_bytes());
  for (c, d) in rle_stts {
    stts_p.extend_from_slice(&c.to_be_bytes());
    stts_p.extend_from_slice(&d.to_be_bytes());
  }
  out.extend_from_slice(&make_box(b"stts", &stts_p));

  if tr.has_ctts {
    let mut rle_ctts: Vec<(u32, u32)> = Vec::new();
    for s in chosen {
      if let Some(last) = rle_ctts.last_mut() {
        if last.1 == s.cts { last.0 += 1; continue; }
      }
      rle_ctts.push((1, s.cts));
    }
    let mut ctts_p = Vec::with_capacity(8 + rle_ctts.len() * 8);
    ctts_p.extend_from_slice(&((tr.ctts_ver as u32) << 24).to_be_bytes());
    ctts_p.extend_from_slice(&(rle_ctts.len() as u32).to_be_bytes());
    for (c, co) in rle_ctts {
      ctts_p.extend_from_slice(&c.to_be_bytes());
      ctts_p.extend_from_slice(&co.to_be_bytes());
    }
    out.extend_from_slice(&make_box(b"ctts", &ctts_p));
  }

  if tr.has_stss {
    let mut syncs: Vec<u32> = chosen
      .iter()
      .enumerate()
      .filter_map(|(i, s)| if s.sync { Some((i + 1) as u32) } else { None })
      .collect();
    if syncs.is_empty() && !chosen.is_empty() { syncs.push(1); }
    let mut stss_p = Vec::with_capacity(8 + syncs.len() * 4);
    stss_p.extend_from_slice(&0u32.to_be_bytes());
    stss_p.extend_from_slice(&(syncs.len() as u32).to_be_bytes());
    for sn in syncs { stss_p.extend_from_slice(&sn.to_be_bytes()); }
    out.extend_from_slice(&make_box(b"stss", &stss_p));
  }

  let n = chosen.len();
  let full_chunks = n / SAMPLES_PER_CHUNK;
  let rem = n % SAMPLES_PER_CHUNK;
  let mut stsc_rows: Vec<(u32, u32, u32)> = Vec::new();
  if full_chunks > 0 { stsc_rows.push((1, SAMPLES_PER_CHUNK as u32, 1)); }
  if rem > 0 { stsc_rows.push(((full_chunks + 1) as u32, rem as u32, 1)); }
  let mut stsc_p = Vec::with_capacity(8 + stsc_rows.len() * 12);
  stsc_p.extend_from_slice(&0u32.to_be_bytes());
  stsc_p.extend_from_slice(&(stsc_rows.len() as u32).to_be_bytes());
  for (fc, spc, sdi) in stsc_rows {
    stsc_p.extend_from_slice(&fc.to_be_bytes());
    stsc_p.extend_from_slice(&spc.to_be_bytes());
    stsc_p.extend_from_slice(&sdi.to_be_bytes());
  }
  out.extend_from_slice(&make_box(b"stsc", &stsc_p));

  let mut stsz_p = Vec::with_capacity(12 + n * 4);
  stsz_p.extend_from_slice(&0u32.to_be_bytes());
  stsz_p.extend_from_slice(&0u32.to_be_bytes());
  stsz_p.extend_from_slice(&(n as u32).to_be_bytes());
  for s in chosen { stsz_p.extend_from_slice(&s.size.to_be_bytes()); }
  out.extend_from_slice(&make_box(b"stsz", &stsz_p));

  let mut co64_p = Vec::with_capacity(8 + chunk_offsets.len() * 8);
  co64_p.extend_from_slice(&0u32.to_be_bytes());
  co64_p.extend_from_slice(&(chunk_offsets.len() as u32).to_be_bytes());
  for &off in chunk_offsets { co64_p.extend_from_slice(&off.to_be_bytes()); }
  out.extend_from_slice(&make_box(b"co64", &co64_p));

  make_box(b"stbl", &out)
}

fn patch_dur_in_box(raw_box: &[u8], v0_off: usize, v1_off: usize, new_dur: u64) -> Vec<u8> {
  let mut b = raw_box.to_vec();
  if b.len() > 8 {
    let ver = b[8];
    if ver == 1 && 8 + v1_off + 8 <= b.len() {
      b[8 + v1_off..8 + v1_off + 8].copy_from_slice(&new_dur.to_be_bytes());
    } else if ver == 0 && 8 + v0_off + 4 <= b.len() {
      let d32 = new_dur.min(u32::MAX as u64) as u32;
      b[8 + v0_off..8 + v0_off + 4].copy_from_slice(&d32.to_be_bytes());
    }
  }
  b
}

fn rebuild_moov_box(
  meta: &Mp4Meta,
  per_track_samples: &[Vec<SampleRef>],
  per_track_chunk_offs: &[Vec<u64>],
) -> Vec<u8> {
  let mut md_durs = Vec::with_capacity(meta.tracks.len());
  let mut mv_durs = Vec::with_capacity(meta.tracks.len());
  for (tr, samps) in meta.tracks.iter().zip(per_track_samples.iter()) {
    let md_d: u64 = samps.iter().map(|s| s.delta as u64).sum();
    let mv_d: u64 = md_d.saturating_mul(meta.mvhd_ts as u64) / (tr.mdhd_ts.max(1) as u64);
    md_durs.push(md_d);
    mv_durs.push(mv_d);
  }
  let max_mv = mv_durs.iter().copied().max().unwrap_or(0);

  let mut moov_p = Vec::with_capacity(meta.moov.len());
  let mut tc = 0usize;

  for b in iter_boxes(&meta.moov, 8, meta.moov.len()) {
    if &b.fcc == b"mvhd" {
      moov_p.extend_from_slice(&patch_dur_in_box(&meta.moov[b.box_start..b.box_end], 16, 24, max_mv));
    } else if &b.fcc == b"trak" {
      let idx = tc;
      tc += 1;
      if idx >= meta.tracks.len() || per_track_samples[idx].is_empty() { continue; }
      let mut trak_p = Vec::new();
      for tb in iter_boxes(&meta.moov, b.pay_start, b.box_end) {
        if &tb.fcc == b"tkhd" {
          trak_p.extend_from_slice(&patch_dur_in_box(&meta.moov[tb.box_start..tb.box_end], 20, 28, mv_durs[idx]));
        } else if &tb.fcc == b"edts" {
          continue;
        } else if &tb.fcc == b"mdia" {
          let mut mdia_p = Vec::new();
          for mb in iter_boxes(&meta.moov, tb.pay_start, tb.box_end) {
            if &mb.fcc == b"mdhd" {
              mdia_p.extend_from_slice(&patch_dur_in_box(&meta.moov[mb.box_start..mb.box_end], 16, 24, md_durs[idx]));
            } else if &mb.fcc == b"minf" {
              let mut minf_p = Vec::new();
              for nb in iter_boxes(&meta.moov, mb.pay_start, mb.box_end) {
                if &nb.fcc == b"stbl" {
                  minf_p.extend_from_slice(&build_stbl_box(&meta.tracks[idx], &per_track_samples[idx], &per_track_chunk_offs[idx]));
                } else {
                  minf_p.extend_from_slice(&meta.moov[nb.box_start..nb.box_end]);
                }
              }
              mdia_p.extend_from_slice(&make_box(b"minf", &minf_p));
            } else {
              mdia_p.extend_from_slice(&meta.moov[mb.box_start..mb.box_end]);
            }
          }
          trak_p.extend_from_slice(&make_box(b"mdia", &mdia_p));
        } else {
          trak_p.extend_from_slice(&meta.moov[tb.box_start..tb.box_end]);
        }
      }
      moov_p.extend_from_slice(&make_box(b"trak", &trak_p));
    } else {
      moov_p.extend_from_slice(&meta.moov[b.box_start..b.box_end]);
    }
  }
  make_box(b"moov", &moov_p)
}

// FIX #105: single source only (clip splicing removed). Returns the exact byte length the file must have.
fn write_faststart_mp4(
  dst_path: &Path,
  meta: &Mp4Meta,
  raw_path: &Path,
  per_track_samples: &[Vec<SampleRef>],
) -> Result<u64, String> {
  let mut rel_pos = 0u64;
  let mut rel_chunk_offs: Vec<Vec<u64>> = Vec::with_capacity(per_track_samples.len());
  for samps in per_track_samples {
    let mut t_offs = Vec::new();
    for ch in samps.chunks(SAMPLES_PER_CHUNK) {
      t_offs.push(rel_pos);
      for s in ch { rel_pos += s.size as u64; }
    }
    rel_chunk_offs.push(t_offs);
  }
  if rel_pos == 0 {
    return Err("Zero media payload".into());
  }

  let dummy_moov = rebuild_moov_box(meta, per_track_samples, &rel_chunk_offs);
  let mdat_hdr_len = 16u64;
  let mdat_data_start = (meta.ftyp.len() as u64) + (dummy_moov.len() as u64) + mdat_hdr_len;
  let abs_chunk_offs: Vec<Vec<u64>> = rel_chunk_offs
    .iter()
    .map(|v| v.iter().map(|&o| mdat_data_start + o).collect())
    .collect();
  let final_moov = rebuild_moov_box(meta, per_track_samples, &abs_chunk_offs);

  let mut f_raw = File::open(raw_path).map_err(|e| e.to_string())?;
  let out_f = File::create(dst_path).map_err(|e| e.to_string())?;
  let mut out = BufWriter::with_capacity(256 * 1024, out_f);

  out.write_all(&meta.ftyp).map_err(|e| e.to_string())?;
  out.write_all(&final_moov).map_err(|e| e.to_string())?;
  out.write_all(&1u32.to_be_bytes()).map_err(|e| e.to_string())?;
  out.write_all(b"mdat").map_err(|e| e.to_string())?;
  out.write_all(&(mdat_hdr_len + rel_pos).to_be_bytes()).map_err(|e| e.to_string())?;

  let mut copy_buf: Vec<u8> = Vec::new();
  for samps in per_track_samples {
    for s in samps {
      if s.size == 0 { continue; }
      if s.size > MAX_SAMPLE_BYTES {
        return Err("Unreasonable sample size".into());
      }
      copy_buf.resize(s.size as usize, 0);
      f_raw.seek(SeekFrom::Start(s.offset)).map_err(|e| e.to_string())?;
      f_raw.read_exact(&mut copy_buf).map_err(|e| e.to_string())?;
      out.write_all(&copy_buf).map_err(|e| e.to_string())?;
    }
  }
  out.flush().map_err(|e| e.to_string())?;
  out.get_ref().sync_all().map_err(|e| e.to_string())?;
  Ok(mdat_data_start + rel_pos)
}

fn ext_lower(p: &Path) -> String {
  p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

// FIX #103: succeeds only once the recorder has closed its own handle to the file
fn can_open_exclusive(p: &Path) -> bool {
  OpenOptions::new().read(true).write(true).share_mode(0).open(p).is_ok()
}

// FIX #103: settled = stable size + exclusive open + (for MP4) a complete header. Times out as NOT settled.
pub fn wait_until_file_settled(p: &Path, max_wait_ms: u64) -> bool {
  let start = Instant::now();
  let needs_header = ext_lower(p) == "mp4";
  let mut last_len: u64 = 0;
  let mut stable_ticks: u32 = 0;
  loop {
    if let Ok(m) = std::fs::metadata(p) {
      let cur_len = m.len();
      if cur_len > MIN_CLIP_BYTES && cur_len == last_len && can_open_exclusive(p) {
        stable_ticks += 1;
        if stable_ticks >= 2 && (!needs_header || mp4_header_is_complete(p)) {
          return true;
        }
      } else {
        stable_ticks = 0;
      }
      last_len = cur_len;
    }
    if start.elapsed() >= Duration::from_millis(max_wait_ms) {
      return false;
    }
    std::thread::sleep(Duration::from_millis(250));
  }
}

fn rename_with_retry(src: &Path, dst: &Path) -> bool {
  for attempt in 0..6 {
    if std::fs::rename(src, dst).is_ok() { return true; }
    if attempt < 5 { std::thread::sleep(Duration::from_millis(200)); }
  }
  false
}

fn remove_with_retry(p: &Path) -> bool {
  for attempt in 0..6 {
    if std::fs::remove_file(p).is_ok() || !p.exists() { return true; }
    if attempt < 5 { std::thread::sleep(Duration::from_millis(200)); }
  }
  false
}

// Never returns a path that already exists, so no other clip can be overwritten.
fn unique_dest(dir: &Path, fname: &str) -> PathBuf {
  let first = dir.join(fname);
  if !first.exists() { return first; }
  let name_path = Path::new(fname);
  let stem = name_path.file_stem().and_then(|s| s.to_str()).unwrap_or("clip");
  let ext = name_path.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
  for n in 2..1000 {
    let cand = dir.join(format!("{} ({}).{}", stem, n, ext));
    if !cand.exists() { return cand; }
  }
  let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
  dir.join(format!("{}_{}.{}", stem, stamp, ext))
}

fn same_dir(a: &Path, b: &Path) -> bool {
  if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
    return ca == cb;
  }
  let key = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
  key(a) == key(b)
}

fn resolve_dest_dir(custom_folder: &str, src_dir: &Path) -> PathBuf {
  let clean = custom_folder.trim().trim_matches('"').replace('/', "\\");
  if clean.is_empty() { return src_dir.to_path_buf(); }
  let d = PathBuf::from(&clean);
  let _ = std::fs::create_dir_all(&d);
  if d.is_dir() { d } else { src_dir.to_path_buf() }
}

// FIX #67: the trimmed copy must re-open, re-parse, and match the expected size and length
fn trimmed_copy_is_valid(path: &Path, expected_len: u64, expected_sec: f64) -> bool {
  let Ok(m) = std::fs::metadata(path) else { return false; };
  if m.len() != expected_len || m.len() <= MIN_CLIP_BYTES { return false; }
  match read_mp4_duration_sec_fast(path) {
    Some(sec) if sec > 0.5 => {}
    _ => return false,
  }
  match parse_mp4_meta(path) {
    Ok(meta) => (meta.video_dur_sec - expected_sec).abs() <= 1.0,
    Err(_) => false,
  }
}

// Returns a verified temporary trimmed copy, or None when no trim is needed or possible.
fn write_verified_trim(raw_clip: &Path, dest_dir: &Path, fname: &str, target_sec: f64) -> Option<PathBuf> {
  // FIX #110: fragmented or unusual MP4s fail to parse here and are kept untrimmed
  let meta = parse_mp4_meta(raw_clip).ok()?;
  if meta.video_dur_sec <= target_sec + 1.2 { return None; }

  let sliced = slice_meta_tail(&meta, target_sec);
  let expected_sec = sliced_video_sec(&meta, &sliced);
  if expected_sec <= 0.5 || expected_sec >= meta.video_dur_sec - 0.5 { return None; }

  let temp_out = dest_dir.join(format!(".zm_trim_{}", fname));
  let valid = match write_faststart_mp4(&temp_out, &meta, raw_clip, &sliced) {
    Ok(expected_len) => trimmed_copy_is_valid(&temp_out, expected_len, expected_sec),
    Err(_) => false,
  };
  if valid {
    Some(temp_out)
  } else {
    let _ = remove_with_retry(&temp_out);
    None
  }
}

// FIX #67: the original is deleted only after the verified trimmed copy is in its final place
fn install_trimmed(raw_clip: &Path, temp_out: &Path, dest_dir: &Path, fname: &str, same_location: bool) -> Option<PathBuf> {
  if !same_location {
    let final_dest = unique_dest(dest_dir, fname);
    if !rename_with_retry(temp_out, &final_dest) { return None; }
    let _ = remove_with_retry(raw_clip);
    return Some(final_dest);
  }

  let held_original = unique_dest(dest_dir, &format!(".zm_orig_{}", fname));
  if !rename_with_retry(raw_clip, &held_original) { return None; }
  if rename_with_retry(temp_out, raw_clip) {
    let _ = remove_with_retry(&held_original);
    return Some(raw_clip.to_path_buf());
  }
  // Could not place the trimmed copy: put the original back under its own name.
  if rename_with_retry(&held_original, raw_clip) {
    None
  } else {
    let _ = remove_with_retry(temp_out);
    Some(held_original)
  }
}

fn move_untrimmed(raw_clip: &Path, dest_dir: &Path, fname: &str) -> PathBuf {
  let dst = unique_dest(dest_dir, fname);
  if std::fs::rename(raw_clip, &dst).is_ok() { return dst; }
  // Different drive: copy, confirm the size, and only then remove the original.
  let src_len = std::fs::metadata(raw_clip).map(|m| m.len()).unwrap_or(0);
  let copied_ok = match std::fs::copy(raw_clip, &dst) {
    Ok(n) => n > 0 && n == src_len,
    Err(_) => false,
  };
  if copied_ok {
    let _ = remove_with_retry(raw_clip);
    dst
  } else {
    let _ = std::fs::remove_file(&dst);
    raw_clip.to_path_buf()
  }
}

// "Elden Ring 2026.12.29 - 08.10.11.02.DVR.mp4" -> "Elden Ring". None when the name has no game in it.
fn game_folder_name(fname: &str) -> Option<String> {
  let stem = Path::new(fname).file_stem()?.to_str()?;
  let b = stem.as_bytes();
  let mut name = String::new();
  for i in 1..b.len().saturating_sub(4) {
    if b[i - 1] == b' '
      && b[i] == b'2'
      && b[i + 1] == b'0'
      && b[i + 2].is_ascii_digit()
      && b[i + 3].is_ascii_digit()
      && matches!(b[i + 4], b'.' | b'-')
    {
      name = stem[..i - 1].to_string();
      break;
    }
  }
  if name.is_empty() && stem.to_ascii_lowercase().starts_with("medaltv") {
    name = stem[7..].trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
  }
  let clean: String = name
    .chars()
    .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
    .take(80)
    .collect();
  let clean = clean.trim().trim_end_matches('.').trim().to_string();
  if clean.is_empty() || clean.eq_ignore_ascii_case("replay") { None } else { Some(clean) }
}

// FIX #67/#103/#105: returns None (file untouched) if the recorder never finished writing it
pub fn process_captured_clip_sync(raw_clip: &Path, custom_folder: &str) -> Option<PathBuf> {
  if !wait_until_file_settled(raw_clip, SETTLE_MAX_WAIT_MS) { return None; }

  let fname = raw_clip.file_name()?.to_str()?.to_string();
  let src_dir = raw_clip.parent()?.to_path_buf();
  let mut dest_dir = resolve_dest_dir(custom_folder, &src_dir);
  if !custom_folder.trim().is_empty() {
    // OBS file names have no game in them, so ask the Game Watcher which game is running.
    let running = || {
      crate::game_watcher::current_game_name().and_then(|n| game_folder_name(&format!("{} 2000-.mp4", n)))
    };
    if let Some(game) = game_folder_name(&fname).or_else(running) {
      let sub = dest_dir.join(&game);
      if sub.is_dir() || std::fs::create_dir_all(&sub).is_ok() {
        dest_dir = sub;
      }
    }
  }
  let same_location = same_dir(&src_dir, &dest_dir);
  let target_sec = get_target_clip_seconds();

  if target_sec > 0 && ext_lower(raw_clip) == "mp4" {
    if let Some(temp_out) = write_verified_trim(raw_clip, &dest_dir, &fname, target_sec as f64) {
      if let Some(done) = install_trimmed(raw_clip, &temp_out, &dest_dir, &fname, same_location) {
        return Some(done);
      }
      let _ = remove_with_retry(&temp_out);
    }
  }

  if same_location {
    Some(raw_clip.to_path_buf())
  } else {
    Some(move_untrimmed(raw_clip, &dest_dir, &fname))
  }
}

pub fn find_json_str_recursive(v: &serde_json::Value, key: &str, out: &mut Vec<String>) {
  match v {
    serde_json::Value::Object(map) => {
      for (k, val) in map {
        if k == key {
          if let Some(s) = val.as_str() {
            if !s.trim().is_empty() { out.push(s.trim().to_string()); }
          }
        }
        find_json_str_recursive(val, key, out);
      }
    }
    serde_json::Value::Array(arr) => {
      for item in arr { find_json_str_recursive(item, key, out); }
    }
    _ => {}
  }
}

pub fn find_json_u16_array_recursive(v: &serde_json::Value, key: &str) -> Option<Vec<u16>> {
  match v {
    serde_json::Value::Object(map) => {
      for (k, val) in map {
        if k == key {
          if let Some(arr) = val.as_array() {
            let parsed: Vec<u16> = arr
              .iter()
              .filter_map(|n| n.as_u64())
              .filter(|&n| n > 0 && n < 256)
              .map(|n| n as u16)
              .collect();
            if !parsed.is_empty() { return Some(parsed); }
          }
        }
        if let Some(found) = find_json_u16_array_recursive(val, key) { return Some(found); }
      }
      None
    }
    serde_json::Value::Array(arr) => {
      for item in arr {
        if let Some(found) = find_json_u16_array_recursive(item, key) { return Some(found); }
      }
      None
    }
    _ => None,
  }
}