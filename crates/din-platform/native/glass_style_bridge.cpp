// DKMaterial 的 C 接口 + 玻璃样式（1.3 预览，上游只有 C++ 接口）。
// 上游若提供 dkm_set_glass_style_*，删掉 native/ 并改用官方导出即可。
#include "adapters/CAbiBridge.cpp"

struct DinGlassStyle {
    float thickness;
    uint32_t accentRgb;
    float accent;
    float fill;
};

// 挂载材质，立体边和玻璃样式（style 为空表示不用）在挂载前就交给引擎，特效只按最终外观编译一次。
// flat 非 0 时传空的 ElevationV1，关掉弹窗的描边和阴影；否则由引擎按材质、角色和深浅主题取预设。
// dkm_attach_v1 之后再设置，会先编译一遍默认外观再作废。窗口已有的会话先解除。
extern "C" int32_t DKM_CALL din_attach_material(uintptr_t hwnd, uint32_t role, uint32_t kind,
                                                const DkmGlassParamsV1* params,
                                                const DkmGlassEdgeV1* edge,
                                                const DinGlassStyle* style,
                                                int32_t flat) noexcept {
    try {
        if (!hwnd || !IsWindow(reinterpret_cast<HWND>(hwnd)) || !validRole(role) ||
            !validKind(kind) || !validParams(params) || (edge && !validEdge(edge))) {
            return record(E_INVALIDARG);
        }
        if (const SessionPtr old = findSession(hwnd); old && !old->callableFromCurrentThread()) {
            return record(RPC_E_WRONG_THREAD);
        }
        dkm_detach(hwnd);

        const auto session = std::make_shared<MaterialSession>();
        // 返回值只说明当前材质画不画这一项，值都会留到挂载时用。
        if (edge) (void)session->setGlassEdge(*edge);
        if (style) {
            GlassStyleV1 value{};
            value.thickness = style->thickness;
            value.accentRgb = style->accentRgb;
            value.accent = style->accent;
            value.fill = style->fill;
            (void)session->setGlassStyle(value);
        }
        if (flat) (void)session->setElevation(ElevationV1{});
        EngineOptions options{};
        options.acrylicStrategy = DesktopAcrylicStrategy::CalibratedComposition;
        if (!session->attach(hwnd, static_cast<SurfaceRole>(role), static_cast<MaterialKind>(kind),
                             *params, options)) {
            return record(failureOf(*session));
        }
        std::lock_guard<std::mutex> lock(g_abiMutex);
        g_abiSessions[hwnd] = session;
        return record(S_OK);
    } catch (...) {
        return record(E_UNEXPECTED);
    }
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
