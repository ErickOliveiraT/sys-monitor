mod config;
mod i18n;
mod metrics;
mod render;
mod text;
mod window;

use std::error::Error;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use x11rb::connection::Connection;
use x11rb::protocol::Event;

use config::Config;
use metrics::{HISTORY, Metrics};
use render::View;
use text::Fonts;
use window::{Monitor, Window};

const HELP_EN: &str = "\
sys-monitor: desktop widget showing CPU, memory and disk usage

Usage: sys-monitor [OPTION]

  --reset-position   move the widget back to the top right of the primary monitor
  --png FILE         save an image of the widget and exit (takes about 6 s)
  -h, --help         show this help
  -V, --version      show the version

Drag with the left button to move the widget. Hover to see details and the
close button.

Configuration: ~/.config/sys-monitor/config
  language = en        # en (default) or pt
  scale = 1.25         # default: follows the system DPI
  opacity = 0.92       # from 0.1 to 1.0
  interval_ms = 1000   # time between readings";

const HELP_PT: &str = "\
sys-monitor: widget de área de trabalho com uso de CPU, memória e disco

Uso: sys-monitor [OPÇÃO]

  --reset-position   volta o widget ao canto superior direito do monitor principal
  --png ARQUIVO      grava uma imagem do widget e sai (leva cerca de 6 s)
  -h, --help         mostra esta ajuda
  -V, --version      mostra a versão

Arraste com o botão esquerdo para mover. Passe o mouse para ver os detalhes e o
botão de fechar.

Configuração: ~/.config/sys-monitor/config
  language = pt        # en (padrão) ou pt
  scale = 1.25         # padrão: segue o DPI do sistema
  opacity = 0.92       # de 0.1 a 1.0
  interval_ms = 1000   # intervalo entre leituras";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let config = Config::load();
    let lang = config.lang;
    let result = match args[..] {
        [] => run(&config, false),
        ["--reset-position"] => run(&config, true),
        ["--png", path] => export_png(&config, path),
        ["-h" | "--help"] => {
            println!("{}", lang.pick(HELP_EN, HELP_PT));
            Ok(())
        }
        ["-V" | "--version"] => {
            println!("sys-monitor {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => Err(lang
            .pick("invalid option; see sys-monitor --help", "opção inválida; veja sys-monitor --help")
            .into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sys-monitor: {e}");
            ExitCode::FAILURE
        }
    }
}

fn hostname() -> String {
    rustix::system::uname().nodename().to_string_lossy().into_owned()
}

fn export_png(config: &Config, path: &str) -> Result<()> {
    let fonts = Fonts::load(config.lang)?;
    let mut metrics = Metrics::new();
    let interval = Duration::from_millis(100);
    for _ in 0..HISTORY {
        sleep(interval);
        metrics.sample();
    }
    let frame = render::render(&View {
        metrics: &metrics,
        fonts: &fonts,
        lang: config.lang,
        hostname: &hostname(),
        scale: config.scale.unwrap_or(2.0),
        opacity: config.opacity,
        interval_s: interval.as_secs_f32(),
        hover: None,
    });
    frame.save_png(path)?;
    Ok(())
}

struct Drag {
    /// Ponteiro em relação ao canto da janela.
    grab: (i32, i32),
    moved: bool,
}

fn run(config: &Config, reset_position: bool) -> Result<()> {
    let Some(mut window) = Window::open(config.lang)? else {
        return Err(config
            .lang
            .pick("sys-monitor is already running", "já existe um sys-monitor em execução")
            .into());
    };
    let fonts = Fonts::load(config.lang)?;
    let hostname = hostname();
    let scale = config.scale.unwrap_or_else(|| window.system_scale());
    let interval = Duration::from_millis(config.interval_ms);

    let mut metrics = Metrics::new();
    // Uma leitura curta para já abrir com valores reais.
    sleep(Duration::from_millis(200));
    metrics.sample();

    let mut size = render::pixel_size(&metrics, scale);
    let mut saved = if reset_position { None } else { config::load_position() };
    let mut position = place(saved, &window.monitors()?, size, scale);
    if reset_position {
        config::save_position(position)?;
    }
    window.show(position, size)?;

    let mut hover: Option<(f32, f32)> = None;
    let mut drag: Option<Drag> = None;
    let mut next_sample = Instant::now() + interval;
    let mut dirty = true;

    loop {
        while let Some(event) = window.conn.poll_for_event()? {
            let logical = |x: i16, y: i16| (x as f32 / scale, y as f32 / scale);
            match event {
                Event::Expose(e) if e.count == 0 => window.repaint()?,
                Event::MotionNotify(e) => {
                    if let Some(d) = &mut drag {
                        let target = (e.root_x as i32 - d.grab.0, e.root_y as i32 - d.grab.1);
                        // Ignora tremores para um clique não virar arrasto.
                        let far = (target.0 - position.0).abs().max((target.1 - position.1).abs()) > 3;
                        if d.moved || far {
                            d.moved = true;
                            position = target;
                            window.move_to(position)?;
                        }
                    } else {
                        hover = Some(logical(e.event_x, e.event_y));
                        dirty = true;
                    }
                }
                Event::LeaveNotify(_) if drag.is_none() => {
                    hover = None;
                    dirty = true;
                }
                Event::ButtonPress(e) if e.detail == 1 => {
                    drag = Some(Drag { grab: (e.event_x.into(), e.event_y.into()), moved: false });
                }
                Event::ButtonRelease(e) if e.detail == 1 => {
                    let Some(d) = drag.take() else { continue };
                    if d.moved {
                        let monitors = window.monitors()?;
                        let pointer = (e.root_x as i32, e.root_y as i32);
                        if let Some(m) = monitors.iter().find(|m| m.contains(pointer.0, pointer.1)) {
                            position = clamp_to(position, m, size);
                            window.move_to(position)?;
                        }
                        saved = Some(position);
                        if let Err(e) = config::save_position(position) {
                            let msg = config
                                .lang
                                .pick("could not save the position", "não foi possível salvar a posição");
                            eprintln!("sys-monitor: {msg}: {e}");
                        }
                    } else if render::hits_close(logical(e.event_x, e.event_y)) {
                        return Ok(());
                    }
                }
                Event::RandrScreenChangeNotify(_) => {
                    // Monitor removido: volta ao padrão, mas a posição salva é
                    // mantida e reaproveitada quando ele reaparecer.
                    position = place(saved, &window.monitors()?, size, scale);
                    window.move_to(position)?;
                }
                Event::ClientMessage(e) if window.is_close_request(&e) => return Ok(()),
                _ => {}
            }
        }

        let now = Instant::now();
        if now >= next_sample {
            metrics.sample();
            next_sample = now + interval;
            dirty = true;
            // Swap e volumes podem surgir ou sumir e mudar a altura.
            let new_size = render::pixel_size(&metrics, scale);
            if new_size != size {
                size = new_size;
                window.resize(size)?;
            }
        }
        if dirty {
            dirty = false;
            let frame = render::render(&View {
                metrics: &metrics,
                fonts: &fonts,
                lang: config.lang,
                hostname: &hostname,
                scale,
                opacity: config.opacity,
                interval_s: interval.as_secs_f32(),
                hover,
            });
            window.present(&frame)?;
            // `present` pode ter lido eventos para o buffer interno: confere
            // antes de dormir.
            continue;
        }

        let wait = next_sample.saturating_duration_since(Instant::now());
        let timeout = Timespec { tv_sec: wait.as_secs() as i64, tv_nsec: wait.subsec_nanos() as i64 };
        let mut fds = [PollFd::new(window.conn.stream(), PollFlags::IN)];
        match poll(&mut fds, Some(&timeout)) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

/// Usa a posição salva se ainda houver um monitor nela; senão, o canto superior
/// direito do principal.
fn place(saved: Option<(i32, i32)>, monitors: &[Monitor], size: (u32, u32), scale: f32) -> (i32, i32) {
    let w = size.0 as i32;
    if let Some((x, y)) = saved
        && monitors.iter().any(|m| m.contains(x + w / 2, y + 10))
    {
        return (x, y);
    }
    let Some(m) = monitors.iter().find(|m| m.primary).or(monitors.first()) else {
        return saved.unwrap_or((0, 0));
    };
    let margin = (24.0 * scale) as i32;
    // Margem extra no topo para a barra do sistema.
    clamp_to((m.x + m.w - w - margin, m.y + margin * 2), m, size)
}

/// Mantém a janela inteira dentro do monitor.
fn clamp_to((x, y): (i32, i32), m: &Monitor, (w, h): (u32, u32)) -> (i32, i32) {
    (
        x.min(m.x + m.w - w as i32).max(m.x),
        y.min(m.y + m.h - h as i32).max(m.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: Monitor = Monitor { x: 0, y: 0, w: 1920, h: 1080, primary: false };
    const MAIN: Monitor = Monitor { x: 0, y: 1080, w: 1920, h: 1080, primary: true };

    #[test]
    fn placement() {
        let size = (340, 600);
        assert_eq!(place(None, &[TOP, MAIN], size, 1.0), (1556, 1128));
        assert_eq!(place(Some((50, 60)), &[TOP, MAIN], size, 1.0), (50, 60));
        // O monitor da posição salva foi desconectado.
        assert_eq!(place(Some((50, 3000)), &[TOP, MAIN], size, 1.0), (1556, 1128));
        assert_eq!(clamp_to((1900, -50), &TOP, size), (1580, 0));
    }
}
