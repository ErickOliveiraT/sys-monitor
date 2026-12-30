//! Configuração (`~/.config/sys-monitor/config`) e posição salva da janela.

use std::path::PathBuf;
use std::{env, fs, io};

use crate::i18n::Lang;

#[derive(Debug, PartialEq)]
pub struct Config {
    pub lang: Lang,
    /// Fator de escala; `None` segue o DPI do sistema.
    pub scale: Option<f32>,
    /// Vale para o fundo (painel e cartões); textos e gráficos ficam opacos.
    pub opacity: f32,
    pub interval_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config { lang: Lang::default(), scale: None, opacity: 0.92, interval_ms: 1000 }
    }
}

impl Config {
    pub fn load() -> Self {
        let text = config_path().and_then(|p| fs::read_to_string(p).ok());
        let (config, warnings) = Self::parse(&text.unwrap_or_default());
        for w in warnings {
            let msg = config.lang.pick("ignored setting", "configuração ignorada");
            eprintln!("sys-monitor: {msg}: {w}");
        }
        config
    }

    /// Formato `chave = valor`, com `#` para comentários.
    fn parse(text: &str) -> (Self, Vec<String>) {
        let mut c = Config::default();
        let mut warnings = Vec::new();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once('=').unwrap_or((line, ""));
            let value = value.trim();
            if key.trim() == "language" {
                match Lang::parse(value) {
                    Some(lang) => c.lang = lang,
                    None => warnings.push(line.to_string()),
                }
                continue;
            }
            let number = value.parse::<f32>().ok().filter(|n| n.is_finite());
            match (key.trim(), number) {
                ("scale", Some(n)) => c.scale = Some(n.clamp(0.5, 4.0)),
                ("opacity", Some(n)) => c.opacity = n.clamp(0.1, 1.0),
                ("interval_ms", Some(n)) => c.interval_ms = n.clamp(250.0, 60_000.0) as u64,
                _ => warnings.push(line.to_string()),
            }
        }
        (c, warnings)
    }
}

fn base_dir(var: &str, fallback: &str) -> Option<PathBuf> {
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(fallback)))
        .map(|p| p.join("sys-monitor"))
}

pub fn config_path() -> Option<PathBuf> {
    Some(base_dir("XDG_CONFIG_HOME", ".config")?.join("config"))
}

fn position_path() -> Option<PathBuf> {
    Some(base_dir("XDG_STATE_HOME", ".local/state")?.join("position"))
}

pub fn load_position() -> Option<(i32, i32)> {
    let text = fs::read_to_string(position_path()?).ok()?;
    let (x, y) = text.trim().split_once(' ')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

pub fn save_position((x, y): (i32, i32)) -> io::Result<()> {
    let path = position_path().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, format!("{x} {y}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clamps_and_warns() {
        let (c, w) = Config::parse("# oi\nscale = 1.5\nopacity=9 # alto\ninterval_ms = abc\ncor = 1\n");
        assert_eq!(c, Config { lang: Lang::En, scale: Some(1.5), opacity: 1.0, interval_ms: 1000 });
        assert_eq!(w, ["interval_ms = abc", "cor = 1"]);
    }

    #[test]
    fn language() {
        assert_eq!(Config::parse("").0.lang, Lang::En);
        assert_eq!(Config::parse("language = pt # Brasil").0.lang, Lang::Pt);
        let (c, w) = Config::parse("language = xx");
        assert_eq!((c.lang, w.len()), (Lang::En, 1));
    }
}
