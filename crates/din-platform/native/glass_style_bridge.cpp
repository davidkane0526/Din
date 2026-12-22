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
