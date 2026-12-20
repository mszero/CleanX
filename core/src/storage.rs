use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Command;

use crate::model::bytes_to_mb;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub disk_id: String,
    pub name: String,
    pub mount_point: Option<String>,
    pub roles: Vec<String>,
    pub capacity_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub internal: bool,
    pub is_boot: bool,
    pub is_data: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerInfo {
    pub container_id: String,
    pub capacity_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub volumes: Vec<VolumeInfo>,
    pub internal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartitionInfo {
    pub device_id: String,
    pub content: String,
    pub size_bytes: u64,
    pub container_id: Option<String>,
    #[serde(default)]
    pub mount_point: Option<String>,
    pub volume_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskInfo {
    pub disk_id: String,
    pub size_bytes: u64,
    pub partitions: Vec<PartitionInfo>,
    pub volume_name: Option<String>,
    pub filesystem: Option<String>,
    pub mount_point: Option<String>,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub removable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageOverview {
    pub physical_bytes: u64,
    pub allocated_bytes: u64,
    pub system_bytes: u64,
    pub data_bytes: u64,
    pub reusable_bytes: u64,
    pub app_bytes: u64,
    pub free_bytes: u64,
    pub used_fraction: f64,
    pub disks: Vec<DiskInfo>,
    pub containers: Vec<ContainerInfo>,
    pub generated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryUsage {
    pub category: String,
    pub bytes: u64,
    pub mb: f64,
    pub top: Vec<UsageEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageEntry {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub mb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageReport {
    pub session_id: String,
    pub scanned_at: String,
    pub total_bytes: u64,
    pub categories: Vec<CategoryUsage>,
    pub largest_files: Vec<UsageEntry>,
    pub notes: Vec<String>,
    #[serde(default)]
    pub entries: Vec<UsageEntry>,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub mount_point: Option<String>,
    #[serde(default)]
    pub file_count: u64,
    #[serde(default)]
    pub dir_count: u64,
    #[serde(default)]
    pub hidden_file_count: u64,
    #[serde(default)]
    pub root_kind: String,
}

#[derive(Debug, Deserialize)]
struct DiskList {
    #[serde(rename = "AllDisksAndPartitions")]
    disks: Vec<RawDisk>,
}

#[derive(Debug, Deserialize)]
struct RawDisk {
    #[serde(rename = "DeviceIdentifier")]
    device_id: String,
    #[serde(rename = "Size", default)]
    size: u64,
    #[serde(rename = "Partitions", default)]
    partitions: Vec<RawPartition>,
    #[serde(rename = "APFSPhysicalStores", default)]
    stores: Vec<PhysicalStore>,
    #[serde(rename = "APFSVolumes", default)]
    volumes: Vec<RawVolume>,
    #[serde(rename = "Content", default)]
    content: String,
    #[serde(rename = "OSInternal", default)]
    os_internal: bool,
    #[serde(rename = "RemovableMedia", default)]
    removable: bool,
}

#[derive(Debug, Deserialize)]
struct PhysicalStore {
    #[serde(rename = "DeviceIdentifier")]
    device_id: String,
}

#[derive(Debug, Deserialize)]
struct RawPartition {
    #[serde(rename = "MountPoint", default)]
    mount_point: Option<String>,
    #[serde(rename = "VolumeName", default)]
    name: Option<String>,
    #[serde(rename = "DeviceIdentifier")]
    device_id: String,
    #[serde(rename = "Content", default)]
    content: String,
    #[serde(rename = "Size", default)]
    size: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct RawVolume {
    #[serde(rename = "DeviceIdentifier", default)]
    device_id: String,
    #[serde(rename = "VolumeName", default)]
    name: String,
    #[serde(rename = "MountPoint", default)]
    mount_point: Option<String>,
    #[serde(rename = "CapacityInUse", default)]
    used: u64,
    #[serde(rename = "Size", default)]
    size: u64,
    #[serde(rename = "OSInternal", default)]
    os_internal: bool,
    #[serde(rename = "MountedSnapshots", default)]
    snapshots: Vec<RawSnapshot>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawSnapshot {
    #[serde(rename = "SnapshotMountPoint", default)]
    mount_point: Option<String>,
}

fn diskutil_list(physical: bool) -> Result<DiskList> {
    let mut command = Command::new("/usr/sbin/diskutil");
    command.args(["list", "-plist"]);
    if physical {
        command.arg("physical");
    }
    let output = command.output().context("无法执行 diskutil list")?;
    anyhow::ensure!(output.status.success(), "diskutil list 返回错误");
    plist::from_bytes::<DiskList>(&output.stdout).context("无法解析磁盘列表")
}

#[derive(Deserialize)]
struct ApfsList {
    #[serde(rename = "Containers")]
    containers: Vec<ApfsSpace>,
}

#[derive(Deserialize)]
struct ApfsSpace {
    #[serde(rename = "ContainerReference", alias = "APFSContainerReference")]
    id: String,
    #[serde(rename = "CapacityFree")]
    free: u64,
}

fn apfs_free() -> HashMap<String, u64> {
    Command::new("/usr/sbin/diskutil")
        .args(["apfs", "list", "-plist"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| plist::from_bytes::<ApfsList>(&out.stdout).ok())
        .map(|list| {
            list.containers
                .into_iter()
                .map(|item| (item.id, item.free))
                .collect()
        })
        .unwrap_or_default()
}

fn space_on_device(id: &str, field: &str) -> Option<u64> {
    query_disk_info(id)?.get(field)?.as_unsigned_integer()
}

fn parse_disks(list: DiskList) -> (Vec<DiskInfo>, Vec<ContainerInfo>) {
    let mut disks = Vec::new();
    let mut containers = Vec::new();
    let mut container_map = HashMap::new();
    for raw in list.disks {
        if raw.content == "Apple_APFS_Container" {
            for store in &raw.stores {
                container_map.insert(store.device_id.clone(), raw.device_id.clone());
            }
            containers.push(build_container(raw));
        } else if !raw.partitions.is_empty() {
            disks.push(DiskInfo {
                disk_id: raw.device_id,
                size_bytes: raw.size,
                volume_name: None,
                filesystem: Some(raw.content.clone()),
                mount_point: None,
                used_bytes: 0,
                free_bytes: 0,
                removable: raw.removable,
                partitions: raw
                    .partitions
                    .iter()
                    .map(|partition| PartitionInfo {
                        device_id: partition.device_id.clone(),
                        content: partition.content.clone(),
                        size_bytes: partition.size,
                        container_id: None,
                        volume_name: partition.name.clone(),
                        mount_point: partition.mount_point.clone(),
                    })
                    .collect(),
            });
        }
    }
    for disk in &mut disks {
        for partition in &mut disk.partitions {
            partition.container_id = container_map.get(&partition.device_id).cloned();
        }
    }
    apply_disk_info(&mut disks);
    (disks, containers)
}

fn apply_disk_info(disks: &mut [DiskInfo]) {
    for disk in disks.iter_mut() {
        if disk.disk_id == "disk0" {
            if let Some(media) = query_disk_info("disk0").and_then(|dict| {
                dict.get("MediaName")
                    .and_then(|value| value.as_string())
                    .map(|value| value.to_string())
            }) {
                disk.volume_name = Some(media);
            }
            continue;
        }
        let Some(dict) = query_disk_info(&disk.disk_id) else {
            continue;
        };
        disk.volume_name = disk
            .volume_name
            .clone()
            .or_else(|| {
                dict.get("VolumeName")
                    .and_then(|value| value.as_string())
                    .map(|value| value.to_string())
            })
            .filter(|value| !value.is_empty());
        disk.mount_point = disk
            .mount_point
            .clone()
            .or_else(|| {
                dict.get("MountPoint")
                    .and_then(|value| value.as_string())
                    .map(|value| value.to_string())
            })
            .filter(|value| !value.is_empty());
        disk.filesystem = disk.filesystem.clone().or_else(|| {
            dict.get("FilesystemName")
                .and_then(|value| value.as_string())
                .map(|value| value.to_string())
        });
        disk.used_bytes = dict
            .get("CapacityInUse")
            .and_then(|value| value.as_unsigned_integer())
            .unwrap_or(0);
        disk.free_bytes = dict
            .get("APFSContainerFree")
            .and_then(|value| value.as_unsigned_integer())
            .unwrap_or(0)
            .max(
                dict.get("FreeSpace")
                    .and_then(|value| value.as_unsigned_integer())
                    .unwrap_or(0),
            );
        disk.removable = dict
            .get("RemovableMedia")
            .and_then(|value| value.as_boolean())
            .unwrap_or(disk.removable);
    }
}

fn query_disk_info(device_id: &str) -> Option<plist::Dictionary> {
    let output = Command::new("/usr/sbin/diskutil")
        .args(["info", "-plist", device_id])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    plist::from_bytes::<plist::Value>(&output.stdout)
        .ok()?
        .as_dictionary()
        .cloned()
}

fn is_snapshot_record(device_id: &str) -> bool {
    let rest = device_id.trim_start_matches("disk");
    let mut parts = rest.split('s');
    let _ = parts.next();
    let slices: Vec<&str> = parts.collect();
    slices.len() >= 2
}

fn build_container(raw: RawDisk) -> ContainerInfo {
    let capacity = if raw.size > 0 {
        raw.size
    } else {
        raw.volumes.first().map(|volume| volume.size).unwrap_or(0)
    };
    let used: u64 = raw
        .volumes
        .iter()
        .filter(|v| !is_snapshot_record(&v.device_id))
        .map(|volume| volume.used)
        .sum();
    let free = capacity.saturating_sub(used);
    let mut seen = std::collections::HashSet::new();
    let volumes = raw
        .volumes
        .into_iter()
        .filter(|volume| !is_snapshot_record(&volume.device_id))
        .filter(|volume| seen.insert(volume.device_id.clone()))
        .map(|volume| {
            let is_boot = volume
                .snapshots
                .iter()
                .any(|snapshot| snapshot.mount_point.as_deref() == Some("/"))
                || volume.mount_point.as_deref() == Some("/");
            let is_data = volume
                .mount_point
                .as_deref()
                .map(|mount| mount == "/System/Volumes/Data")
                .unwrap_or(false);
            VolumeInfo {
                disk_id: volume.device_id,
                name: volume.name,
                mount_point: if is_boot {
                    Some("/".into())
                } else {
                    volume.mount_point
                },
                roles: Vec::new(),
                capacity_bytes: volume.size,
                used_bytes: volume.used,
                free_bytes: free,
                internal: volume.os_internal || raw.os_internal,
                is_boot,
                is_data,
            }
        })
        .collect();
    ContainerInfo {
        container_id: raw.device_id,
        capacity_bytes: capacity,
        used_bytes: used,
        free_bytes: free,
        volumes,
        internal: raw.os_internal,
    }
}

pub fn overview_with(app_bytes: u64, reusable_bytes: u64) -> Result<StorageOverview> {
    // Physical stores and synthesized APFS containers are separate diskutil records.
    // Use the physical list as the only source of whole-disk capacities.
    let (mut physical, all, free_map) = std::thread::scope(|scope| -> Result<_> {
        let devices = scope.spawn(|| diskutil_list(true));
        let free = scope.spawn(apfs_free);
        let list = diskutil_list(false)?;
        Ok((
            devices
                .join()
                .map_err(|_| anyhow::anyhow!("无法读取物理磁盘"))??,
            list,
            free.join().unwrap_or_default(),
        ))
    })?;
    physical
        .disks
        .retain(|d| !d.partitions.is_empty() && d.content != "Apple_APFS_Container");
    physical.disks.extend(
        all.disks
            .into_iter()
            .filter(|d| d.content == "Apple_APFS_Container"),
    );
    let (disks, mut containers) = parse_disks(physical);
    let physical_bytes: u64 = disks.iter().map(|d| d.size_bytes).sum();
    anyhow::ensure!(physical_bytes > 0, "未取得物理磁盘容量");
    let partitions: Vec<_> = disks.iter().flat_map(|d| &d.partitions).collect();
    containers.retain(|c| {
        partitions
            .iter()
            .any(|p| p.container_id.as_ref() == Some(&c.container_id))
    });
    let mut system_bytes = 0u64;
    let mut data_bytes = 0u64;
    let mut free_bytes = 0u64;
    for container in &mut containers {
        let user_space = partitions.iter().any(|p| {
            p.container_id.as_ref() == Some(&container.container_id)
                && !matches!(p.content.as_str(), "Apple_APFS_ISC" | "Apple_APFS_Recovery")
        });
        let measured = free_map.get(&container.container_id).copied().or_else(|| {
            if !user_space {
                return None;
            }
            let mounted = container
                .volumes
                .iter()
                .find(|v| v.is_data)
                .or_else(|| container.volumes.iter().find(|v| v.mount_point.is_some()))?;
            space_on_device(&mounted.disk_id, "APFSContainerFree")
        });
        if let Some(free) = measured {
            container.free_bytes = free.min(container.capacity_bytes);
            container.used_bytes = container.capacity_bytes - container.free_bytes;
            for vol in &mut container.volumes {
                vol.free_bytes = container.free_bytes;
            }
        }
        if !user_space {
            continue;
        }
        for volume in &container.volumes {
            if volume.is_boot {
                system_bytes = system_bytes.max(volume.used_bytes);
            }
            if volume.is_data {
                data_bytes = data_bytes.max(volume.used_bytes);
            }
        }
        if container.volumes.iter().any(|v| v.mount_point.is_some()) {
            anyhow::ensure!(measured.is_some(), "无法读取 APFS 容器可用容量");
            free_bytes = free_bytes.saturating_add(container.free_bytes);
        }
    }
    for p in partitions {
        if p.container_id.is_none()
            && p.mount_point
                .as_deref()
                .is_some_and(|m| m.starts_with("/Volumes/"))
        {
            let free =
                space_on_device(&p.device_id, "FreeSpace").context("无法读取已挂载分区可用容量")?;
            free_bytes = free_bytes.saturating_add(free.min(p.size_bytes));
        }
    }
    anyhow::ensure!(free_bytes <= physical_bytes, "磁盘容量不一致，请重新读取");
    let allocated_bytes = containers.iter().map(|c| c.capacity_bytes).sum();
    let used_fraction = (physical_bytes - free_bytes) as f64 / physical_bytes as f64;
    Ok(StorageOverview {
        physical_bytes,
        allocated_bytes,
        system_bytes,
        data_bytes,
        reusable_bytes,
        app_bytes,
        free_bytes,
        used_fraction,
        disks,
        containers,
        generated_at: crate::session::now_rfc3339(),
    })
}

pub fn overview() -> Result<StorageOverview> {
    overview_with(0, 0)
}

pub fn category_usage_with_path(
    home: &std::path::Path,
    target: Option<&std::path::Path>,
) -> Result<UsageReport> {
    if let Some(target) = target {
        let report = crate::browse::browse(home, Some(target))?;
        let entries = report
            .entries
            .iter()
            .map(|entry| UsageEntry {
                name: entry.name.clone(),
                path: entry.path.clone(),
                bytes: entry.bytes,
                mb: entry.mb,
            })
            .collect::<Vec<_>>();
        return Ok(UsageReport {
            session_id: uuid::Uuid::new_v4().to_string(),
            scanned_at: report.scanned_at.clone(),
            total_bytes: report.bytes,
            categories: Vec::new(),
            largest_files: entries.iter().take(30).cloned().collect(),
            notes: report.notes.clone(),
            entries,
            path: report.path.clone(),
            mount_point: report.mount_point.clone(),
            file_count: report.file_count,
            dir_count: report.dir_count,
            hidden_file_count: report.hidden_file_count,
            root_kind: "directory".to_string(),
        });
    }
    let mut categories = Vec::new();
    let mut notes = Vec::new();

    let apps = scan_children(&[std::path::Path::new("/Applications")], 40)
        .into_iter()
        .map(|entry| UsageEntry {
            name: entry.name.trim_end_matches(".app").to_string(),
            ..entry
        })
        .collect::<Vec<_>>();
    let app_bytes: u64 = apps.iter().map(|entry| entry.bytes).sum();
    categories.push(CategoryUsage {
        category: "apps".to_string(),
        bytes: app_bytes,
        mb: bytes_to_mb(app_bytes),
        top: apps,
    });

    let user_files = scan_children(
        &[
            &home.join("Documents"),
            &home.join("Desktop"),
            &home.join("Downloads"),
            &home.join("Movies"),
            &home.join("Pictures"),
        ],
        40,
    );
    let user_bytes: u64 = user_files.iter().map(|entry| entry.bytes).sum();
    categories.push(CategoryUsage {
        category: "user_files".to_string(),
        bytes: user_bytes,
        mb: bytes_to_mb(user_bytes),
        top: user_files,
    });

    let library = scan_children(&[&home.join("Library")], 40);
    let library_bytes: u64 = library.iter().map(|entry| entry.bytes).sum();
    categories.push(CategoryUsage {
        category: "library".to_string(),
        bytes: library_bytes,
        mb: bytes_to_mb(library_bytes),
        top: library,
    });

    let xcode = scan_children(&[&home.join("Library/Developer")], 30);
    let xcode_bytes: u64 = xcode.iter().map(|entry| entry.bytes).sum();
    if xcode_bytes > 0 {
        categories.push(CategoryUsage {
            category: "developer".to_string(),
            bytes: xcode_bytes,
            mb: bytes_to_mb(xcode_bytes),
            top: xcode,
        });
    } else {
        notes.push("未发现 Xcode / 开发者缓存".to_string());
    }

    categories.sort_by_key(|category| std::cmp::Reverse(category.bytes));
    let total_bytes: u64 = categories.iter().map(|category| category.bytes).sum();
    let mut largest_files: Vec<UsageEntry> = categories
        .iter()
        .flat_map(|category| category.top.iter().cloned())
        .collect();
    largest_files.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
    largest_files.truncate(30);

    let mut entries: Vec<UsageEntry> = categories
        .iter()
        .flat_map(|category| category.top.iter().cloned())
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
    Ok(UsageReport {
        session_id: uuid::Uuid::new_v4().to_string(),
        scanned_at: crate::session::now_rfc3339(),
        total_bytes,
        categories,
        largest_files,
        notes,
        entries,
        path: home.display().to_string(),
        mount_point: None,
        file_count: 0,
        dir_count: 0,
        hidden_file_count: 0,
        root_kind: "overview".to_string(),
    })
}

pub fn category_usage(home: &std::path::Path) -> Result<UsageReport> {
    category_usage_with_path(home, None)
}

fn scan_children(roots: &[&std::path::Path], limit: usize) -> Vec<UsageEntry> {
    let mut entries = Vec::new();
    for root in roots {
        let Ok(read_dir) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in read_dir.flatten() {
            let path = entry.path();
            let meta = match std::fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let bytes = if meta.is_dir() {
                crate::size::dir_size(&path)
            } else {
                meta.len()
            };
            if bytes < 1_048_576 {
                continue;
            }
            let name = entry
                .file_name()
                .to_string_lossy()
                .trim_end_matches(".app")
                .to_string();
            entries.push(UsageEntry {
                name,
                path: path.display().to_string(),
                bytes,
                mb: bytes_to_mb(bytes),
            });
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.bytes));
    entries.truncate(limit);
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_usage_sums_volumes() {
        let plist = r#"
        <plist version="1.0"><dict>
          <key>AllDisksAndPartitions</key><array>
            <dict>
              <key>Content</key><string>Apple_APFS_Container</string>
              <key>DeviceIdentifier</key><string>disk9</string>
              <key>Size</key><integer>1000</integer>
              <key>OSInternal</key><true/>
              <key>APFSVolumes</key><array>
                <dict><key>DeviceIdentifier</key><string>disk9s1</string>
                  <key>VolumeName</key><string>Macintosh HD</string>
                  <key>CapacityInUse</key><integer>200</integer>
                  <key>Size</key><integer>1000</integer>
                  <key>MountedSnapshots</key><array>
                    <dict><key>SnapshotMountPoint</key><string>/</string></dict>
                  </array>
                </dict>
                <dict><key>DeviceIdentifier</key><string>disk9s5</string>
                  <key>VolumeName</key><string>Data</string>
                  <key>MountPoint</key><string>/System/Volumes/Data</string>
                  <key>CapacityInUse</key><integer>500</integer>
                  <key>Size</key><integer>1000</integer>
                </dict>
              </array>
            </dict>
          </array>
        </dict></plist>
        "#;
        let list: DiskList = plist::from_bytes(plist.as_bytes()).unwrap();
        let (_, containers) = parse_disks(list);
        assert_eq!(containers.len(), 1);
        assert_eq!(containers[0].used_bytes, 700);
        assert_eq!(containers[0].free_bytes, 300);
        assert!(containers[0].volumes[0].is_boot);
        assert!(containers[0].volumes[1].is_data);
    }
}
