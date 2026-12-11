//! Russian and English UI strings. Every string lives in one struct, so a
//! missing translation is a compile error rather than a runtime surprise.

use crate::protocol::{Gear, LightMode, LightSpeed, WorkMode};
use crate::thermal::{CurveError, TempSource};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn from_env() -> Lang {
        for var in ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"] {
            if let Ok(v) = std::env::var(var) {
                if v.is_empty() {
                    continue;
                }
                let v = v.to_ascii_lowercase();
                return if v.starts_with("ru") || v.starts_with("uk") || v.starts_with("be") {
                    Lang::Ru
                } else {
                    Lang::En
                };
            }
        }
        Lang::En
    }

    pub fn tr(self) -> &'static Tr {
        match self {
            Lang::Ru => &RU,
            Lang::En => &EN,
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Ru => "Русский",
            Lang::En => "English",
        }
    }
}

pub struct Tr {
    pub app_title: &'static str,
    // tabs
    pub tab_overview: &'static str,
    pub tab_fan: &'static str,
    pub tab_light: &'static str,
    pub tab_settings: &'static str,
    // connection
    pub conn_searching: &'static str,
    pub conn_connected: &'static str,
    pub conn_disconnected: &'static str,
    pub reconnect: &'static str,
    pub busy: &'static str,
    // errors
    pub err_no_adapter: &'static str,
    pub err_not_found: &'static str,
    pub err_no_chars: &'static str,
    pub err_timeout: &'static str,
    pub err_disconnected: &'static str,
    pub err_bluetooth: &'static str,
    pub err_curve_points: &'static str,
    pub err_curve_temp: &'static str,
    pub err_curve_rpm: &'static str,
    pub err_curve_order: &'static str,
    // status
    pub current_rpm: &'static str,
    pub target_rpm: &'static str,
    pub mode: &'static str,
    pub mode_realtime: &'static str,
    pub mode_fixed: &'static str,
    pub mode_auto_curve: &'static str,
    pub gear: &'static str,
    pub max_gear: &'static str,
    pub max_gear_hint: &'static str,
    pub unknown: &'static str,
    pub cpu: &'static str,
    pub gpu: &'static str,
    pub smoothed: &'static str,
    pub no_sensor: &'static str,
    pub history: &'static str,
    pub history_hint: &'static str,
    pub rpm: &'static str,
    pub device: &'static str,
    // gears
    pub gear_quiet: &'static str,
    pub gear_standard: &'static str,
    pub gear_performance: &'static str,
    pub gear_extreme: &'static str,
    // fan
    pub fixed_gears: &'static str,
    pub realtime_rpm: &'static str,
    pub apply: &'static str,
    pub manual_disables_auto: &'static str,
    // curve
    pub auto_curve: &'static str,
    pub auto_enabled: &'static str,
    pub temp_source: &'static str,
    pub src_cpu: &'static str,
    pub src_gpu: &'static str,
    pub src_max: &'static str,
    pub add_point: &'static str,
    pub remove_point: &'static str,
    pub reset_default: &'static str,
    pub save_curve: &'static str,
    pub revert: &'static str,
    pub unsaved: &'static str,
    pub calculated: &'static str,
    pub last_applied: &'static str,
    pub curve_hint: &'static str,
    pub panic_hint: &'static str,
    pub temperature: &'static str,
    // light
    pub lighting: &'static str,
    pub light_mode: &'static str,
    pub lm_off: &'static str,
    pub lm_smart: &'static str,
    pub lm_static: &'static str,
    pub lm_multi: &'static str,
    pub lm_rotation: &'static str,
    pub lm_flowing: &'static str,
    pub lm_breathing: &'static str,
    pub speed: &'static str,
    pub sp_fast: &'static str,
    pub sp_medium: &'static str,
    pub sp_slow: &'static str,
    pub brightness: &'static str,
    pub colors: &'static str,
    pub colors_used: &'static str,
    pub colors_builtin: &'static str,
    pub palettes: &'static str,
    pub pal_rainbow: &'static str,
    pub pal_ice: &'static str,
    pub pal_sunset: &'static str,
    pub pal_forest: &'static str,
    pub pal_pink: &'static str,
    pub apply_light: &'static str,
    pub rgb_on: &'static str,
    pub rgb_off: &'static str,
    pub light_note: &'static str,
    // settings
    pub language: &'static str,
    pub lang_auto: &'static str,
    pub device_address: &'static str,
    pub address_hint: &'static str,
    pub poll_interval: &'static str,
    pub seconds: &'static str,
    pub config_file: &'static str,
    pub save: &'static str,
    pub about: &'static str,
    // toasts
    pub done: &'static str,
    pub saved: &'static str,
    pub failed: &'static str,
}

pub static RU: Tr = Tr {
    app_title: "FlyDigi BS3 Pro — управление",
    tab_overview: "Обзор",
    tab_fan: "Вентилятор",
    tab_light: "Подсветка",
    tab_settings: "Настройки",
    conn_searching: "Поиск подставки…",
    conn_connected: "Подключено",
    conn_disconnected: "Нет связи",
    reconnect: "Переподключить",
    busy: "Выполняется…",
    err_no_adapter: "Bluetooth-адаптер не найден или выключен",
    err_not_found: "Подставка «FlyDigi BS3PRO» не найдена. Спарьте её в настройках Bluetooth и включите.",
    err_no_chars: "У устройства нет управляющих характеристик FFF1/FFF2",
    err_timeout: "Подставка не ответила вовремя",
    err_disconnected: "Соединение потеряно",
    err_bluetooth: "Ошибка Bluetooth",
    err_curve_points: "Кривая должна содержать от 2 до 8 точек",
    err_curve_temp: "Температура точек должна быть в диапазоне 20–100 °C",
    err_curve_rpm: "Обороты точек должны быть в диапазоне 1000–4000 об/мин",
    err_curve_order: "Температура точек должна строго возрастать",
    current_rpm: "Текущие обороты",
    target_rpm: "Целевые обороты",
    mode: "Режим",
    mode_realtime: "Ручные обороты",
    mode_fixed: "Фиксированная скорость",
    mode_auto_curve: "Авто-кривая",
    gear: "Скорость",
    max_gear: "Максимум (переключатель)",
    max_gear_hint: "Ограничение, выставленное аппаратным переключателем на подставке",
    unknown: "неизвестно",
    cpu: "Процессор",
    gpu: "Видеокарта",
    smoothed: "сглаж.",
    no_sensor: "нет датчика",
    history: "История за 5 минут",
    history_hint: "Обороты (слева) и температура (справа)",
    rpm: "об/мин",
    device: "Устройство",
    gear_quiet: "Тихая",
    gear_standard: "Стандартная",
    gear_performance: "Производительная",
    gear_extreme: "Максимальная",
    fixed_gears: "Фиксированные скорости",
    realtime_rpm: "Точные обороты",
    apply: "Применить",
    manual_disables_auto: "Ручная установка отключает авто-кривую.",
    auto_curve: "Автоматическая кривая",
    auto_enabled: "Управлять оборотами по температуре",
    temp_source: "Датчик",
    src_cpu: "Процессор",
    src_gpu: "Видеокарта",
    src_max: "Максимум (ЦП/ГП)",
    add_point: "Добавить точку",
    remove_point: "Удалить точку",
    reset_default: "По умолчанию",
    save_curve: "Сохранить кривую",
    revert: "Отменить",
    unsaved: "Есть несохранённые изменения",
    calculated: "Расчётные обороты",
    last_applied: "Последние отправленные",
    curve_hint: "Перетаскивайте точки мышью, двойной клик по графику добавляет точку, правый клик по точке удаляет её.",
    panic_hint: "Защита: при 90 °C и выше подставка всегда работает на 4000 об/мин. Изменения меньше 100 об/мин не отправляются.",
    temperature: "Температура",
    lighting: "RGB-подсветка",
    light_mode: "Эффект",
    lm_off: "Выключено",
    lm_smart: "Термо (по температуре)",
    lm_static: "Один цвет",
    lm_multi: "Несколько цветов",
    lm_rotation: "Вращение",
    lm_flowing: "Радуга (поток)",
    lm_breathing: "Дыхание",
    speed: "Скорость анимации",
    sp_fast: "Быстро",
    sp_medium: "Средне",
    sp_slow: "Медленно",
    brightness: "Яркость",
    colors: "Цвета",
    colors_used: "Эффект использует цветов",
    colors_builtin: "Эффект использует встроенные цвета",
    palettes: "Палитры",
    pal_rainbow: "Радуга",
    pal_ice: "Лёд",
    pal_sunset: "Закат",
    pal_forest: "Лес",
    pal_pink: "Неон",
    apply_light: "Применить подсветку",
    rgb_on: "Включить",
    rgb_off: "Выключить",
    light_note: "Подставка не сообщает текущий эффект — показаны последние применённые настройки.",
    language: "Язык",
    lang_auto: "Как в системе",
    device_address: "Адрес Bluetooth",
    address_hint: "«auto» — найти устройство с именем FlyDigi BS3PRO, или MAC вида AA:BB:CC:DD:EE:FF",
    poll_interval: "Интервал опроса",
    seconds: "с",
    config_file: "Файл настроек",
    save: "Сохранить",
    about: "Неофициальная утилита. Протокол основан на проектах flydigi-bs3-linux и THRM.",
    done: "Готово",
    saved: "Сохранено",
    failed: "Ошибка",
};

pub static EN: Tr = Tr {
    app_title: "FlyDigi BS3 Pro Control",
    tab_overview: "Overview",
    tab_fan: "Fan",
    tab_light: "Lighting",
    tab_settings: "Settings",
    conn_searching: "Looking for the cooler…",
    conn_connected: "Connected",
    conn_disconnected: "Disconnected",
    reconnect: "Reconnect",
    busy: "Working…",
    err_no_adapter: "No Bluetooth adapter found, or it is powered off",
    err_not_found: "“FlyDigi BS3PRO” not found. Pair it in Bluetooth settings and turn it on.",
    err_no_chars: "The device lacks the FFF1/FFF2 control characteristics",
    err_timeout: "The cooler did not answer in time",
    err_disconnected: "Connection lost",
    err_bluetooth: "Bluetooth error",
    err_curve_points: "The curve needs 2 to 8 points",
    err_curve_temp: "Point temperatures must be within 20–100 °C",
    err_curve_rpm: "Point speeds must be within 1000–4000 RPM",
    err_curve_order: "Point temperatures must be strictly increasing",
    current_rpm: "Current speed",
    target_rpm: "Target speed",
    mode: "Mode",
    mode_realtime: "Manual RPM",
    mode_fixed: "Fixed gear",
    mode_auto_curve: "Auto curve",
    gear: "Gear",
    max_gear: "Maximum (switch)",
    max_gear_hint: "Limit set by the hardware switch on the cooler",
    unknown: "unknown",
    cpu: "CPU",
    gpu: "GPU",
    smoothed: "smoothed",
    no_sensor: "no sensor",
    history: "Last 5 minutes",
    history_hint: "Fan speed (left) and temperature (right)",
    rpm: "RPM",
    device: "Device",
    gear_quiet: "Quiet",
    gear_standard: "Standard",
    gear_performance: "Performance",
    gear_extreme: "Extreme",
    fixed_gears: "Fixed gears",
    realtime_rpm: "Exact speed",
    apply: "Apply",
    manual_disables_auto: "Setting the speed manually turns the auto curve off.",
    auto_curve: "Automatic curve",
    auto_enabled: "Drive the fan from temperature",
    temp_source: "Sensor",
    src_cpu: "CPU",
    src_gpu: "GPU",
    src_max: "Hottest (CPU/GPU)",
    add_point: "Add point",
    remove_point: "Remove point",
    reset_default: "Defaults",
    save_curve: "Save curve",
    revert: "Revert",
    unsaved: "Unsaved changes",
    calculated: "Calculated speed",
    last_applied: "Last sent",
    curve_hint: "Drag points with the mouse, double-click the chart to add a point, right-click a point to remove it.",
    panic_hint: "Safety: at 90 °C or above the cooler always runs at 4000 RPM. Changes under 100 RPM are not sent.",
    temperature: "Temperature",
    lighting: "RGB lighting",
    light_mode: "Effect",
    lm_off: "Off",
    lm_smart: "Thermal (by temperature)",
    lm_static: "Single color",
    lm_multi: "Multi-color",
    lm_rotation: "Rotation",
    lm_flowing: "Rainbow flow",
    lm_breathing: "Breathing",
    speed: "Animation speed",
    sp_fast: "Fast",
    sp_medium: "Medium",
    sp_slow: "Slow",
    brightness: "Brightness",
    colors: "Colors",
    colors_used: "Colors used by this effect",
    colors_builtin: "This effect uses built-in colors",
    palettes: "Palettes",
    pal_rainbow: "Rainbow",
    pal_ice: "Ice",
    pal_sunset: "Sunset",
    pal_forest: "Forest",
    pal_pink: "Neon",
    apply_light: "Apply lighting",
    rgb_on: "On",
    rgb_off: "Off",
    light_note: "The cooler does not report its current effect; the last applied settings are shown.",
    language: "Language",
    lang_auto: "System default",
    device_address: "Bluetooth address",
    address_hint: "“auto” finds a device named FlyDigi BS3PRO, or give a MAC like AA:BB:CC:DD:EE:FF",
    poll_interval: "Poll interval",
    seconds: "s",
    config_file: "Settings file",
    save: "Save",
    about: "Unofficial tool. Protocol based on the flydigi-bs3-linux and THRM projects.",
    done: "Done",
    saved: "Saved",
    failed: "Failed",
};

impl Tr {
    pub fn gear(&self, g: Option<Gear>) -> &'static str {
        match g {
            Some(Gear::Quiet) => self.gear_quiet,
            Some(Gear::Standard) => self.gear_standard,
            Some(Gear::Performance) => self.gear_performance,
            Some(Gear::Extreme) => self.gear_extreme,
            None => self.unknown,
        }
    }

    pub fn work_mode(&self, m: WorkMode) -> &'static str {
        match m {
            WorkMode::Realtime => self.mode_realtime,
            WorkMode::Fixed => self.mode_fixed,
        }
    }

    pub fn light_mode(&self, m: LightMode) -> &'static str {
        match m {
            LightMode::Off => self.lm_off,
            LightMode::SmartTemp => self.lm_smart,
            LightMode::StaticSingle => self.lm_static,
            LightMode::StaticMulti => self.lm_multi,
            LightMode::Rotation => self.lm_rotation,
            LightMode::Flowing => self.lm_flowing,
            LightMode::Breathing => self.lm_breathing,
        }
    }

    pub fn light_speed(&self, s: LightSpeed) -> &'static str {
        match s {
            LightSpeed::Fast => self.sp_fast,
            LightSpeed::Medium => self.sp_medium,
            LightSpeed::Slow => self.sp_slow,
        }
    }

    pub fn temp_source(&self, s: TempSource) -> &'static str {
        match s {
            TempSource::Cpu => self.src_cpu,
            TempSource::Gpu => self.src_gpu,
            TempSource::Max => self.src_max,
        }
    }

    pub fn curve_error(&self, e: CurveError) -> &'static str {
        match e {
            CurveError::PointCount => self.err_curve_points,
            CurveError::TempRange => self.err_curve_temp,
            CurveError::RpmRange => self.err_curve_rpm,
            CurveError::NotIncreasing => self.err_curve_order,
        }
    }
}
