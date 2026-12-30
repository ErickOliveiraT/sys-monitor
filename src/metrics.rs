//! Coleta de métricas a partir de /proc e /sys.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Quantidade de amostras mantidas em cada gráfico.
pub const HISTORY: usize = 60;
const SECTOR_BYTES: f64 = 512.0;
const MAX_VOLUMES: usize = 5;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct CpuTimes {
    busy: u64,
    total: u64,
}

impl CpuTimes {
    /// Percentual de uso entre duas leituras.
    fn usage_since(self, prev: CpuTimes) -> f32 {
        let total = self.total.saturating_sub(prev.total);
        let busy = self.busy.saturating_sub(prev.busy);
        if total == 0 {
            return 0.0;
        }
        (busy as f32 / total as f32 * 100.0).clamp(0.0, 100.0)
    }
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Memory {
    pub total: u64,
    pub used: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

#[derive(Clone, Debug)]
pub struct Volume {
    pub mount: String,
    pub total: u64,
    pub used: u64,
    pub percent: f32,
}

#[derive(Default)]
pub struct Metrics {
    pub cpu: VecDeque<f32>,
    pub cores: Vec<f32>,
    pub freq_ghz: Option<f32>,
    pub temp_c: Option<f32>,
    pub memory: Memory,
    pub mem: VecDeque<f32>,
    pub read: VecDeque<f32>,
    pub write: VecDeque<f32>,
    pub volumes: Vec<Volume>,
    pub uptime_s: u64,

    prev_cpu: Vec<CpuTimes>,
    prev_io: HashMap<String, (u64, u64)>,
    prev_at: Option<Instant>,
    temp_path: Option<PathBuf>,
}

impl Metrics {
    pub fn new() -> Self {
        let mut m = Metrics {
            temp_path: find_cpu_temp(),
            ..Default::default()
        };
        // Primeira leitura: apenas estabelece a base para os deltas.
        m.prev_cpu = parse_cpu_times(&read("/proc/stat"));
        m.prev_io = read_io();
        m.prev_at = Some(Instant::now());
        m.sample_gauges();
        m
    }

    pub fn sample(&mut self) {
        let now = Instant::now();
        let elapsed = self
            .prev_at
            .replace(now)
            .map_or(1.0, |t| (now - t).as_secs_f64())
            .max(0.001);

        let cpu = parse_cpu_times(&read("/proc/stat"));
        if cpu.len() == self.prev_cpu.len() && !cpu.is_empty() {
            push(&mut self.cpu, cpu[0].usage_since(self.prev_cpu[0]));
            self.cores = cpu[1..]
                .iter()
                .zip(&self.prev_cpu[1..])
                .map(|(a, b)| a.usage_since(*b))
                .collect();
        }
        self.prev_cpu = cpu;

        let io = read_io();
        let (mut rd, mut wr) = (0u64, 0u64);
        for (dev, (r, w)) in &io {
            // Discos recém-conectados só entram na conta a partir da próxima leitura.
            if let Some((pr, pw)) = self.prev_io.get(dev) {
                rd += r.saturating_sub(*pr);
                wr += w.saturating_sub(*pw);
            }
        }
        self.prev_io = io;
        push(&mut self.read, (rd as f64 * SECTOR_BYTES / elapsed) as f32);
        push(&mut self.write, (wr as f64 * SECTOR_BYTES / elapsed) as f32);

        self.sample_gauges();
        let m = &self.memory;
        push(&mut self.mem, percent(m.used, m.total));
    }

    fn sample_gauges(&mut self) {
        self.memory = parse_memory(&read("/proc/meminfo"));
        self.volumes = read_volumes();
        self.freq_ghz = read_freq();
        self.temp_c = self
            .temp_path
            .as_deref()
            .and_then(read_number)
            .map(|v| v as f32 / 1000.0);
        self.uptime_s = read("/proc/uptime")
            .split('.')
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
    }
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn read_number(path: &Path) -> Option<i64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn push(series: &mut VecDeque<f32>, value: f32) {
    if series.len() == HISTORY {
        series.pop_front();
    }
    series.push_back(value);
}

fn percent(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64 * 100.0) as f32
    }
}

/// Índice 0 é o agregado; os demais são os núcleos lógicos.
fn parse_cpu_times(stat: &str) -> Vec<CpuTimes> {
    stat.lines()
        .take_while(|l| l.starts_with("cpu"))
        .map(|l| {
            // user nice system idle iowait irq softirq steal
            // (guest já está contido em user, por isso é ignorado)
            let v: Vec<u64> = l
                .split_whitespace()
                .skip(1)
                .take(8)
                .filter_map(|n| n.parse().ok())
                .collect();
            let total: u64 = v.iter().sum();
            let idle: u64 = v.iter().skip(3).take(2).sum();
            CpuTimes { busy: total - idle, total }
        })
        .collect()
}

fn parse_memory(meminfo: &str) -> Memory {
    let kib = |key: &str| -> u64 {
        meminfo
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0)
            * 1024
    };
    let (total, swap_total) = (kib("MemTotal"), kib("SwapTotal"));
    Memory {
        total,
        used: total.saturating_sub(kib("MemAvailable")),
        swap_total,
        swap_used: swap_total.saturating_sub(kib("SwapFree")),
    }
}

/// Setores lidos/gravados por disco físico. Dispositivos virtuais (dm, loop,
/// zram, md) ficam de fora para não contar a mesma operação duas vezes.
fn read_io() -> HashMap<String, (u64, u64)> {
    parse_diskstats(&read("/proc/diskstats"))
        .filter(|(dev, _)| Path::new("/sys/block").join(dev).join("device").exists())
        .collect()
}

fn parse_diskstats(text: &str) -> impl Iterator<Item = (String, (u64, u64))> + '_ {
    text.lines().filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let sectors = |i: usize| f.get(i)?.parse::<u64>().ok();
        Some((f.get(2)?.to_string(), (sectors(5)?, sectors(9)?)))
    })
}

/// Pontos de montagem de interesse, sem repetir o mesmo dispositivo.
fn parse_mounts(mounts: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out: Vec<String> = mounts
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (dev, mount, fs) = (f.next()?, f.next()?, f.next()?);
            let real = (dev.starts_with("/dev/") && !dev.starts_with("/dev/loop")) || fs == "zfs";
            let system = mount.starts_with("/boot") || mount.starts_with("/snap/") || mount.starts_with("/var/");
            (real && !system && seen.insert(dev)).then(|| unescape(mount))
        })
        .collect();
    out.sort_by_key(|m| m != "/");
    out.truncate(MAX_VOLUMES);
    out
}

/// O kernel escreve espaços e afins como octal (`\040`).
fn unescape(s: &str) -> String {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\134", "\\")
}

fn read_volumes() -> Vec<Volume> {
    parse_mounts(&read("/proc/self/mounts"))
        .into_iter()
        .filter_map(|mount| {
            let s = rustix::fs::statvfs(mount.as_str()).ok()?;
            let used = s.f_blocks.saturating_sub(s.f_bfree) * s.f_frsize;
            let avail = s.f_bavail * s.f_frsize;
            // Mesmo cálculo do `df`: desconta os blocos reservados ao root.
            (s.f_blocks > 0).then(|| Volume {
                mount,
                total: s.f_blocks * s.f_frsize,
                used,
                percent: percent(used, used + avail),
            })
        })
        .collect()
}

/// Frequência média dos núcleos, em GHz.
fn read_freq() -> Option<f32> {
    let khz: Vec<i64> = fs::read_dir("/sys/devices/system/cpu/cpufreq")
        .ok()?
        .flatten()
        .filter_map(|e| read_number(&e.path().join("scaling_cur_freq")))
        .collect();
    (!khz.is_empty()).then(|| khz.iter().sum::<i64>() as f32 / khz.len() as f32 / 1e6)
}

fn find_cpu_temp() -> Option<PathBuf> {
    let hwmon = fs::read_dir("/sys/class/hwmon").ok().and_then(|dir| {
        dir.flatten().map(|e| e.path()).find(|p| {
            matches!(
                read(p.join("name")).trim(),
                "coretemp" | "k10temp" | "zenpower" | "cpu_thermal"
            ) && p.join("temp1_input").exists()
        })
    });
    if let Some(p) = hwmon {
        return Some(p.join("temp1_input"));
    }
    fs::read_dir("/sys/class/thermal")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| matches!(read(p.join("type")).trim(), "x86_pkg_temp" | "cpu-thermal"))
        .map(|p| p.join("temp"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_usage_counts_iowait_as_idle() {
        let a = parse_cpu_times("cpu  0 0 0 0 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0 0 0\nintr 1\n");
        let b = parse_cpu_times("cpu  20 0 5 60 15 0 0 0 9 0\ncpu0 50 0 0 50 0 0 0 0 0 0\nintr 1\n");
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].usage_since(a[0]), 25.0);
        assert_eq!(b[1].usage_since(a[1]), 50.0);
        // Contadores que retrocedem não podem gerar valores absurdos.
        assert_eq!(a[0].usage_since(b[0]), 0.0);
    }

    #[test]
    fn memory_uses_available() {
        let m = parse_memory("MemTotal: 1000 kB\nMemFree: 10 kB\nMemAvailable: 400 kB\nSwapCached: 7 kB\nSwapTotal: 50 kB\nSwapFree: 20 kB\n");
        assert_eq!(
            m,
            Memory { total: 1_024_000, used: 614_400, swap_total: 51_200, swap_used: 30_720 }
        );
    }

    #[test]
    fn mounts_are_filtered_and_deduplicated() {
        let m = parse_mounts(
            "/dev/loop0 /snap/x/1 squashfs ro 0 0\n/dev/sdb1 /media/Meu\\040HD ext4 rw 0 0\n\
             tmpfs /tmp tmpfs rw 0 0\n/dev/sda2 / ext4 rw 0 0\n/dev/sda2 /bind ext4 rw 0 0\n\
             /dev/sda1 /boot/efi vfat rw 0 0\n",
        );
        assert_eq!(m, ["/", "/media/Meu HD"]);
    }

    #[test]
    fn diskstats_sectors() {
        let v: Vec<_> = parse_diskstats("259 0 nvme0n1 63 11 155 28 32 21 100 11 0 17 15\n").collect();
        assert_eq!(v, [("nvme0n1".to_string(), (155, 100))]);
    }

    #[test]
    fn history_is_bounded() {
        let mut s = VecDeque::new();
        (0..HISTORY + 5).for_each(|i| push(&mut s, i as f32));
        assert_eq!((s.len(), s[0]), (HISTORY, 5.0));
    }
}
