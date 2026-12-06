use serde::{Deserialize, Serialize};

use crate::model::bytes_to_mb;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RebuildEstimate {
    pub estimated_seconds: u64,
    pub human_summary: String,
    pub requires_network: bool,
}

const GIB: f64 = 1_073_741_824.0;
const DOWNLOAD_RATE: f64 = 30.0 * 1_048_576.0;

fn network_estimate(size_bytes: u64, label: &str) -> RebuildEstimate {
    let seconds = ((size_bytes as f64 / DOWNLOAD_RATE) as u64).max(5);
    RebuildEstimate {
        estimated_seconds: seconds,
        human_summary: format!(
            "{}约需 {:.1} GB 流量，预计 {} 秒",
            label,
            size_bytes as f64 / GIB,
            seconds
        ),
        requires_network: true,
    }
}

fn build_estimate(size_bytes: u64, seconds_per_gib: f64, label: &str) -> RebuildEstimate {
    let gib = size_bytes as f64 / GIB;
    let seconds = (gib * seconds_per_gib).max(3.0) as u64;
    RebuildEstimate {
        estimated_seconds: seconds,
        human_summary: format!("{}需全部重新构建，预计 {} 秒", label, seconds),
        requires_network: false,
    }
}

pub fn estimate_rule_rebuild(rule_id: &str, size_bytes: u64) -> RebuildEstimate {
    match rule_id {
        "ai-ollama-models" | "ai-huggingface-hub" | "ai-lmstudio-models" => {
            network_estimate(size_bytes, "重新下载模型")
        }
        "ai-worktrees" | "ai-coding-agents-logs" => RebuildEstimate {
            estimated_seconds: 2,
            human_summary: "仅影响历史索引，无需重建".to_string(),
            requires_network: false,
        },
        "xcode-derived-data" | "xcode-simulators" | "xcode-device-support" => {
            build_estimate(size_bytes, 45.0, "下次全量编译")
        }
        "rust-cargo-cache" => network_estimate(size_bytes, "重新拉取依赖"),
        "node-package-caches" | "python-uv-pip-cache" => {
            network_estimate(size_bytes, "按需重新下载依赖")
        }
        "docker-data" => network_estimate(size_bytes, "重新拉取镜像"),
        _ => build_estimate(size_bytes, 15.0, "按需自动重建"),
    }
}

pub fn estimate_ecosystem_rebuild(ecosystem: &str, size_bytes: u64) -> RebuildEstimate {
    match ecosystem {
        "Node.js" | "Next.js" | "Turborepo" => network_estimate(size_bytes, "重新安装依赖"),
        "Rust" | "SwiftPM" | "CMake" => build_estimate(size_bytes, 45.0, "下次全量编译"),
        "Python" => network_estimate(size_bytes, "重建虚拟环境"),
        "CocoaPods" => network_estimate(size_bytes, "pod install"),
        _ => build_estimate(size_bytes, 30.0, "下次构建"),
    }
}

pub fn ecosystem_hint(ecosystem: &str) -> String {
    match ecosystem {
        "Node.js" | "Next.js" | "Turborepo" => {
            "下次执行包管理器安装时自动重建，不影响源码".to_string()
        }
        "Rust" | "SwiftPM" | "CMake" => "下次构建自动重建，可丢弃".to_string(),
        "Python" => "可用依赖清单重新创建虚拟环境".to_string(),
        "CocoaPods" => "pod install 可随时恢复".to_string(),
        _ => "可随时重新生成".to_string(),
    }
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{:.2} {}", value, UNITS[unit])
    }
}

pub fn human_mb(size_bytes: u64) -> f64 {
    let mb = bytes_to_mb(size_bytes);
    (mb * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_formatting_uses_binary_units() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1_048_576), "1.00 MB");
        assert_eq!(human_size(5 * 1_073_741_824), "5.00 GB");
    }

    #[test]
    fn model_rules_require_network() {
        let estimate = estimate_rule_rebuild("ai-ollama-models", 4 * 1_073_741_824);
        assert!(estimate.requires_network);
        assert!(estimate.estimated_seconds > 60);
    }
}
