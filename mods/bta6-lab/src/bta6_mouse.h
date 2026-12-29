// BTA6 Lab — Native PC Mouse & Direct Slider Engine for F4 Menu
// Copyright (c) 2026 Bizarelli (BTA6) — GPL-3.0-or-later
//
// Sovereign clean-room mouse controller integrated into BTA6_Lab.asi:
//   - Primary input source: `bta6_take_panel_pointer` exported by bta6.exe
//     (reads raw Win32 WM_MOUSEMOVE / WM_LBUTTON* / WM_RBUTTON* / WM_MOUSEWHEEL
//     directly from the window thread, immune to ViceHook's GetAsyncKeyState block).
//   - Automatic fallback: ViceHook `getMouseState` when running on another host.
//   - Non-invasive hover highlight (tracks only real cursor movement > 1.5 px,
//     never fights keyboard arrows/numpad or gamepad D-Pad navigation).
//   - 1-click row select / activate / toggle / submenu open.
//   - Direct `<` / `>` click stepping on Int / Float / List rows.
//   - Smooth continuous left-drag on Int / Float sliders with step quantization.
//   - Right-click (or breadcrumb bar left-click) goes back one submenu / closes.
#pragma once

#include <windows.h>
#include <algorithm>
#include <cmath>
#include <cstdint>

namespace bta6_mouse {

struct HostPointer {
    float nx = 0.f;
    float ny = 0.f;
    uint32_t buttons = 0;   // bit 0 = LMB, bit 1 = RMB
    uint32_t pressed = 0;   // edge bits since last poll
    uint32_t released = 0;  // edge bits since last poll
    int32_t wheel = 0;      // accumulated wheel steps (+up, -down)
    uint8_t valid = 0;
};

struct Layout {
    bool valid = false;
    bool hasCrumb = false;
    float x = 0.f;
    float w = 0.f;
    float crumbY0 = 0.f;
    float crumbY1 = 0.f;
    float rowsY = 0.f;
    float rowH = 0.f;
    int vis = 0;
    float right = 0.f;
    float sliderBoxW = 0.f;
    float listBoxW = 0.f;
    float px = 1.f / 1920.f;
    float winW = 1920.f;
    float winH = 1080.f;
};

struct State {
    Layout layout{};
    bool initialized = false;
    float lastNx = -1.f;
    float lastNy = -1.f;
    bool dragging = false;
    int dragMenu = -1;
    int dragIndex = -1;
    float dragBarX = 0.f;
    float dragBarW = 0.f;
    // Fallback tracking when running outside bta6.exe
    uint32_t vhPrevButtons = 0;
    int32_t vhPrevWheel = 0;
    bool vhWheelInit = false;
};

inline State& state() {
    static State s;
    return s;
}

inline void notifyHostOpen(bool open) {
    using SetOpenFn = void(__cdecl*)(uint8_t);
    static SetOpenFn fn = []() -> SetOpenFn {
        HMODULE exe = GetModuleHandleW(nullptr);
        return exe ? reinterpret_cast<SetOpenFn>(reinterpret_cast<void*>(GetProcAddress(exe, "bta6_set_panel_open")))
                   : nullptr;
    }();
    if (fn) fn(open ? 1u : 0u);
}

inline void reset() {
    State& s = state();
    s.layout.valid = false;
    s.initialized = false;
    s.dragging = false;
    s.dragMenu = -1;
    s.dragIndex = -1;
}

inline void publish(const Layout& l) {
    state().layout = l;
}

inline bool pollPointer(HostPointer& out) {
    using HostFn = uint8_t(__cdecl*)(HostPointer*);
    static HostFn hostFn = []() -> HostFn {
        HMODULE exe = GetModuleHandleW(nullptr);
        return exe ? reinterpret_cast<HostFn>(reinterpret_cast<void*>(GetProcAddress(exe, "bta6_take_panel_pointer")))
                   : nullptr;
    }();
    if (hostFn) {
        HostPointer p{};
        if (hostFn(&p) != 0 && p.valid) {
            out = p;
            return true;
        }
        // Even before the first WM_MOUSEMOVE, query current cursor position cleanly.
        HWND w = GetForegroundWindow();
        DWORD pid = 0;
        if (w) GetWindowThreadProcessId(w, &pid);
        POINT pt{};
        RECT r{};
        if (w && pid == GetCurrentProcessId() && GetCursorPos(&pt) && ScreenToClient(w, &pt) &&
            GetClientRect(w, &r) && r.right > 0 && r.bottom > 0) {
            p.nx = std::clamp(float(pt.x) / float(r.right), 0.f, 1.f);
            p.ny = std::clamp(float(pt.y) / float(r.bottom), 0.f, 1.f);
            p.valid = 1;
            out = p;
            return true;
        }
        return false;
    }

    // Fallback: ViceHook's getMouseState (immune to GetAsyncKeyState blocking).
    struct VhMouseState {
        uint32_t size;
        float x, y;
        BOOL inside;
        uint32_t buttons;
        int32_t wheel;
    };
    using VhFn = BOOL (*)(void*);
    static VhFn vhFn = []() -> VhFn {
        HMODULE vh = GetModuleHandleW(L"ViceHook.dll");
        return vh ? reinterpret_cast<VhFn>(reinterpret_cast<void*>(GetProcAddress(vh, "getMouseState"))) : nullptr;
    }();
    if (!vhFn) return false;
    VhMouseState v{};
    v.size = sizeof v;
    if (!vhFn(&v) || !v.inside) return false;
    State& s = state();
    out.nx = std::clamp(v.x, 0.f, 1.f);
    out.ny = std::clamp(v.y, 0.f, 1.f);
    out.buttons = v.buttons & 3u;
    out.pressed = out.buttons & ~s.vhPrevButtons;
    out.released = s.vhPrevButtons & ~out.buttons;
    s.vhPrevButtons = out.buttons;
    if (s.vhWheelInit) {
        out.wheel = (v.wheel - s.vhPrevWheel) / 120;
    } else {
        out.wheel = 0;
        s.vhWheelInit = true;
    }
    s.vhPrevWheel = v.wheel;
    out.valid = 1;
    return true;
}

// Quantizes a normalized slider fraction t in [0..1] onto an Int or Float item.
template <typename ItemT>
inline bool applySliderFraction(ItemT& it, float t, bool isInt, bool isFloat) {
    t = std::clamp(t, 0.f, 1.f);
    if (isInt && it.i) {
        const int span = it.imax - it.imin;
        if (span <= 0) return false;
        const int step = std::max(1, it.istep);
        const float raw = float(it.imin) + t * float(span);
        const int snapped = it.imin + int(std::lround((raw - float(it.imin)) / float(step))) * step;
        const int clamped = std::clamp(snapped, it.imin, it.imax);
        if (clamped == *it.i) return false;
        *it.i = clamped;
        return true;
    }
    if (isFloat && it.f) {
        const float span = it.fmax - it.fmin;
        if (span <= 1e-7f) return false;
        const float step = it.fstep > 0.f ? it.fstep : (span / 100.f);
        const float raw = it.fmin + t * span;
        const float snapped = it.fmin + std::round((raw - it.fmin) / step) * step;
        const float clamped = std::clamp(snapped, it.fmin, it.fmax);
        if (std::fabs(clamped - *it.f) <= 1e-6f) return false;
        *it.f = clamped;
        return true;
    }
    return false;
}

}  // namespace bta6_mouse
