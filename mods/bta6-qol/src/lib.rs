//! BTA6 Quality of Life Pack (`BTA6_QoL.asi`) — Native ViceHook plugin.
//!
//! Modular, hot-reloadable (`mods/BTA6_QoL/settings.ini`) PC QoL suite:
//! - Phone Auto-Pilot: engages native GPS driving (`TASK_VEHICLE_DRIVE_TO_COORD`)
//!   automatically when raising the cellphone while driving with a waypoint set,
//!   and releases cleanly on phone close, handbrake, arrival, or exit.
//! - Manual Auto-Pilot (Tap / Hold / Double-Tap trigger) + Wander fallback.
//! - Cruise Control (highway speed hold; cancels on brake or collision).
//! - One-tap Door Lock/Unlock (`SET_VEHICLE_DOORS_LOCKED`).
//! - One-tap All Windows Up/Down (`ROLL_DOWN_WINDOWS` / `ROLL_UP_WINDOW`).
//! - Keep Engine Running on short Tap exit vs turn off on Hold (`HoldThresholdMs`).
//! - Turn Signals & Hazard Lights (`SET_VEHICLE_INDICATOR_LIGHTS`).
//! - Optional Walk Toggle (`SET_PED_MAX_MOVE_BLEND_RATIO`) & Personal Vehicle Protection.

use std::ffi::{c_char, c_void};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(module_name: *const u8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> *mut c_void;
}

static PANEL_MENU_OPEN: AtomicBool = AtomicBool::new(false);

type SetPanelOpenFn = extern "C" fn(u8);

fn notify_host_panel_open(open: bool) {
    unsafe {
        let host = GetModuleHandleA(std::ptr::null());
        if host.is_null() {
            return;
        }
        let proc = GetProcAddress(host, b"bta6_set_panel_open\0".as_ptr());
        if !proc.is_null() {
            let f: SetPanelOpenFn = std::mem::transmute(proc);
            f(u8::from(open));
        }
    }
}

unsafe extern "C" fn on_panel_opened(_name: *const c_char, _json: *const c_char, _ctx: *mut c_void) {
    PANEL_MENU_OPEN.store(true, Ordering::Release);
    notify_host_panel_open(true);
}

unsafe extern "C" fn on_panel_closed(_name: *const c_char, _json: *const c_char, _ctx: *mut c_void) {
    PANEL_MENU_OPEN.store(false, Ordering::Release);
    notify_host_panel_open(false);
}

fn subscribe_panel_events() -> bool {
    unsafe {
        let self_mod = GetModuleHandleA(b"BTA6_QoL.asi\0".as_ptr());
        if self_mod.is_null() {
            return false;
        }
        let mut subscribed = 0i32;
        for name in [
            b"kerosene.menu_opened\0".as_slice(),
            b"menu_opened\0".as_slice(),
        ] {
            if vicehook::sys::eventSubscribe(
                self_mod,
                name.as_ptr().cast(),
                on_panel_opened as *mut c_void,
                std::ptr::null_mut(),
            ) > 0
            {
                subscribed += 1;
            }
        }
        for name in [
            b"kerosene.menu_closed\0".as_slice(),
            b"menu_closed\0".as_slice(),
        ] {
            if vicehook::sys::eventSubscribe(
                self_mod,
                name.as_ptr().cast(),
                on_panel_closed as *mut c_void,
                std::ptr::null_mut(),
            ) > 0
            {
                subscribed += 1;
            }
        }
        subscribed >= 2
    }
}

type SetPhoneActiveFn = extern "C" fn(u8);

fn resolve_phone_bridge() -> Option<SetPhoneActiveFn> {
    unsafe {
        let host = GetModuleHandleA(std::ptr::null());
        if host.is_null() {
            return None;
        }
        let proc = GetProcAddress(host, b"bta6_set_phone_active\0".as_ptr());
        if proc.is_null() {
            None
        } else {
            Some(std::mem::transmute::<*mut c_void, SetPhoneActiveFn>(proc))
        }
    }
}

use vicehook::natives::{AUDIO, ENTITY, HUD, MAP, PED, PLAYER, TASK, VEHICLE};
use vicehook::{Entity, Vector3};

vicehook::plugin!(main);

const DEFAULT_SETTINGS_INI: &str = "\
# BTA6 Quality of Life Pack (hot-reloaded live every ~500 ms; also editable in Biza's Launcher -> Mods)
Enabled = 1
ShowNotifications = 1
HoldThresholdMs = 280
DoubleTapMs = 280

# Piloto Automatico no Celular & Manual
PhoneAutoPilot = 1
AutoPilotStyle = normal
AutoPilotSpeedKmh = 90
AutoPilotWanderFallback = 1
AutoPilotKey = B
AutoPilotTrigger = tap

# Cruise Control (Velocidade Constante)
CruiseControl = 1
CruiseKey = K

# Acoes Rapidas no Carro (mao esquerda)
DoorLockEnabled = 1
DoorLockKey = G
WindowsEnabled = 1
WindowsKey = N
KeepEngineOnExit = 1
ExitVehicleKey = F
IndicatorsEnabled = 1
IndicatorLeftKey = Comma
IndicatorRightKey = Period
HazardKey = Slash

# A Pe & Imersao
WalkToggleEnabled = 0
WalkKey = none
ProtectVehicle = 1
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TriggerKind {
    Tap,
    Hold,
    DoubleTap,
}

impl TriggerKind {
    fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "hold" => Self::Hold,
            "double_tap" | "doubletap" | "2xtap" | "double" => Self::DoubleTap,
            _ => Self::Tap,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DriveStyle {
    Normal,
    Fast,
    Cautious,
}

impl DriveStyle {
    fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "fast" | "rushed" | "apressado" => Self::Fast,
            "cautious" | "calm" | "cauteloso" => Self::Cautious,
            _ => Self::Normal,
        }
    }

    fn flags(self) -> i32 {
        match self {
            Self::Normal => 786_603,
            Self::Fast => 787_004,
            Self::Cautious => 447,
        }
    }
}

#[derive(Clone, Debug)]
struct Config {
    enabled: bool,
    notifications: bool,
    hold_ms: u64,
    double_tap_ms: u64,
    phone_autopilot: bool,
    autopilot_style: DriveStyle,
    autopilot_speed_kmh: f32,
    autopilot_wander_fallback: bool,
    autopilot_key: u32,
    autopilot_trigger: TriggerKind,
    cruise_control: bool,
    cruise_key: u32,
    door_lock_enabled: bool,
    door_lock_key: u32,
    windows_enabled: bool,
    windows_key: u32,
    keep_engine_on_exit: bool,
    exit_vehicle_key: u32,
    indicators_enabled: bool,
    indicator_left_key: u32,
    indicator_right_key: u32,
    hazard_key: u32,
    walk_toggle_enabled: bool,
    walk_key: u32,
    protect_vehicle: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            notifications: true,
            hold_ms: 280,
            double_tap_ms: 280,
            phone_autopilot: true,
            autopilot_style: DriveStyle::Normal,
            autopilot_speed_kmh: 90.0,
            autopilot_wander_fallback: true,
            autopilot_key: b'B' as u32,
            autopilot_trigger: TriggerKind::Tap,
            cruise_control: true,
            cruise_key: b'K' as u32,
            door_lock_enabled: true,
            door_lock_key: b'G' as u32,
            windows_enabled: true,
            windows_key: b'N' as u32,
            keep_engine_on_exit: true,
            exit_vehicle_key: b'F' as u32,
            indicators_enabled: true,
            indicator_left_key: 0xBC,
            indicator_right_key: 0xBE,
            hazard_key: 0xBF,
            walk_toggle_enabled: false,
            walk_key: 0,
            protect_vehicle: true,
        }
    }
}

fn parse_bool(s: &str) -> bool {
    matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "1" | "on" | "true" | "yes"
    )
}

fn parse_vk(s: &str) -> u32 {
    let t = s.trim().to_ascii_uppercase();
    if t.is_empty() || matches!(t.as_str(), "NONE" | "OFF" | "UNBOUND") {
        return 0;
    }
    if t.len() == 1 && t.as_bytes()[0].is_ascii_alphanumeric() {
        return u32::from(t.as_bytes()[0]);
    }
    if let Some(hex) = t.strip_prefix("0X") {
        return u32::from_str_radix(hex, 16).unwrap_or(0);
    }
    match t.as_str() {
        "SHIFT" | "LSHIFT" => 0x10,
        "CTRL" | "CONTROL" | "LCTRL" => 0x11,
        "ALT" | "LALT" => 0x12,
        "CAPSLOCK" | "CAPS" => 0x14,
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "ENTER" | "RETURN" => 0x0D,
        "BACKSPACE" => 0x08,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "COMMA" => 0xBC,
        "MINUS" => 0xBD,
        "PERIOD" | "DOT" => 0xBE,
        "SLASH" => 0xBF,
        "SEMICOLON" => 0xBA,
        "LBRACKET" => 0xDB,
        "BACKSLASH" => 0xDC,
        "RBRACKET" => 0xDD,
        "NUM0" => 0x60,
        "NUM1" => 0x61,
        "NUM2" => 0x62,
        "NUM3" => 0x63,
        "NUM4" => 0x64,
        "NUM5" => 0x65,
        "NUM6" => 0x66,
        "NUM7" => 0x67,
        "NUM8" => 0x68,
        "NUM9" => 0x69,
        _ => 0,
    }
}

fn parse_config(text: &str) -> Config {
    let mut c = Config::default();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "enabled" => c.enabled = parse_bool(v),
            "shownotifications" => c.notifications = parse_bool(v),
            "holdthresholdms" => {
                if let Ok(ms) = v.parse::<u64>() {
                    c.hold_ms = ms.clamp(150, 700);
                }
            }
            "doubletapms" => {
                if let Ok(ms) = v.parse::<u64>() {
                    c.double_tap_ms = ms.clamp(150, 600);
                }
            }
            "phoneautopilot" => c.phone_autopilot = parse_bool(v),
            "autopilotstyle" => c.autopilot_style = DriveStyle::parse(v),
            "autopilotspeedkmh" => {
                if let Ok(s) = v.parse::<f32>() {
                    c.autopilot_speed_kmh = s.clamp(25.0, 220.0);
                }
            }
            "autopilotwanderfallback" => c.autopilot_wander_fallback = parse_bool(v),
            "autopilotkey" => c.autopilot_key = parse_vk(v),
            "autopilottrigger" => c.autopilot_trigger = TriggerKind::parse(v),
            "cruisecontrol" => c.cruise_control = parse_bool(v),
            "cruisekey" => c.cruise_key = parse_vk(v),
            "doorlockenabled" => c.door_lock_enabled = parse_bool(v),
            "doorlockkey" => c.door_lock_key = parse_vk(v),
            "windowsenabled" => c.windows_enabled = parse_bool(v),
            "windowskey" => c.windows_key = parse_vk(v),
            "keepengineonexit" => c.keep_engine_on_exit = parse_bool(v),
            "exitvehiclekey" => c.exit_vehicle_key = parse_vk(v),
            "indicatorsenabled" => c.indicators_enabled = parse_bool(v),
            "indicatorleftkey" => c.indicator_left_key = parse_vk(v),
            "indicatorrightkey" => c.indicator_right_key = parse_vk(v),
            "hazardkey" => c.hazard_key = parse_vk(v),
            "walktoggleenabled" => c.walk_toggle_enabled = parse_bool(v),
            "walkkey" => c.walk_key = parse_vk(v),
            "protectvehicle" => c.protect_vehicle = parse_bool(v),
            _ => {}
        }
    }
    c
}

fn settings_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("mods").join("BTA6_QoL").join("settings.ini");
        }
    }
    PathBuf::from("mods\\BTA6_QoL\\settings.ini")
}

fn ensure_and_load_config(path: &PathBuf) -> (Config, Option<SystemTime>) {
    if !path.is_file() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, DEFAULT_SETTINGS_INI);
    }
    let mtime = fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let cfg = fs::read_to_string(path)
        .map(|s| parse_config(&s))
        .unwrap_or_default();
    (cfg, mtime)
}

/// Reusable gesture detector supporting Tap, Hold (`hold_ms`), and Double-Tap (`double_ms`).
#[derive(Default)]
struct GestureState {
    was_down: bool,
    down_at: Option<Instant>,
    hold_fired: bool,
    last_tap_at: Option<Instant>,
}

impl GestureState {
    fn poll(&mut self, vk: u32, kind: TriggerKind, hold_ms: u64, double_ms: u64) -> bool {
        if vk == 0 {
            self.was_down = false;
            return false;
        }
        let down = vicehook::key_down(vk);
        let now = Instant::now();
        let mut fired = false;
        match kind {
            TriggerKind::Tap => {
                if down && !self.was_down {
                    fired = true;
                }
            }
            TriggerKind::Hold => {
                if down && !self.was_down {
                    self.down_at = Some(now);
                    self.hold_fired = false;
                } else if down && !self.hold_fired {
                    if let Some(t) = self.down_at {
                        if now.duration_since(t) >= Duration::from_millis(hold_ms) {
                            self.hold_fired = true;
                            fired = true;
                        }
                    }
                } else if !down {
                    self.down_at = None;
                    self.hold_fired = false;
                }
            }
            TriggerKind::DoubleTap => {
                if down && !self.was_down {
                    if let Some(prev) = self.last_tap_at {
                        if now.duration_since(prev) <= Duration::from_millis(double_ms) {
                            self.last_tap_at = None;
                            fired = true;
                        } else {
                            self.last_tap_at = Some(now);
                        }
                    } else {
                        self.last_tap_at = Some(now);
                    }
                }
            }
        }
        self.was_down = down;
        fired
    }
}

/// Edge-triggered key press helper with zero missed releases.
#[derive(Default)]
struct EdgeKey {
    was_down: bool,
}

impl EdgeKey {
    fn pressed(&mut self, vk: u32) -> bool {
        if vk == 0 {
            self.was_down = false;
            return false;
        }
        let down = vicehook::key_down(vk);
        let fired = down && !self.was_down;
        self.was_down = down;
        fired
    }
}

fn entity_valid(e: Entity) -> bool {
    (e.a != 0 || e.b != 0) && ENTITY::DOES_ENTITY_EXIST(e)
}

fn entity_eq(a: Entity, b: Entity) -> bool {
    a.a == b.a && a.b == b.b
}

fn dist2d(a: Vector3, b: Vector3) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn toast(cfg: &Config, msg: &str) {
    if cfg.notifications {
        vicehook::notify(msg);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AutoPilotSource {
    Off,
    Phone,
    Manual,
}

fn main() {
    let cfg_path = settings_path();
    let (mut cfg, mut last_mtime) = ensure_and_load_config(&cfg_path);
    let mut last_reload_check = Instant::now();
    let phone_bridge = resolve_phone_bridge();
    let panel_events = subscribe_panel_events();
    let mut last_bridge_phone: Option<bool> = None;
    vicehook::log(&format!(
        "BTA6_QoL.asi loaded (Phone AutoPilot + Bridge={} + F4PanelEvents={} + Cruise + Car Controls + Walk)",
        phone_bridge.is_some(),
        panel_events,
    ));

    let mut ap_source = AutoPilotSource::Off;
    let mut ap_target = Vector3::new(0.0, 0.0, 0.0);
    let mut ap_gesture = GestureState::default();
    let mut phone_hands_off_since: Option<Instant> = None;

    let mut cruise_speed_mps: Option<f32> = None;
    let mut cruise_key = EdgeKey::default();

    let mut door_key = EdgeKey::default();
    let mut windows_key = EdgeKey::default();
    let mut windows_down = false;

    let mut ind_left_key = EdgeKey::default();
    let mut ind_right_key = EdgeKey::default();
    let mut hazard_key = EdgeKey::default();
    let mut ind_left_on = false;
    let mut ind_right_on = false;

    let mut walk_key = EdgeKey::default();
    let mut walk_active = false;

    // Track F tap vs hold for KeepEngineOnExit.
    let mut exit_down_at: Option<Instant> = None;
    let mut last_exit_hold = false;
    let mut last_driven_veh: Option<Entity> = None;
    let mut protected_veh: Option<Entity> = None;
    let mut was_in_vehicle = false;

    loop {
        // Hot-reload settings.ini every 500 ms without restarting the game.
        if last_reload_check.elapsed() >= Duration::from_millis(500) {
            last_reload_check = Instant::now();
            if let Ok(meta) = fs::metadata(&cfg_path) {
                let mtime = meta.modified().ok();
                if mtime != last_mtime {
                    last_mtime = mtime;
                    if let Ok(text) = fs::read_to_string(&cfg_path) {
                        cfg = parse_config(&text);
                        vicehook::log("BTA6_QoL: hot-reloaded settings.ini");
                    }
                }
            }
        }

        let ped = PLAYER::PLAYER_PED_ID();
        let valid_ped = entity_valid(ped);
        let phone_task = valid_ped && PED::IS_PED_RUNNING_MOBILE_PHONE_TASK(ped, false);
        // Never treat voice calls / mission dialogues as an interactive cellphone panel.
        let in_scripted_call = valid_ped && AUDIO::IS_SCRIPTED_CONVERSATION_PLAYING(0);
        let phone_ui_open = phone_task && !in_scripted_call;
        let f4_panel_open = PANEL_MENU_OPEN.load(Ordering::Acquire);
        let nav_panel_open = phone_ui_open || f4_panel_open;
        if let Some(push) = phone_bridge {
            if last_bridge_phone != Some(nav_panel_open) {
                last_bridge_phone = Some(nav_panel_open);
                push(u8::from(nav_panel_open));
            }
        }

        if !cfg.enabled {
            vicehook::wait(50);
            continue;
        }

        if !valid_ped {
            vicehook::wait(50);
            continue;
        }

        let in_veh = PED::IS_PED_IN_ANY_VEHICLE(ped, false, false, false);
        let veh = if in_veh {
            PED::GET_VEHICLE_PED_IS_USING(ped, false)
        } else {
            Entity::default()
        };
        let is_driver =
            in_veh && entity_valid(veh) && entity_eq(VEHICLE::GET_PED_IN_VEHICLE_SEAT(veh, -1), ped);

        // Track personal vehicle & KeepEngineOnExit (short tap F keeps engine on; hold F turns off).
        if is_driver {
            last_driven_veh = Some(veh);
            if cfg.protect_vehicle && protected_veh.map_or(true, |p| !entity_eq(p, veh)) {
                if let Some(old) = protected_veh.take() {
                    if entity_valid(old) {
                        let mut handle = old;
                        ENTITY::SET_VEHICLE_AS_NO_LONGER_NEEDED(&mut handle as *mut Entity as u64);
                    }
                }
                ENTITY::SET_ENTITY_AS_MISSION_ENTITY(veh, true, true);
                protected_veh = Some(veh);
            }
            if cfg.keep_engine_on_exit && cfg.exit_vehicle_key != 0 {
                let f_down = vicehook::key_down(cfg.exit_vehicle_key);
                if f_down && exit_down_at.is_none() {
                    exit_down_at = Some(Instant::now());
                    last_exit_hold = false;
                } else if f_down {
                    if let Some(t) = exit_down_at {
                        if t.elapsed() >= Duration::from_millis(cfg.hold_ms) {
                            last_exit_hold = true;
                        }
                    }
                } else if exit_down_at.is_some() {
                    exit_down_at = None;
                }
            }
        } else if was_in_vehicle && cfg.keep_engine_on_exit {
            // Just stepped out of the vehicle: short tap keeps engine + headlights running.
            if let Some(v) = last_driven_veh {
                if entity_valid(v) {
                    if last_exit_hold {
                        VEHICLE::SET_VEHICLE_ENGINE_ON(v, false, true, false);
                        toast(&cfg, "BTA6 QoL: Motor desligado");
                    } else {
                        VEHICLE::SET_VEHICLE_ENGINE_ON(v, true, true, false);
                    }
                }
            }
            last_exit_hold = false;
            exit_down_at = None;
        }
        was_in_vehicle = is_driver;

        if !is_driver {
            // Reset vehicle-only states cleanly on exit.
            if ap_source != AutoPilotSource::Off {
                ap_source = AutoPilotSource::Off;
            }
            phone_hands_off_since = None;
            cruise_speed_mps = None;
            ind_left_on = false;
            ind_right_on = false;

            // On-foot Walk Toggle.
            if cfg.walk_toggle_enabled && walk_key.pressed(cfg.walk_key) {
                walk_active = !walk_active;
                toast(
                    &cfg,
                    if walk_active {
                        "BTA6 QoL: Modo Caminhada ON"
                    } else {
                        "BTA6 QoL: Modo Caminhada OFF"
                    },
                );
            }
            if cfg.walk_toggle_enabled && walk_active {
                if vicehook::key_down(0x10) {
                    // Holding Shift temporarily breaks walk mode.
                    walk_active = false;
                } else {
                    PED::SET_PED_MAX_MOVE_BLEND_RATIO(ped, 1.0);
                }
            }
            vicehook::wait(16);
            continue;
        }

        // --- DRIVER MODE ---
        let wp_active = HUD::IS_WAYPOINT_ACTIVE();
        let handbrake_down = vicehook::key_down(0x20); // Space
        let driver_wasd_down = vicehook::key_down(b'W' as u32)
            || vicehook::key_down(b'S' as u32)
            || vicehook::key_down(b'A' as u32)
            || vicehook::key_down(b'D' as u32);
        let manual_steer_or_brake = !phone_ui_open && driver_wasd_down;
        let in_chase_or_combat = PLAYER::GET_PLAYER_WANTED_LEVEL(ped) > 0
            || PED::IS_PED_IN_COMBAT(ped, Entity::default());

        // Require the interactive phone panel (not a voice call, not in combat/chase)
        // AND ~400 ms hands-off WASD so Phone Auto-Pilot never hijacks steering mid-maneuver.
        let phone_ap_eligible = cfg.phone_autopilot && phone_ui_open && wp_active && !in_chase_or_combat;
        if phone_ap_eligible && !driver_wasd_down && !handbrake_down {
            if phone_hands_off_since.is_none() {
                phone_hands_off_since = Some(Instant::now());
            }
        } else {
            phone_hands_off_since = None;
        }
        let phone_ap_ready = phone_hands_off_since
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(400));

        // 1. Auto-Pilot (Phone automatic OR manual gesture key).
        let manual_ap_hit = ap_gesture.poll(
            cfg.autopilot_key,
            cfg.autopilot_trigger,
            cfg.hold_ms,
            cfg.double_tap_ms,
        );

        let speed_mps = cfg.autopilot_speed_kmh / 3.6;
        if manual_ap_hit {
            if ap_source != AutoPilotSource::Off {
                TASK::CLEAR_PED_TASKS(ped, true, false);
                ap_source = AutoPilotSource::Off;
                toast(&cfg, "BTA6 QoL: Piloto Automatico OFF");
            } else if wp_active {
                let wp = MAP::_GET_WAYPOINT_COORDS();
                let pos = ENTITY::GET_ENTITY_COORDS(veh, true);
                if dist2d(pos, wp) > 22.0 {
                    let model = ENTITY::GET_ENTITY_MODEL(veh);
                    TASK::TASK_VEHICLE_DRIVE_TO_COORD(
                        ped,
                        veh,
                        wp,
                        speed_mps,
                        0,
                        model,
                        cfg.autopilot_style.flags(),
                        16.0,
                        1.0,
                    );
                    TASK::SET_DRIVE_TASK_CRUISE_SPEED(ped, speed_mps);
                    ap_target = wp;
                    ap_source = AutoPilotSource::Manual;
                    cruise_speed_mps = None;
                    toast(&cfg, "BTA6 QoL: Piloto Automatico (GPS) ON");
                }
            } else if cfg.autopilot_wander_fallback {
                TASK::TASK_VEHICLE_DRIVE_WANDER(
                    ped,
                    veh,
                    speed_mps,
                    cfg.autopilot_style.flags() as u32,
                    false,
                );
                ap_source = AutoPilotSource::Manual;
                cruise_speed_mps = None;
                toast(&cfg, "BTA6 QoL: Piloto Automatico (Passeio) ON");
            }
        } else if phone_ap_ready && ap_source == AutoPilotSource::Off {
            let wp = MAP::_GET_WAYPOINT_COORDS();
            let pos = ENTITY::GET_ENTITY_COORDS(veh, true);
            if dist2d(pos, wp) > 22.0 {
                let model = ENTITY::GET_ENTITY_MODEL(veh);
                TASK::TASK_VEHICLE_DRIVE_TO_COORD(
                    ped,
                    veh,
                    wp,
                    speed_mps,
                    0,
                    model,
                    cfg.autopilot_style.flags(),
                    16.0,
                    1.0,
                );
                TASK::SET_DRIVE_TASK_CRUISE_SPEED(ped, speed_mps);
                ap_target = wp;
                ap_source = AutoPilotSource::Phone;
                cruise_speed_mps = None;
                toast(&cfg, "BTA6 QoL: Piloto Automatico (Celular + GPS)");
            }
        }

        // Maintain / cleanly disengage Auto-Pilot.
        if ap_source != AutoPilotSource::Off {
            let pos = ENTITY::GET_ENTITY_COORDS(veh, true);
            let arrived = wp_active && dist2d(pos, ap_target) <= 22.0;
            let phone_closed =
                ap_source == AutoPilotSource::Phone && (!phone_ui_open || in_chase_or_combat);
            let manual_cancel =
                handbrake_down || (ap_source == AutoPilotSource::Manual && manual_steer_or_brake);

            if arrived || phone_closed || manual_cancel {
                TASK::CLEAR_PED_TASKS(ped, true, false);
                ap_source = AutoPilotSource::Off;
                if arrived {
                    toast(&cfg, "BTA6 QoL: Chegou ao destino");
                } else if phone_closed {
                    toast(&cfg, "BTA6 QoL: Controle devolvido");
                } else {
                    toast(&cfg, "BTA6 QoL: Piloto Automatico OFF");
                }
            } else if wp_active {
                // Re-target if player moved the waypoint while on the phone.
                let cur_wp = MAP::_GET_WAYPOINT_COORDS();
                if dist2d(cur_wp, ap_target) > 30.0 {
                    let model = ENTITY::GET_ENTITY_MODEL(veh);
                    TASK::TASK_VEHICLE_DRIVE_TO_COORD(
                        ped,
                        veh,
                        cur_wp,
                        speed_mps,
                        0,
                        model,
                        cfg.autopilot_style.flags(),
                        16.0,
                        1.0,
                    );
                    ap_target = cur_wp;
                }
            }
        }

        // 2. Cruise Control (cancels on S/Space brake or sudden impact).
        if cfg.cruise_control && ap_source == AutoPilotSource::Off {
            if cruise_key.pressed(cfg.cruise_key) {
                if cruise_speed_mps.is_some() {
                    cruise_speed_mps = None;
                    toast(&cfg, "BTA6 QoL: Cruise Control OFF");
                } else {
                    let cur = ENTITY::GET_ENTITY_SPEED(veh);
                    if cur >= 5.5 {
                        cruise_speed_mps = Some(cur.clamp(5.5, 72.0));
                        let kmh = (cur * 3.6).round() as i32;
                        toast(&cfg, &format!("BTA6 QoL: Cruise {kmh} km/h"));
                    } else {
                        toast(&cfg, "BTA6 QoL: Acelere acima de 20 km/h para Cruise");
                    }
                }
            }
            if let Some(target) = cruise_speed_mps {
                let cur = ENTITY::GET_ENTITY_SPEED(veh);
                if handbrake_down || vicehook::key_down(b'S' as u32) || cur < target * 0.55 {
                    cruise_speed_mps = None;
                    toast(&cfg, "BTA6 QoL: Cruise Control OFF");
                } else if !vicehook::key_down(b'W' as u32) && cur < target {
                    let next = (cur + 0.35).min(target);
                    VEHICLE::SET_VEHICLE_FORWARD_SPEED(veh, next, false);
                }
            }
        }

        // 3. One-tap Door Lock/Unlock inside car (outside car G remains QuickThrow).
        if cfg.door_lock_enabled && !phone_ui_open && door_key.pressed(cfg.door_lock_key) {
            let status = VEHICLE::GET_VEHICLE_DOOR_LOCK_STATUS(veh);
            if status == 2 {
                VEHICLE::SET_VEHICLE_DOORS_LOCKED(veh, 1);
                toast(&cfg, "BTA6 QoL: Portas Destrancadas");
            } else {
                VEHICLE::SET_VEHICLE_DOORS_LOCKED(veh, 2);
                toast(&cfg, "BTA6 QoL: Portas Trancadas");
            }
        }

        // 4. One-tap All Windows Down/Up.
        if cfg.windows_enabled && !phone_ui_open && windows_key.pressed(cfg.windows_key) {
            windows_down = !windows_down;
            if windows_down {
                VEHICLE::ROLL_DOWN_WINDOWS(veh);
                toast(&cfg, "BTA6 QoL: Vidros Abertos");
            } else {
                for w in 0..4 {
                    VEHICLE::ROLL_UP_WINDOW(veh, w);
                }
                toast(&cfg, "BTA6 QoL: Vidros Fechados");
            }
        }

        // 5. Turn Signals & Hazard Lights.
        if cfg.indicators_enabled && !phone_ui_open {
            if ind_left_key.pressed(cfg.indicator_left_key) {
                ind_left_on = !ind_left_on;
                ind_right_on = false;
                VEHICLE::SET_VEHICLE_INDICATOR_LIGHTS(veh, ind_left_on, false);
            }
            if ind_right_key.pressed(cfg.indicator_right_key) {
                ind_right_on = !ind_right_on;
                ind_left_on = false;
                VEHICLE::SET_VEHICLE_INDICATOR_LIGHTS(veh, false, ind_right_on);
            }
            if hazard_key.pressed(cfg.hazard_key) {
                let next = !(ind_left_on && ind_right_on);
                ind_left_on = next;
                ind_right_on = next;
                VEHICLE::SET_VEHICLE_INDICATOR_LIGHTS(veh, next, next);
                toast(
                    &cfg,
                    if next {
                        "BTA6 QoL: Pisca-Alerta ON"
                    } else {
                        "BTA6 QoL: Pisca-Alerta OFF"
                    },
                );
            }
        }

        vicehook::wait(16);
    }
}
