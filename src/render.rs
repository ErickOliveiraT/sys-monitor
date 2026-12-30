//! Desenho do widget. Todas as medidas são lógicas e multiplicadas por `scale`.

use std::collections::VecDeque;

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, Shader, SpreadMode, Stroke, Transform,
};

use crate::metrics::{HISTORY, Metrics};
use crate::text::{Face, Fonts};

pub const WIDTH: f32 = 340.0;
const MARGIN: f32 = 12.0;
const PAD: f32 = 14.0;
const GAP: f32 = 10.0;
const HEADER: f32 = 42.0;
const INNER_X: f32 = MARGIN + PAD;
const INNER_W: f32 = WIDTH - 2.0 * INNER_X;
const TITLE_H: f32 = 40.0;
const PLOT_H: f32 = 54.0;
const NUMBER_W: f32 = 92.0;
const CORES_H: f32 = 24.0;
const VOLUME_H: f32 = 34.0;
const CLOSE: f32 = 22.0;

// Leitura e gravação dividem o mesmo gráfico e foram validadas para daltonismo;
// as demais cores ficam em cartões separados, sempre com rótulo.
const BACKGROUND: u32 = 0x0e1016;
const SURFACE: u32 = 0x181b23;
const GRID: u32 = 0x2a2e39;
const INK: u32 = 0xf0f1f4;
const INK_2: u32 = 0x9ea3b0;
const CPU: u32 = 0x338ced;
const MEM: u32 = 0xe24d8b;
const READ: u32 = 0x00a888;
const WRITE: u32 = 0xe76624;
const VOLUME: u32 = 0x9887ef;
const WARNING: u32 = 0xfbb315;
const CRITICAL: u32 = 0xdc3c3d;

fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

fn rgba(hex: u32, alpha: f32) -> Color {
    let mut c = rgb(hex);
    c.set_alpha(alpha);
    c
}

#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn contains(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

fn close_rect() -> Rect {
    Rect { x: WIDTH - MARGIN - CLOSE, y: 11.0, w: CLOSE, h: CLOSE }
}

/// `pos` em coordenadas lógicas.
pub fn hits_close(pos: (f32, f32)) -> bool {
    close_rect().contains(pos)
}

/// Altura lógica: varia com a presença de swap e o número de volumes.
pub fn height(m: &Metrics) -> f32 {
    HEADER + cpu_height() + GAP + mem_height(m) + GAP + disk_height(m) + MARGIN
}

fn cpu_height() -> f32 {
    TITLE_H + PLOT_H + 14.0 + CORES_H + PAD
}

fn mem_height(m: &Metrics) -> f32 {
    TITLE_H + PLOT_H + if m.memory.swap_total > 0 { 28.0 } else { 0.0 } + PAD
}

fn disk_height(m: &Metrics) -> f32 {
    TITLE_H + PLOT_H + 20.0 + m.volumes.len() as f32 * VOLUME_H + PAD
}

pub struct View<'a> {
    pub metrics: &'a Metrics,
    pub fonts: &'a Fonts,
    pub hostname: &'a str,
    pub scale: f32,
    pub opacity: f32,
    pub interval_s: f32,
    /// Posição do ponteiro em coordenadas lógicas, se estiver sobre o widget.
    pub hover: Option<(f32, f32)>,
}

pub fn render(view: &View) -> Pixmap {
    let (w, h) = pixel_size(view.metrics, view.scale);
    let mut c = Canvas {
        pm: Pixmap::new(w, h).expect("dimensões válidas"),
        view,
        tooltip: None,
    };
    c.background();
    c.header();
    let mut y = HEADER;
    c.cpu(y);
    y += cpu_height() + GAP;
    c.memory(y);
    y += mem_height(view.metrics) + GAP;
    c.disk(y);
    c.draw_tooltip();
    c.pm
}

pub fn pixel_size(m: &Metrics, scale: f32) -> (u32, u32) {
    ((WIDTH * scale).round() as u32, (height(m) * scale).round() as u32)
}

struct Series<'a> {
    data: &'a VecDeque<f32>,
    color: u32,
}

struct Canvas<'a> {
    pm: Pixmap,
    view: &'a View<'a>,
    tooltip: Option<(f32, f32, String)>,
}

impl Canvas<'_> {
    fn ts(&self) -> Transform {
        Transform::from_scale(self.view.scale, self.view.scale)
    }

    fn fill(&mut self, path: &Path, color: Color) {
        self.fill_shader(path, Shader::SolidColor(color));
    }

    fn fill_shader(&mut self, path: &Path, shader: Shader) {
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        let ts = self.ts();
        self.pm.fill_path(path, &paint, FillRule::Winding, ts, None);
    }

    fn stroke(&mut self, path: &Path, color: Color, width: f32) {
        let paint = Paint { shader: Shader::SolidColor(color), anti_alias: true, ..Default::default() };
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        let ts = self.ts();
        self.pm.stroke_path(path, &paint, &stroke, ts, None);
    }

    fn round_rect(&mut self, r: Rect, radius: f32, color: Color) {
        if let Some(p) = rounded(r, radius, radius) {
            self.fill(&p, color);
        }
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), color: Color, width: f32) {
        let mut pb = PathBuilder::new();
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
        if let Some(p) = pb.finish() {
            self.stroke(&p, color, width);
        }
    }

    fn dot(&mut self, x: f32, y: f32, r: f32, color: Color) {
        if let Some(p) = PathBuilder::from_circle(x, y, r) {
            self.fill(&p, color);
        }
    }

    fn text(&mut self, s: &str, face: Face, size: f32, x: f32, y: f32, color: u32) {
        let k = self.view.scale;
        self.view.fonts.draw(&mut self.pm, s, face, size * k, x * k, y * k, rgb(color));
    }

    fn text_width(&self, s: &str, face: Face, size: f32) -> f32 {
        let k = self.view.scale;
        self.view.fonts.width(s, face, size * k) / k
    }

    fn text_right(&mut self, s: &str, face: Face, size: f32, right: f32, y: f32, color: u32) {
        let w = self.text_width(s, face, size);
        self.text(s, face, size, right - w, y, color);
    }

    /// Encurta com reticências o que não couber em `max`.
    fn elide(&self, s: &str, face: Face, size: f32, max: f32) -> String {
        if self.text_width(s, face, size) <= max {
            return s.to_string();
        }
        let mut chars: Vec<char> = s.chars().collect();
        while chars.pop().is_some() {
            let t: String = chars.iter().chain(&['…']).collect();
            if self.text_width(&t, face, size) <= max {
                return t;
            }
        }
        String::new()
    }

    fn background(&mut self) {
        let h = height(self.view.metrics);
        let r = Rect { x: 0.0, y: 0.0, w: WIDTH, h };
        self.round_rect(r, 22.0, rgba(BACKGROUND, self.view.opacity));
        let inset = Rect { x: 0.5, y: 0.5, w: WIDTH - 1.0, h: h - 1.0 };
        if let Some(p) = rounded(inset, 21.5, 21.5) {
            self.stroke(&p, rgba(0xffffff, 0.10), 1.0);
        }
    }

    fn header(&mut self) {
        let y = 27.0;
        let mut right = WIDTH - INNER_X;
        if let Some(pos) = self.view.hover {
            let r = close_rect();
            let active = r.contains(pos);
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            self.dot(cx, cy, r.w / 2.0, rgb(if active { CRITICAL } else { GRID }));
            let d = 3.5;
            self.line((cx - d, cy - d), (cx + d, cy + d), rgb(INK), 1.5);
            self.line((cx - d, cy + d), (cx + d, cy - d), rgb(INK), 1.5);
            right = r.x - 10.0;
        }
        let uptime = format!("ativo há {}", duration(self.view.metrics.uptime_s));
        self.text_right(&uptime, Face::Regular, 11.5, right, y, INK_2);
        let max = right - self.text_width(&uptime, Face::Regular, 11.5) - 12.0 - INNER_X;
        let host = self.elide(self.view.hostname, Face::Bold, 13.5, max);
        self.text(&host, Face::Bold, 13.5, INNER_X, y, INK);
    }

    fn card(&mut self, y: f32, h: f32, title: &str, color: Option<u32>, detail: &str) {
        let r = Rect { x: MARGIN, y, w: WIDTH - 2.0 * MARGIN, h };
        self.round_rect(r, 14.0, rgb(SURFACE));
        let mut x = INNER_X;
        if let Some(color) = color {
            self.dot(x + 4.0, y + 20.0, 4.0, rgb(color));
            x += 15.0;
        }
        self.text(title, Face::Bold, 13.0, x, y + 24.5, INK);
        self.text_right(detail, Face::Regular, 11.5, INNER_X + INNER_W, y + 24.5, INK_2);
    }

    /// Número em destaque à esquerda e histórico à direita.
    fn percent_row(&mut self, y: f32, data: &VecDeque<f32>, color: u32) {
        let value = data.back().copied().unwrap_or(0.0);
        let number = format!("{value:.0}");
        self.text(&number, Face::Bold, 38.0, INNER_X, y + 41.0, INK);
        let w = self.text_width(&number, Face::Bold, 38.0);
        self.text("%", Face::Regular, 17.0, INNER_X + w + 3.0, y + 41.0, INK_2);

        let plot = Rect { x: INNER_X + NUMBER_W, y, w: INNER_W - NUMBER_W, h: PLOT_H };
        self.plot(plot, &[Series { data, color }], 100.0, |v| format!("{:.0}%", v[0]));
    }

    fn cpu(&mut self, y: f32) {
        let m = self.view.metrics;
        let detail: Vec<String> = [
            m.freq_ghz.map(|f| format!("{} GHz", decimal(f as f64, 1))),
            m.temp_c.map(|t| format!("{t:.0} °C")),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.card(y, cpu_height(), "CPU", Some(CPU), &detail.join("  ·  "));
        self.percent_row(y + TITLE_H, &m.cpu, CPU);

        let n = m.cores.len();
        if n == 0 {
            return;
        }
        let top = y + TITLE_H + PLOT_H + 14.0;
        let slot = INNER_W / n as f32;
        let gap = (slot * 0.25).clamp(0.5, 4.0);
        // Distribui de ponta a ponta: o último não deixa sobra à direita.
        let bar = ((INNER_W + gap) / n as f32 - gap).min(24.0);
        let step = if n > 1 { (INNER_W - bar) / (n - 1) as f32 } else { 0.0 };
        for (i, &v) in m.cores.iter().enumerate() {
            let track = Rect { x: INNER_X + i as f32 * step, y: top, w: bar, h: CORES_H };
            let radius = (bar / 4.0).min(4.0);
            self.round_rect(track, radius, rgba(CPU, 0.16));
            let h = CORES_H * v / 100.0;
            if h >= 0.5 {
                let fill = Rect { y: top + CORES_H - h, h, ..track };
                if let Some(p) = rounded(fill, radius.min(h), radius.min(h / 2.0)) {
                    self.fill(&p, rgb(CPU));
                }
            }
            let hit = Rect { x: track.x - gap / 2.0, w: bar + gap, ..track };
            if self.view.hover.is_some_and(|p| hit.contains(p)) {
                self.tooltip = Some((track.x + bar / 2.0, top, format!("Núcleo {}  ·  {v:.0}%", i + 1)));
            }
        }
    }

    fn memory(&mut self, y: f32) {
        let m = self.view.metrics;
        let detail = format!("{} de {} GiB", gib(m.memory.used), gib(m.memory.total));
        self.card(y, mem_height(m), "Memória", Some(MEM), &detail);
        self.percent_row(y + TITLE_H, &m.mem, MEM);

        let (used, total) = (m.memory.swap_used, m.memory.swap_total);
        if total > 0 {
            let base = y + TITLE_H + PLOT_H + 26.0;
            self.text("Swap", Face::Regular, 11.5, INNER_X, base, INK_2);
            let label = format!("{} de {} GiB", gib(used), gib(total));
            self.text_right(&label, Face::Regular, 11.5, INNER_X + INNER_W, base, INK_2);
            let x = INNER_X + 44.0;
            let right = INNER_X + INNER_W - self.text_width(&label, Face::Regular, 11.5) - 12.0;
            let bar = Rect { x, y: base - 7.0, w: right - x, h: 6.0 };
            self.meter(bar, used as f32 / total as f32, MEM);
        }
    }

    fn disk(&mut self, y: f32) {
        let m = self.view.metrics;
        self.card(y, disk_height(m), "Disco", None, "");

        // Legenda com o valor atual de cada série.
        let mut right = INNER_X + INNER_W;
        for (name, data, color) in [("Gravação", &m.write, WRITE), ("Leitura", &m.read, READ)] {
            let label = format!("{name} {}", rate(data.back().copied().unwrap_or(0.0)));
            let w = self.text_width(&label, Face::Regular, 11.0);
            self.text(&label, Face::Regular, 11.0, right - w, y + 24.5, INK_2);
            self.dot(right - w - 8.0, y + 20.5, 3.5, rgb(color));
            right -= w + 22.0;
        }

        let peak = m.read.iter().chain(&m.write).copied().fold(0.0, f32::max);
        let max = nice_ceil(peak.max(1e6));
        let plot = Rect { x: INNER_X, y: y + TITLE_H, w: INNER_W, h: PLOT_H };
        let series = [
            Series { data: &m.read, color: READ },
            Series { data: &m.write, color: WRITE },
        ];
        self.plot(plot, &series, max, |v| {
            format!("Leitura {}  ·  Gravação {}", rate(v[0]), rate(v[1]))
        });

        let axis = plot.y + PLOT_H + 14.0;
        let span = duration_short(HISTORY as f32 * self.view.interval_s);
        self.text(&format!("−{span}"), Face::Regular, 10.0, INNER_X, axis, INK_2);
        let scale = format!("escala: {}", rate(max));
        let w = self.text_width(&scale, Face::Regular, 10.0);
        self.text(&scale, Face::Regular, 10.0, INNER_X + (INNER_W - w) / 2.0, axis, INK_2);
        self.text_right("agora", Face::Regular, 10.0, INNER_X + INNER_W, axis, INK_2);

        let mut top = plot.y + PLOT_H + 20.0;
        for v in &m.volumes {
            let base = top + 18.0;
            let severity = match v.percent {
                p if p >= 95.0 => Some(CRITICAL),
                p if p >= 85.0 => Some(WARNING),
                _ => None,
            };
            let value = format!("{} de {} GiB  ·  {:.0}%", gib(v.used), gib(v.total), v.percent);
            let value_w = self.text_width(&value, Face::Regular, 11.5);
            let mut right = INNER_X + INNER_W;
            self.text_right(&value, Face::Regular, 11.5, right, base, INK_2);
            right -= value_w + 8.0;
            if let Some(color) = severity {
                self.alert_icon(right - 6.0, base - 4.0, color);
                right -= 20.0;
            }
            let name = self.elide(&volume_name(&v.mount), Face::Regular, 11.5, right - INNER_X);
            self.text(&name, Face::Regular, 11.5, INNER_X, base, INK);
            let bar = Rect { x: INNER_X, y: base + 7.0, w: INNER_W, h: 6.0 };
            self.meter(bar, v.percent / 100.0, severity.unwrap_or(VOLUME));
            top += VOLUME_H;
        }
    }

    fn meter(&mut self, r: Rect, fraction: f32, color: u32) {
        self.round_rect(r, r.h / 2.0, rgba(color, 0.18));
        let w = r.w * fraction.clamp(0.0, 1.0);
        if w > 0.0 {
            self.round_rect(Rect { w: w.max(r.h), ..r }, r.h / 2.0, rgb(color));
        }
    }

    fn alert_icon(&mut self, cx: f32, cy: f32, color: u32) {
        let mut pb = PathBuilder::new();
        pb.move_to(cx, cy - 5.5);
        pb.line_to(cx + 6.0, cy + 5.0);
        pb.line_to(cx - 6.0, cy + 5.0);
        pb.close();
        if let Some(p) = pb.finish() {
            self.fill(&p, rgb(color));
        }
        self.line((cx, cy - 1.5), (cx, cy + 1.0), rgb(SURFACE), 1.3);
        self.dot(cx, cy + 3.2, 0.8, rgb(SURFACE));
    }

    fn plot(&mut self, r: Rect, series: &[Series], max: f32, label: impl Fn(&[f32]) -> String) {
        for i in 0..=2 {
            let y = r.y + r.h * i as f32 / 2.0;
            self.line((r.x, y), (r.x + r.w, y), rgb(GRID), 1.0);
        }
        let step = r.w / (HISTORY - 1) as f32;
        // As amostras entram pela direita; `age` 0 é a mais recente.
        let at = |age: usize, v: f32| {
            (r.x + r.w - age as f32 * step, r.y + r.h - r.h * (v / max).clamp(0.0, 1.0))
        };
        for s in series {
            if s.data.len() < 2 {
                continue;
            }
            let mut pb = PathBuilder::new();
            for (i, &v) in s.data.iter().rev().enumerate() {
                let (x, y) = at(i, v);
                if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
            }
            let mut area = pb.clone();
            area.line_to(at(s.data.len() - 1, 0.0).0, r.y + r.h);
            area.line_to(r.x + r.w, r.y + r.h);
            area.close();
            let gradient = LinearGradient::new(
                Point::from_xy(0.0, r.y),
                Point::from_xy(0.0, r.y + r.h),
                vec![
                    GradientStop::new(0.0, rgba(s.color, 0.38)),
                    GradientStop::new(1.0, rgba(s.color, 0.03)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            );
            if let (Some(p), Some(g)) = (area.finish(), gradient) {
                self.fill_shader(&p, g);
            }
            if let Some(p) = pb.finish() {
                self.stroke(&p, rgb(s.color), 2.0);
            }
        }

        let Some(pos) = self.view.hover.filter(|p| r.contains(*p)) else { return };
        let len = series.iter().map(|s| s.data.len()).min().unwrap_or(0);
        if len == 0 {
            return;
        }
        let age = (((r.x + r.w - pos.0) / step).round() as usize).min(len - 1);
        let values: Vec<f32> = series.iter().map(|s| s.data[s.data.len() - 1 - age]).collect();
        let x = at(age, 0.0).0;
        self.line((x, r.y), (x, r.y + r.h), rgb(INK_2), 1.0);
        for (s, &v) in series.iter().zip(&values) {
            let (x, y) = at(age, v);
            self.dot(x, y, 6.0, rgb(SURFACE));
            self.dot(x, y, 4.0, rgb(s.color));
        }
        let when = match age {
            0 => "agora".to_string(),
            _ => format!("há {}", duration_short(age as f32 * self.view.interval_s)),
        };
        self.tooltip = Some((x, r.y, format!("{}  ·  {when}", label(&values))));
    }

    fn draw_tooltip(&mut self) {
        let Some((x, y, text)) = self.tooltip.take() else { return };
        let w = self.text_width(&text, Face::Regular, 11.0) + 16.0;
        let left = (x - w / 2.0).clamp(4.0, (WIDTH - w - 4.0).max(4.0));
        let r = Rect { x: left, y: y - 28.0, w, h: 22.0 };
        self.round_rect(r, 7.0, rgb(0x353a48));
        self.text(&text, Face::Regular, 11.0, left + 8.0, r.y + 15.0, INK);
    }
}

/// Retângulo com raio independente no topo e na base.
fn rounded(r: Rect, top: f32, bottom: f32) -> Option<Path> {
    const K: f32 = 0.552_284_8;
    let limit = (r.w / 2.0).min(r.h / 2.0).max(0.0);
    let (t, b) = (top.min(limit), bottom.min(limit));
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let (tk, bk) = (t * (1.0 - K), b * (1.0 - K));
    let mut p = PathBuilder::new();
    p.move_to(x0 + t, y0);
    p.line_to(x1 - t, y0);
    p.cubic_to(x1 - tk, y0, x1, y0 + tk, x1, y0 + t);
    p.line_to(x1, y1 - b);
    p.cubic_to(x1, y1 - bk, x1 - bk, y1, x1 - b, y1);
    p.line_to(x0 + b, y1);
    p.cubic_to(x0 + bk, y1, x0, y1 - bk, x0, y1 - b);
    p.line_to(x0, y0 + t);
    p.cubic_to(x0, y0 + tk, x0 + tk, y0, x0 + t, y0);
    p.close();
    p.finish()
}

fn decimal(v: f64, places: usize) -> String {
    format!("{v:.places$}").replace('.', ",")
}

fn gib(bytes: u64) -> String {
    let v = bytes as f64 / (1u64 << 30) as f64;
    decimal(v, if v < 99.95 { 1 } else { 0 })
}

fn rate(bytes_per_s: f32) -> String {
    let v = bytes_per_s as f64;
    let (v, unit) = match v {
        v if v >= 999.5e6 => (v / 1e9, "GB/s"),
        v if v >= 999.5e3 => (v / 1e6, "MB/s"),
        v => (v / 1e3, "kB/s"),
    };
    let whole = v >= 9.95 || unit == "kB/s" || v.fract() < 0.05;
    format!("{} {unit}", decimal(v, if whole { 0 } else { 1 }))
}

/// Arredonda para cima até 1, 2 ou 5 × 10ⁿ, para a escala não oscilar.
fn nice_ceil(v: f32) -> f32 {
    let base = 10f32.powf(v.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * base)
        .find(|c| *c >= v * 0.9999)
        .unwrap_or(10.0 * base)
}

fn duration(s: u64) -> String {
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    match (d, h) {
        (0, 0) => format!("{m} min"),
        (0, _) => format!("{h} h {m} min"),
        _ => format!("{d} d {h} h"),
    }
}

fn duration_short(s: f32) -> String {
    if s < 10.0 && s.fract() > 0.05 {
        format!("{} s", decimal(s as f64, 1))
    } else if s < 120.0 {
        format!("{s:.0} s")
    } else {
        format!("{:.0} min", s / 60.0)
    }
}

fn volume_name(mount: &str) -> String {
    match mount {
        "/" => "Sistema  /".to_string(),
        "/home" => "Pessoal  /home".to_string(),
        m => m.rsplit('/').next().unwrap_or(m).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting() {
        assert_eq!(rate(0.0), "0 kB/s");
        assert_eq!(rate(1_500_000.0), "1,5 MB/s");
        assert_eq!(rate(1_000_000.0), "1 MB/s");
        assert_eq!(rate(2.5e9), "2,5 GB/s");
        assert_eq!(gib(15 << 29), "7,5");
        assert_eq!(gib(466 << 30), "466");
        assert_eq!(duration(59 * 60), "59 min");
        assert_eq!(duration(90_000), "1 d 1 h");
    }

    #[test]
    fn scale_steps() {
        assert_eq!(nice_ceil(1e6), 1e6);
        assert_eq!(nice_ceil(1.2e6), 2e6);
        assert_eq!(nice_ceil(3e7), 5e7);
        assert_eq!(nice_ceil(7e7), 1e8);
    }
}
