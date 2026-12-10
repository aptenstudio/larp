//! The `[options]` and `[mouse]` keys of `controls.native.ini` (split out of
//! `config.rs`; ported from truekeys, crates/controls/src/config.rs, MIT,
//! Copyright (c) 2026 the truekeys contributors, github.com/FiveNine/truekeys
//! @ af58f67; the licence is in `super::super`). larp's additions:
//! `keep_pad`, `pad_turn`, `pad_turn_except` and `trace_reads` (the module
//! docs of `super::super::bind`, its `bind_plan` and `super::super::trace`
//! say what they do).

use super::super::bind::PadTurn;
use super::super::keys::key_code;
use super::{CameraMode, Config, IGNORED_OPTIONS, action_name};

impl Config {
    pub(super) fn option(&mut self, key: &str, value: &str) -> Result<(), String> {
        let ms = || {
            value
                .parse::<u64>()
                .map_err(|_| format!("{key}: expected milliseconds"))
        };
        let on_off = || match value.to_ascii_lowercase().as_str() {
            "on" | "true" | "1" | "yes" => Ok(true),
            "off" | "false" | "0" | "no" => Ok(false),
            _ => Err(format!("{key}: expected on or off")),
        };
        match key {
            "aim_key" if value.is_empty() => self.aim_key = None,
            "aim_key" => {
                self.aim_key = Some(key_code(value).ok_or_else(|| format!("unknown key {value}"))?)
            }
            "tap_ms" => self.tap_ms = ms()?,
            "wheel_ms" => self.wheel_ms = ms()?,
            "wheel_gap_ms" => self.wheel_gap_ms = ms()?,
            "throttle_reset_ms" => self.throttle_reset_ms = ms()?,
            "map_pan_speed" | "map_cursor_speed" => {
                let v = value
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .ok_or_else(|| format!("{key}: expected a number above 0"))?;
                match key {
                    "map_pan_speed" => self.map_pan_speed = v,
                    _ => self.map_cursor_speed = v,
                }
            }
            "map_click_slop" => {
                self.map_click_slop = value
                    .parse::<i32>()
                    .ok()
                    .filter(|v| (0..=200).contains(v))
                    .ok_or_else(|| format!("{key}: expected 0-200"))?
            }
            "keep_pad" => self.keep_pad = on_off()?,
            "pad_turn" => {
                self.pad_turn = match value.to_ascii_lowercase().as_str() {
                    "off" => PadTurn::Off,
                    "on" => PadTurn::On,
                    "slow" => PadTurn::Slow,
                    _ => return Err(format!("pad_turn: expected off, on or slow, not {value}")),
                }
            }
            "pad_turn_except" => {
                self.pad_turn_except = value.split_whitespace().map(action_name).collect()
            }
            "trace_reads" => self.trace_reads = on_off()?,
            "map_drag_invert" => self.map_drag_invert = on_off()?,
            "map_wheel_invert" => self.map_wheel_invert = on_off()?,
            "host_pad" => {
                self.host_pad_ignored = match value.to_ascii_lowercase().as_str() {
                    "ignore" | "off" => true,
                    "keep" | "on" => false,
                    _ => return Err(format!("host_pad: expected ignore or keep, not {value}")),
                }
            }
            "keybind" => {
                self.keybind.clear();
                for w in value.split_whitespace() {
                    let (a, kname) = w
                        .split_once(':')
                        .ok_or_else(|| format!("keybind: expected ACTION:Key, got {w}"))?;
                    let code =
                        key_code(kname).ok_or_else(|| format!("keybind: unknown key {kname}"))?;
                    self.keybind.push((action_name(a), code));
                }
            }
            k if k.starts_with("kind.") => {
                let kind = k[5..]
                    .parse::<u8>()
                    .map_err(|_| format!("{k}: expected kind.<0-255>"))?;
                self.kinds.retain(|(n, _)| *n != kind);
                self.kinds.push((kind, String::from(value)));
            }
            k if IGNORED_OPTIONS.contains(&k) => {
                if !self.ignored.iter().any(|i| i == k) {
                    self.ignored.push(String::from(k));
                }
            }
            _ => return Err(format!("unknown option {key}")),
        }
        Ok(())
    }

    pub(super) fn mouse_option(&mut self, key: &str, value: &str) -> Result<(), String> {
        let num = |lo: f32, hi: f32| {
            value
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && (lo..=hi).contains(v))
                .ok_or_else(|| format!("{key}: expected a number {lo}-{hi}"))
        };
        let flag = || match value.to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => Ok(true),
            "false" | "off" | "no" | "0" => Ok(false),
            _ => Err(format!("{key}: expected true or false")),
        };
        let m = &mut self.mouse;
        match key {
            "camera" => {
                m.camera = match value {
                    "native" => CameraMode::Native,
                    "direct" => CameraMode::Direct,
                    "look" => CameraMode::Look,
                    "off" => CameraMode::Off,
                    _ => return Err(String::from("camera: expected native, direct, look or off")),
                }
            }
            "sensitivity" => m.sensitivity = num(0.05, 10.0)?,
            "aim_sensitivity" => m.aim_sensitivity = num(0.05, 10.0)?,
            "vehicle_sensitivity" => m.vehicle_sensitivity = num(0.05, 10.0)?,
            "wheel_sensitivity" => m.wheel_sensitivity = num(0.05, 10.0)?,
            "invert_y" => m.invert_y = flag()?,
            "vertical_sensitivity" => m.vertical_sensitivity = num(0.05, 10.0)?,
            "no_coast" => m.no_coast = flag()?,
            "menu_hover" => m.menu_hover = flag()?,
            "menu_click_on_item" => m.menu_click_on_item = flag()?,
            "menu_cursor" => m.menu_cursor = flag()?,
            "menu_pointer_speed" => m.menu_pointer_speed = num(0.05, 10.0)?,
            "zoom_scale" => m.zoom_scale = flag()?,
            "vehicle_auto_center" => {
                m.vehicle_auto_center = match value.to_ascii_lowercase().as_str() {
                    "on" | "true" | "1" | "yes" => 0,
                    "off" | "false" | "0" | "no" => 1,
                    "auto" => 2,
                    _ => return Err(format!("{key}: expected on, off or auto")),
                }
            }
            _ => return Err(format!("unknown mouse setting {key}")),
        }
        Ok(())
    }
}
