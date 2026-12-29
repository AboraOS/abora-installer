//! Finding the disks and partitions Abora can be installed on, from
//! `lsblk -J`. The same rules as the Shell installer's `collect_disks`,
//! `list_disk_partitions` and `find_existing_esp`:
//!
//! - a disk that holds anything mounted (the install media, a live swap) is
//!   never offered;
//! - loop, optical, floppy, RAM and zram devices are never offered;
//! - for "Use an existing partition", only partitions that are not mounted,
//!   hold nothing else (LVM, LUKS) and aren't the EFI partition.

use std::process::Command;

use serde_json::Value;

pub const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub path: String,
    pub size: String,
    pub model: String,
    /// The partitions that can be reused, and the disk's EFI partition.
    pub partitions: Vec<Partition>,
    pub esp: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Partition {
    pub path: String,
    /// "476.9G  ext4  (Data)"
    pub description: String,
}

/// Bytes the way the Shell shows them: one decimal and G or M.
pub fn human_size(bytes: u64) -> String {
    let gib = 1024.0 * 1024.0 * 1024.0;
    let mib = 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= gib {
        format!("{:.1}G", value / gib)
    } else if value >= mib {
        format!("{:.1}M", value / mib)
    } else {
        format!("{bytes}B")
    }
}

fn text(node: &Value, key: &str) -> String {
    match node.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn size(node: &Value) -> u64 {
    match node.get("size") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn children(node: &Value) -> Vec<Value> {
    match node.get("children") {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    }
}

fn is_mounted(node: &Value) -> bool {
    let listed = match node.get("mountpoints") {
        Some(Value::Array(points)) => points
            .iter()
            .any(|p| matches!(p, Value::String(s) if !s.is_empty())),
        _ => false,
    };
    listed || !text(node, "mountpoint").is_empty()
}

/// Whether this node, or anything inside it, is mounted.
fn anything_mounted(node: &Value) -> bool {
    is_mounted(node) || children(node).iter().any(anything_mounted)
}

fn device_path(node: &Value) -> String {
    let path = text(node, "path");
    if path.is_empty() {
        format!("/dev/{}", text(node, "name"))
    } else {
        path
    }
}

/// The disks in `lsblk -J -b -o NAME,PATH,SIZE,MODEL,TYPE,FSTYPE,PARTTYPE,LABEL,MOUNTPOINTS` output.
pub fn parse(json: &str) -> Vec<Disk> {
    let Ok(root) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let Some(Value::Array(devices)) = root.get("blockdevices") else {
        return Vec::new();
    };
    let mut disks = Vec::new();
    for device in devices {
        let name = text(device, "name");
        if text(device, "type") != "disk" {
            continue;
        }
        if ["fd", "loop", "ram", "sr", "zram"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            continue;
        }
        if anything_mounted(device) {
            continue;
        }
        let mut partitions = Vec::new();
        let mut esp = None;
        for part in children(device) {
            if text(&part, "type") != "part" {
                continue;
            }
            let part_type = text(&part, "parttype").to_lowercase();
            if part_type == ESP_TYPE {
                esp.get_or_insert_with(|| device_path(&part));
                continue;
            }
            if is_mounted(&part) || !children(&part).is_empty() {
                continue;
            }
            let fstype = text(&part, "fstype");
            let mut description = format!(
                "{}  {}",
                human_size(size(&part)),
                if fstype.is_empty() {
                    "no filesystem".to_string()
                } else {
                    fstype
                }
            );
            let label = text(&part, "label");
            if !label.is_empty() {
                description.push_str(&format!("  ({label})"));
            }
            partitions.push(Partition {
                path: device_path(&part),
                description,
            });
        }
        let model = text(device, "model");
        disks.push(Disk {
            path: device_path(device),
            size: human_size(size(device)),
            model: if model.is_empty() {
                "Unknown model".into()
            } else {
                model
            },
            partitions,
            esp,
        });
    }
    disks
}

/// The disks of this machine. Empty if lsblk can't be run.
pub fn disks() -> Vec<Disk> {
    let output = Command::new("lsblk")
        .args([
            "-J",
            "-b",
            "-e",
            "7,11",
            "-o",
            "NAME,PATH,SIZE,MODEL,TYPE,FSTYPE,PARTTYPE,LABEL,MOUNTPOINTS",
        ])
        .output();
    match output {
        Ok(output) if output.status.success() => parse(&String::from_utf8_lossy(&output.stdout)),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "blockdevices": [
        {"name":"sda","path":"/dev/sda","size":32010928128,"model":"SanDisk USB","type":"disk",
         "fstype":"iso9660","parttype":null,"label":"ABORA","mountpoints":[null],
         "children":[{"name":"sda1","path":"/dev/sda1","size":2000000000,"type":"part","fstype":"iso9660",
                      "parttype":"0x0","label":"ABORA","mountpoints":["/iso"]}]},
        {"name":"nvme0n1","path":"/dev/nvme0n1","size":512110190592,"model":"Samsung SSD 980 ","type":"disk",
         "mountpoints":[null],
         "children":[
           {"name":"nvme0n1p1","path":"/dev/nvme0n1p1","size":272629760,"type":"part","fstype":"vfat",
            "parttype":"C12A7328-F81F-11D2-BA4B-00A0C93EC93B","label":"SYSTEM","mountpoints":[null]},
           {"name":"nvme0n1p2","path":"/dev/nvme0n1p2","size":16777216,"type":"part","fstype":null,
            "parttype":"e3c9e316-0b5c-4db8-817d-f92df00215ae","label":null,"mountpoints":[null]},
           {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","size":250000000000,"type":"part","fstype":"ntfs",
            "parttype":"ebd0a0a2-b9e5-4433-87c0-68b6b72699c7","label":"Windows","mountpoints":[null]},
           {"name":"nvme0n1p4","path":"/dev/nvme0n1p4","size":200000000000,"type":"part","fstype":"crypto_LUKS",
            "mountpoints":[null],"children":[{"name":"luks-x","type":"crypt","mountpoints":[null]}]}
         ]},
        {"name":"sdb","path":"/dev/sdb","size":1000204886016,"model":null,"type":"disk","mountpoints":[null]},
        {"name":"sdc","path":"/dev/sdc","size":8000000000,"model":"Old","type":"disk","mountpoints":[null],
         "children":[{"name":"sdc1","path":"/dev/sdc1","size":8000000000,"type":"part","mountpoints":["[SWAP]"]}]},
        {"name":"zram0","path":"/dev/zram0","size":8000000000,"type":"disk","mountpoints":["[SWAP]"]},
        {"name":"loop0","path":"/dev/loop0","size":1000,"type":"loop","mountpoints":["/nix/.ro-store"]}
      ]
    }"#;

    #[test]
    fn offers_the_right_disks_and_partitions() {
        let disks = parse(SAMPLE);
        let paths: Vec<&str> = disks.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(
            paths,
            ["/dev/nvme0n1", "/dev/sdb"],
            "not the install USB, the swap disk, zram or loop"
        );

        let nvme = &disks[0];
        assert_eq!(nvme.model, "Samsung SSD 980");
        assert_eq!(nvme.size, "476.9G");
        assert_eq!(nvme.esp.as_deref(), Some("/dev/nvme0n1p1"));
        let parts: Vec<(&str, &str)> = nvme
            .partitions
            .iter()
            .map(|p| (p.path.as_str(), p.description.as_str()))
            .collect();
        assert_eq!(
            parts,
            [
                ("/dev/nvme0n1p2", "16.0M  no filesystem"),
                ("/dev/nvme0n1p3", "232.8G  ntfs  (Windows)")
            ],
            "not the EFI partition, not the unlocked LUKS partition"
        );

        assert_eq!(disks[1].model, "Unknown model");
        assert!(disks[1].esp.is_none() && disks[1].partitions.is_empty());
    }

    #[test]
    fn bad_output_offers_nothing() {
        assert!(parse("not json").is_empty());
        assert!(parse("{}").is_empty());
    }
}
