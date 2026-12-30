//! Idiomas da interface: textos e formatação de números, taxas e durações.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lang {
    #[default]
    En,
    Pt,
}

impl Lang {
    /// Aceita o código puro ou com região: `pt`, `pt-BR`, `en_US`.
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().split(['-', '_']).next()? {
            "en" => Some(Lang::En),
            "pt" => Some(Lang::Pt),
            _ => None,
        }
    }

    pub fn pick<T>(self, en: T, pt: T) -> T {
        match self {
            Lang::En => en,
            Lang::Pt => pt,
        }
    }

    pub fn decimal(self, v: f64, places: usize) -> String {
        let s = format!("{v:.places$}");
        self.pick(s.clone(), s.replace('.', ","))
    }

    pub fn gib(self, bytes: u64) -> String {
        let v = bytes as f64 / (1u64 << 30) as f64;
        self.decimal(v, if v < 99.95 { 1 } else { 0 })
    }

    /// "6.6 of 14.8 GiB"
    pub fn usage(self, used: u64, total: u64) -> String {
        format!("{} {} {} GiB", self.gib(used), self.pick("of", "de"), self.gib(total))
    }

    pub fn rate(self, bytes_per_s: f32) -> String {
        let v = bytes_per_s as f64;
        let (v, unit) = match v {
            v if v >= 999.5e6 => (v / 1e9, "GB/s"),
            v if v >= 999.5e3 => (v / 1e6, "MB/s"),
            v => (v / 1e3, "kB/s"),
        };
        let whole = v >= 9.95 || unit == "kB/s" || v.fract() < 0.05;
        format!("{} {unit}", self.decimal(v, if whole { 0 } else { 1 }))
    }

    pub fn seconds(self, s: f32) -> String {
        if s < 10.0 && s.fract() > 0.05 {
            format!("{} s", self.decimal(s as f64, 1))
        } else if s < 120.0 {
            format!("{s:.0} s")
        } else {
            format!("{:.0} min", s / 60.0)
        }
    }

    pub fn ago(self, s: f32) -> String {
        let t = self.seconds(s);
        self.pick(format!("{t} ago"), format!("há {t}"))
    }

    pub fn uptime(self, s: u64) -> String {
        let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
        let t = match (d, h) {
            (0, 0) => format!("{m} min"),
            (0, _) => format!("{h} h {m} min"),
            _ => format!("{d} d {h} h"),
        };
        format!("{} {t}", self.pick("up", "ativo há"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        assert_eq!(Lang::parse("en"), Some(Lang::En));
        assert_eq!(Lang::parse("pt-BR"), Some(Lang::Pt));
        assert_eq!(Lang::parse("PT_br"), Some(Lang::Pt));
        assert_eq!(Lang::parse("fr"), None);
        assert_eq!(Lang::parse(""), None);
    }

    #[test]
    fn formatting() {
        let (en, pt) = (Lang::En, Lang::Pt);
        assert_eq!(en.rate(0.0), "0 kB/s");
        assert_eq!(en.rate(1_500_000.0), "1.5 MB/s");
        assert_eq!(pt.rate(1_500_000.0), "1,5 MB/s");
        assert_eq!(pt.rate(1_000_000.0), "1 MB/s");
        assert_eq!(pt.rate(2.5e9), "2,5 GB/s");
        assert_eq!(en.usage(15 << 29, 466 << 30), "7.5 of 466 GiB");
        assert_eq!(pt.usage(15 << 29, 466 << 30), "7,5 de 466 GiB");
        assert_eq!(en.uptime(59 * 60), "up 59 min");
        assert_eq!(pt.uptime(90_000), "ativo há 1 d 1 h");
        assert_eq!(en.ago(12.0), "12 s ago");
        assert_eq!(pt.ago(2.5), "há 2,5 s");
    }
}
