//! Persistent internal Flash cache for My Photos (GIF/JPG) & Wallpapers.
//! Uses the dedicated 5 MB `littlefs` data partition on the 16 MB ESP32-S3 flash
//! so photos load in <50ms on boot and never re-download unless changed on the web.

use crate::services::photo_sync::CachedPhoto;
use serde::{Deserialize, Serialize};
use std::ffi::CString;

const MAGIC: &[u8; 8] = b"DOMOSFC1";
const SECTOR_SIZE: usize = 4096;
const DATA_START: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    url: String,
    is_gif: bool,
    offset: u32,
    len: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheManifest {
    photos: Vec<CacheEntry>,
    wallpapers: Vec<CacheEntry>,
}

fn find_cache_partition() -> Option<*const esp_idf_sys::esp_partition_t> {
    let label = CString::new("littlefs").ok()?;
    let part = unsafe {
        esp_idf_sys::esp_partition_find_first(
            esp_idf_sys::esp_partition_type_t_ESP_PARTITION_TYPE_DATA,
            esp_idf_sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_ANY,
            label.as_ptr(),
        )
    };
    if part.is_null() {
        log::warn!("Flash cache partition 'littlefs' not found");
        None
    } else {
        Some(part)
    }
}

/// Load cached photos and wallpapers from internal 5 MB Flash into PSRAM.
pub fn load_cache() -> (Vec<CachedPhoto>, Vec<CachedPhoto>) {
    let Some(part) = find_cache_partition() else {
        return (Vec::new(), Vec::new());
    };
    let part_size = unsafe { (*part).size as usize };

    let mut hdr = [0u8; 12];
    let rc = unsafe {
        esp_idf_sys::esp_partition_read(part, 0, hdr.as_mut_ptr() as *mut _, hdr.len())
    };
    if rc != 0 || &hdr[0..8] != MAGIC {
        log::info!("Flash photo cache empty (first boot or uninitialized)");
        return (Vec::new(), Vec::new());
    }

    let manifest_len = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
    if manifest_len == 0 || manifest_len > DATA_START - 12 {
        log::warn!("Flash photo cache manifest length invalid: {manifest_len}");
        return (Vec::new(), Vec::new());
    }

    let mut manifest_buf = vec![0u8; manifest_len];
    let rc = unsafe {
        esp_idf_sys::esp_partition_read(
            part,
            12,
            manifest_buf.as_mut_ptr() as *mut _,
            manifest_len,
        )
    };
    if rc != 0 {
        return (Vec::new(), Vec::new());
    }

    let Ok(manifest) = serde_json::from_slice::<CacheManifest>(&manifest_buf) else {
        log::warn!("Flash photo cache manifest JSON corrupt");
        return (Vec::new(), Vec::new());
    };

    let read_entries = |entries: &[CacheEntry]| -> Vec<CachedPhoto> {
        let mut out = Vec::with_capacity(entries.len());
        for e in entries {
            let off = e.offset as usize;
            let len = e.len as usize;
            if off < DATA_START || off + len > part_size || len == 0 {
                continue;
            }
            let mut bytes = vec![0u8; len];
            let r = unsafe {
                esp_idf_sys::esp_partition_read(part, off, bytes.as_mut_ptr() as *mut _, len)
            };
            if r == 0 {
                out.push(CachedPhoto {
                    url: e.url.clone(),
                    is_gif: e.is_gif,
                    bytes,
                });
            }
        }
        out
    };

    let photos = read_entries(&manifest.photos);
    let wallpapers = read_entries(&manifest.wallpapers);
    log::info!(
        "Loaded {} photos + {} wallpapers from internal Flash cache!",
        photos.len(),
        wallpapers.len()
    );
    (photos, wallpapers)
}

/// Persist photos and wallpapers into the 5 MB internal Flash partition.
pub fn save_cache(photos: &[CachedPhoto], wallpapers: &[CachedPhoto]) -> bool {
    let Some(part) = find_cache_partition() else {
        return false;
    };
    let part_size = unsafe { (*part).size as usize };

    let mut cursor = DATA_START;
    let mut photo_entries = Vec::new();
    let mut wp_entries = Vec::new();

    for p in photos {
        if cursor + p.bytes.len() > part_size {
            log::warn!("Flash cache full (5MB), skipping remaining photos");
            break;
        }
        photo_entries.push(CacheEntry {
            url: p.url.clone(),
            is_gif: p.is_gif,
            offset: cursor as u32,
            len: p.bytes.len() as u32,
        });
        cursor += p.bytes.len();
    }

    for w in wallpapers {
        if cursor + w.bytes.len() > part_size {
            break;
        }
        wp_entries.push(CacheEntry {
            url: w.url.clone(),
            is_gif: w.is_gif,
            offset: cursor as u32,
            len: w.bytes.len() as u32,
        });
        cursor += w.bytes.len();
    }

    let manifest = CacheManifest {
        photos: photo_entries,
        wallpapers: wp_entries,
    };
    let Ok(manifest_json) = serde_json::to_vec(&manifest) else {
        return false;
    };
    if manifest_json.len() > DATA_START - 12 {
        log::warn!("Flash cache manifest too large");
        return false;
    }

    // Align erase length up to 4 KB flash sector boundary
    let erase_len = ((cursor + SECTOR_SIZE - 1) / SECTOR_SIZE) * SECTOR_SIZE;
    if erase_len > part_size {
        return false;
    }

    log::info!(
        "Saving {} photos + {} wallpapers ({} KB) to internal Flash...",
        manifest.photos.len(),
        manifest.wallpapers.len(),
        cursor / 1024
    );

    let rc = unsafe { esp_idf_sys::esp_partition_erase_range(part, 0, erase_len) };
    if rc != 0 {
        log::error!("Flash cache erase failed: rc={rc}");
        return false;
    }

    // Write all blobs first
    for (entry, item) in manifest.photos.iter().zip(photos.iter()) {
        let r = unsafe {
            esp_idf_sys::esp_partition_write(
                part,
                entry.offset as usize,
                item.bytes.as_ptr() as *const _,
                item.bytes.len(),
            )
        };
        if r != 0 {
            log::error!("Flash cache write photo failed: rc={r}");
            return false;
        }
    }
    for (entry, item) in manifest.wallpapers.iter().zip(wallpapers.iter()) {
        let r = unsafe {
            esp_idf_sys::esp_partition_write(
                part,
                entry.offset as usize,
                item.bytes.as_ptr() as *const _,
                item.bytes.len(),
            )
        };
        if r != 0 {
            log::error!("Flash cache write wallpaper failed: rc={r}");
            return false;
        }
    }

    // Write header + manifest LAST so power loss mid-write never corrupts valid magic
    let mut hdr_block = Vec::with_capacity(12 + manifest_json.len());
    hdr_block.extend_from_slice(MAGIC);
    hdr_block.extend_from_slice(&(manifest_json.len() as u32).to_le_bytes());
    hdr_block.extend_from_slice(&manifest_json);

    let r = unsafe {
        esp_idf_sys::esp_partition_write(
            part,
            0,
            hdr_block.as_ptr() as *const _,
            hdr_block.len(),
        )
    };
    if r != 0 {
        log::error!("Flash cache write header failed: rc={r}");
        return false;
    }

    log::info!("Saved internal Flash cache OK ({} KB)", cursor / 1024);
    true
}
