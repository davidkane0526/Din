// DKMaterial 的 C 接口 + 玻璃样式（1.3 预览，上游只有 C++ 接口）。
// 上游若提供 dkm_set_glass_style_*，删掉 native/ 并改用官方导出即可。
#include "adapters/CAbiBridge.cpp"

extern "C" int32_t DKM_CALL din_set_glass_style(uintptr_t hwnd, float thickness, uint32_t accentRgb,
                                                float accent, float fill) noexcept {
    return withSession(hwnd, true, [&](MaterialSession& s) -> HRESULT {
        GlassStyleV1 style{};
        style.thickness = thickness;
        style.accentRgb = accentRgb;
        style.accent = accent;
        style.fill = fill;
        if (s.setGlassStyle(style)) return S_OK;
        const HRESULT hr = detail::getLastError();
        return FAILED(hr) ? hr : E_FAIL;
    });
}

// 玻璃特效是否已编译好；编译完之前伴生玻璃不画任何内容。没有会话时视为就绪。
extern "C" int32_t DKM_CALL din_material_ready(uintptr_t hwnd) noexcept {
    bool ready = true;
    withSession(hwnd, true, [&](MaterialSession& s) -> HRESULT {
        ready = s.ready();
        return S_OK;
    });
    return ready ? 1 : 0;
}

// 面板背后的伴生玻璃窗口；由 DWM 直接画的材质没有这个窗口，返回 0。
extern "C" uintptr_t DKM_CALL din_material_host(uintptr_t hwnd) noexcept {
    uintptr_t host = 0;
    withSession(hwnd, true, [&](MaterialSession& s) -> HRESULT {
        host = s.hostHwnd();
        return S_OK;
    });
    return host;
}
