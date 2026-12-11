# bs3pro: управление FlyDigi BS3 Pro в Linux

Порт [flydigi-bs3-linux](https://github.com/starboykm/flydigi-bs3-linux) на Rust:
нативное окно вместо веб-панели, русский и английский интерфейс, плюс CLI.
Связь идёт напрямую с BlueZ по D-Bus через Bluetooth LE (сервис `FFF0`).

*English below.*

![Обзор](docs/overview.png)

![Вентилятор и авто-кривая](docs/fan.png)

## Возможности

- Текущие и целевые обороты, режим, положение аппаратного переключателя
- Температура процессора и видеокарты (hwmon: `k10temp`, `zenpower`, `coretemp`, `amdgpu`, …;
  запасной вариант — thermal zones; дискретная NVIDIA читается через `nvidia-smi`
  и имеет приоритет, когда не спит — спящую видеокарту программа не будит)
- График оборотов и температуры за 5 минут
- 4 фиксированные скорости и точные обороты 1000–4000 об/мин
- Авто-кривая: 2–8 точек, точки можно перетаскивать мышью, датчик на выбор
  (ЦП / ГП / максимум), сглаживание, зона нечувствительности 100 об/мин,
  при 90 °C и выше всегда 4000 об/мин
- RGB: один цвет, несколько цветов, вращение, радуга, дыхание, термо;
  6 цветов, 5 палитр, яркость, скорость, анимированное превью
- Язык определяется по системной локали или выбирается в настройках
- Настройки хранятся в `~/.config/bs3pro/config.json`

## Подготовка

1. Включите Bluetooth и сервис BlueZ: `sudo systemctl enable --now bluetooth`
2. Спарьте подставку в настройках Bluetooth KDE или через `bluetoothctl`.
   Проверка: `bluetoothctl devices | grep 'FlyDigi BS3PRO'`

## Установка в CachyOS

Пакетом (рекомендуется):

```bash
cd packaging && makepkg -si
```

Или только для текущего пользователя, без root:

```bash
./install.sh
```

После установки «Управление BS3 Pro» появится в меню приложений.

## Командная строка

```bash
bs3pro                     # открыть окно
bs3pro status              # состояние
bs3pro gear quiet          # quiet | standard | performance | extreme
bs3pro rpm 2400            # 1000..4000
bs3pro rgb off             # on | off
bs3pro light breathing -c '#ff0000' -c '#0000ff' --speed slow -b 80
bs3pro temps               # найденные датчики температуры
bs3pro auto                # авто-кривая без окна
bs3pro --lang en status    # ru | en
bs3pro --address AA:BB:CC:DD:EE:FF status
```

Режимы подсветки: `static-single`, `static-multi`, `rotation`, `flowing`,
`breathing`, `smart-temp`, `off`.

### Авто-кривая в фоне

Кривая работает, пока открыто окно. Чтобы она работала постоянно без окна:

```bash
systemctl --user enable --now bs3pro-auto.service
```

Сервис берёт кривую и датчик из `~/.config/bs3pro/config.json`. Не включайте
авто-кривую в окне одновременно с сервисом: оба будут отправлять обороты.
Ручная установка скорости из окна или CLI отключает авто-кривую в конфиге,
но запущенный сервис продолжит работу, пока его не остановить.

## Сборка и тесты

```bash
cargo build --release
cargo test
```

Нужны `cargo` (пакет `rust`) и `dbus`.

## Ограничения

- Проверено на BS3 Pro (`FlyDigi BS3PRO`); другие модели и прошивки могут отличаться
- Подставка не сообщает текущий эффект подсветки: в окне показаны последние применённые настройки
- Обновление прошивки может изменить закрытый протокол

---

## English

A Rust port of [flydigi-bs3-linux](https://github.com/starboykm/flydigi-bs3-linux):
a native desktop window instead of a web dashboard, Russian and English UI,
and a CLI. It talks to BlueZ over D-Bus (Bluetooth LE, `FFF0` service).

**Features:** live RPM, mode and hardware switch position; CPU/GPU temperature
(hwmon, thermal zones, `nvidia-smi`); a 5-minute history chart; four fixed
gears and exact 1000–4000 RPM; a draggable 2–8 point fan curve with a choice
of sensor, smoothing, a 100 RPM deadband and 4000 RPM at 90 °C or above; RGB
effects with six colors, palettes, brightness, speed and a live preview.

**Setup:** enable `bluetooth.service` and pair the cooler first.

**Install on CachyOS / Arch:** `cd packaging && makepkg -si`, or `./install.sh`
for a per-user install without root.

**CLI:** run `bs3pro --help`. `bs3pro auto` runs the fan curve without a
window, and `systemctl --user enable --now bs3pro-auto.service` keeps it
running in the background. Don't enable the curve in the window while the
service runs.

## License

MIT. The protocol and frame formats come from flydigi-bs3-linux, which in turn
used [TIANLI0/THRM](https://github.com/TIANLI0/THRM).
