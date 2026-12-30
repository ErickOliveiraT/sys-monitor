# sys-monitor

Widget de área de trabalho para Linux, escrito em Rust, que mostra o uso de CPU, memória e disco.

- **CPU:** uso total, histórico, uso por núcleo, frequência média e temperatura
- **Memória:** uso, histórico e swap
- **Disco:** leitura e gravação dos discos físicos e ocupação de cada volume, com alerta a partir de 85%

## Executar

```sh
cargo run --release
```

Só é preciso ter o Rust 1.88 ou mais novo. Não há dependência de GTK nem de pacotes `-dev`.

## Instalar

```sh
./install.sh              # copia para ~/.local/bin e inicia junto com a sessão
./install.sh --uninstall
```

## Usar

- Arraste com o botão esquerdo para mover; a posição fica salva.
- Passe o mouse sobre os gráficos e núcleos para ver os valores.
- O botão de fechar aparece no canto superior direito ao passar o mouse.
- `sys-monitor --reset-position` volta o widget ao canto padrão.
- `sys-monitor --png arquivo.png` grava uma imagem do widget.

## Configurar

Arquivo opcional `~/.config/sys-monitor/config`, lido ao iniciar:

```ini
scale = 1.25         # padrão: segue o DPI do sistema
opacity = 0.92       # de 0.1 a 1.0
interval_ms = 1000   # intervalo entre leituras
```

## Compatibilidade

Usa uma janela X11 do tipo `DESKTOP`, que fica abaixo das outras janelas e em todas as áreas de trabalho. Em sessões Wayland, precisa do Xwayland. Compositores que não seguem as dicas de janela do X11, como os de janelas lado a lado, podem exigir uma regra própria.

## Código

| Arquivo | Função |
|---|---|
| `src/metrics.rs` | leitura de `/proc` e `/sys` |
| `src/render.rs` | desenho do widget |
| `src/text.rs` | fontes e texto |
| `src/window.rs` | janela X11 |
| `src/config.rs` | configuração e posição salva |
