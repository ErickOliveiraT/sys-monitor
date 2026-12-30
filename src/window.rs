//! Janela X11 do tipo DESKTOP: fica acima do papel de parede e dos ícones,
//! abaixo de todas as outras janelas, em todas as áreas de trabalho. No Wayland
//! funciona via Xwayland, inclusive no GNOME, que não implementa layer-shell.

use std::error::Error;

use tiny_skia::Pixmap;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

use crate::i18n::Lang;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_STATE,
        _NET_WM_STATE_BELOW,
        _NET_WM_STATE_STICKY,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_DESKTOP,
        _SYS_MONITOR_INSTANCE,
        UTF8_STRING,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub primary: bool,
}

impl Monitor {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

pub struct Window {
    pub conn: RustConnection,
    root: u32,
    id: u32,
    gc: u32,
    depth: u8,
    buffer: Option<(u32, u16, u16)>,
    atoms: Atoms,
}

impl Window {
    /// Retorna `None` se já houver outra instância em execução.
    pub fn open(lang: Lang) -> Result<Option<Self>> {
        let (conn, screen_num) = x11rb::connect(None)
            .map_err(|e| {
                let msg = lang.pick(
                    "could not connect to the X server (DISPLAY)",
                    "não foi possível conectar ao servidor X (DISPLAY)",
                );
                format!("{msg}: {e}")
            })?;
        let atoms = Atoms::new(&conn)?.reply()?;
        let instance = atoms._SYS_MONITOR_INSTANCE;
        if conn.get_selection_owner(instance)?.reply()?.owner != NONE {
            return Ok(None);
        }

        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let argb = screen
            .allowed_depths
            .iter()
            .filter(|d| d.depth == 32)
            .flat_map(|d| &d.visuals)
            .find(|v| v.class == VisualClass::TRUE_COLOR)
            .map(|v| v.visual_id);

        let events = EventMask::EXPOSURE
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::LEAVE_WINDOW;
        let mut aux = CreateWindowAux::new().event_mask(events).border_pixel(0);
        let (depth, visual) = match argb {
            Some(visual) => {
                let colormap = conn.generate_id()?;
                conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)?;
                aux = aux.colormap(colormap).background_pixel(0);
                (32, visual)
            }
            None => (COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT),
        };
        let id = conn.generate_id()?;
        conn.create_window(depth, id, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &aux)?
            .check()?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, id, &CreateGCAux::new().graphics_exposures(0))?;
        conn.set_selection_owner(id, instance, CURRENT_TIME)?;
        conn.randr_select_input(root, randr::NotifyMask::SCREEN_CHANGE)?;

        let depth = if argb.is_some() { 32 } else { screen.root_depth };
        let win = Window { root, id, gc, depth, buffer: None, atoms, conn };
        win.set_properties()?;
        Ok(Some(win))
    }

    fn set_properties(&self) -> Result<()> {
        let (c, a) = (&self.conn, &self.atoms);
        let set = |prop: u32, kind: AtomEnum, values: &[u32]| {
            c.change_property32(PropMode::REPLACE, self.id, prop, kind, values)
        };
        set(a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[a._NET_WM_WINDOW_TYPE_DESKTOP])?;
        set(
            a._NET_WM_STATE,
            AtomEnum::ATOM,
            &[
                a._NET_WM_STATE_BELOW,
                a._NET_WM_STATE_STICKY,
                a._NET_WM_STATE_SKIP_TASKBAR,
                a._NET_WM_STATE_SKIP_PAGER,
            ],
        )?;
        set(a._NET_WM_DESKTOP, AtomEnum::CARDINAL, &[u32::MAX])?;
        set(a._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()])?;
        set(a.WM_PROTOCOLS, AtomEnum::ATOM, &[a.WM_DELETE_WINDOW])?;
        // WM_HINTS com input = False: o widget nunca rouba o foco do teclado.
        set(AtomEnum::WM_HINTS.into(), AtomEnum::WM_HINTS, &[1, 0, 0, 0, 0, 0, 0, 0, 0])?;
        let text = |prop: u32, kind: u32, value: &[u8]| {
            c.change_property8(PropMode::REPLACE, self.id, prop, kind, value)
        };
        text(a._NET_WM_NAME, a.UTF8_STRING, b"sys-monitor")?;
        text(AtomEnum::WM_NAME.into(), AtomEnum::STRING.into(), b"sys-monitor")?;
        text(AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into(), b"sys-monitor\0sys-monitor\0")?;
        Ok(())
    }

    /// Escala derivada do Xft.dpi, que os ambientes gráficos mantêm atualizado.
    pub fn system_scale(&self) -> f32 {
        x11rb::resource_manager::new_from_default(&self.conn)
            .ok()
            .and_then(|db| db.get_value::<f32>("Xft.dpi", "").ok().flatten())
            .map_or(1.0, |dpi| (dpi / 96.0).clamp(0.5, 4.0))
    }

    pub fn monitors(&self) -> Result<Vec<Monitor>> {
        let reply = self.conn.randr_get_monitors(self.root, true)?.reply()?;
        Ok(reply
            .monitors
            .iter()
            .map(|m| Monitor {
                x: m.x.into(),
                y: m.y.into(),
                w: m.width.into(),
                h: m.height.into(),
                primary: m.primary,
            })
            .collect())
    }

    pub fn show(&self, (x, y): (i32, i32), (w, h): (u32, u32)) -> Result<()> {
        // WM_NORMAL_HINTS: posição e tamanho escolhidos pelo usuário (US*) e
        // pelo programa (P*), para o gerenciador não reposicionar a janela.
        let mut hints = [0u32; 18];
        hints[0] = 0b1111;
        hints[1..5].copy_from_slice(&[x as u32, y as u32, w, h]);
        self.conn.change_property32(
            PropMode::REPLACE,
            self.id,
            AtomEnum::WM_NORMAL_HINTS,
            AtomEnum::WM_SIZE_HINTS,
            &hints,
        )?;
        self.resize((w, h))?;
        self.move_to((x, y))?;
        self.conn.map_window(self.id)?;
        // Alguns gerenciadores só respeitam a posição depois do mapeamento.
        self.move_to((x, y))
    }

    pub fn move_to(&self, (x, y): (i32, i32)) -> Result<()> {
        self.conn.configure_window(self.id, &ConfigureWindowAux::new().x(x).y(y))?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn resize(&self, (w, h): (u32, u32)) -> Result<()> {
        self.conn
            .configure_window(self.id, &ConfigureWindowAux::new().width(w).height(h))?;
        Ok(())
    }

    /// Envia o quadro para um pixmap no servidor e o copia para a janela.
    pub fn present(&mut self, frame: &Pixmap) -> Result<()> {
        let (w, h) = (frame.width() as u16, frame.height() as u16);
        let pixmap = match self.buffer {
            Some((id, bw, bh)) if (bw, bh) == (w, h) => id,
            old => {
                if let Some((id, ..)) = old {
                    self.conn.free_pixmap(id)?;
                }
                let id = self.conn.generate_id()?;
                self.conn.create_pixmap(self.depth, id, self.id, w, h)?;
                self.buffer = Some((id, w, h));
                id
            }
        };

        // RGBA pré-multiplicado -> BGRA, o formato ARGB32 little-endian do X11.
        let mut data = frame.data().to_vec();
        for px in data.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let stride = w as usize * 4;
        let rows = ((self.conn.maximum_request_bytes() - 64) / stride).max(1);
        for (i, chunk) in data.chunks(rows * stride).enumerate() {
            self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                pixmap,
                self.gc,
                w,
                (chunk.len() / stride) as u16,
                0,
                (i * rows) as i16,
                0,
                self.depth,
                chunk,
            )?;
        }
        self.repaint()
    }

    /// Recopia o último quadro (por exemplo, após um Expose).
    pub fn repaint(&self) -> Result<()> {
        if let Some((pixmap, w, h)) = self.buffer {
            self.conn.copy_area(pixmap, self.id, self.gc, 0, 0, 0, 0, w, h)?;
            self.conn.flush()?;
        }
        Ok(())
    }

    pub fn is_close_request(&self, e: &ClientMessageEvent) -> bool {
        e.type_ == self.atoms.WM_PROTOCOLS && e.data.as_data32()[0] == self.atoms.WM_DELETE_WINDOW
    }
}
